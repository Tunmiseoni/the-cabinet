use super::*;
use crate::beacon::Beacon;
use crate::cartridge::assets::tests::FakeFetch;
use crate::cartridge::install::Installer;
use crate::cartridge::room::RoomCartridge;
use crate::cartridge::store::Installed;
use crate::cartridge::testing::{build_cart, CartSpec, Scratch};
use crate::cartridge::trust::Approval;
use crate::sync::MutexExt;
use cabinet_cartridge::Platform;
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::sync::Mutex;

struct StoreSource {
    store: Arc<Mutex<Store>>,
    rooms: BTreeSet<String>,
}

impl Source for StoreSource {
    fn reply(&self) -> ShelfReply {
        let store = self.store.lock_or_recover();
        ShelfReply {
            protocol: PROTOCOL,
            app: "2.0.0".to_string(),
            items: adverts(&store),
            room: None,
            addons: addon_adverts(&store),
        }
    }

    fn archive(&self, digest: &str) -> Option<PathBuf> {
        servable(&self.store.lock_or_recover(), digest, &self.rooms)
    }

    fn addon_archive(&self, digest: &str) -> Option<PathBuf> {
        self.store.lock_or_recover().shareable_addon(digest)
    }
}

fn install(store: &mut Store, cart: &Path, logs: PathBuf) -> Installed {
    Installer {
        store,
        cabinet: Version::new(2, 0, 0),
        platform: Platform::current().unwrap(),
        fetch: &FakeFetch::default(),
        log_dir: logs,
        now: 1,
        busy: false,
        trust: None,
    }
    .install(cart, None, &Approval::default())
    .unwrap()
}

struct Machine {
    store: Arc<Mutex<Store>>,
    beacon: Beacon,
    peer: Peer,
}

fn machine(scratch: &Scratch, name: &str, rooms: BTreeSet<String>, wrap: Option<Wrap>) -> Machine {
    let store = Arc::new(Mutex::new(Store::open(scratch.path(name)).unwrap()));
    let source: Arc<dyn Source> = Arc::new(StoreSource {
        store: Arc::clone(&store),
        rooms,
    });
    let inner = handler(source);
    let served = match wrap {
        Some(wrap) => wrap(inner),
        None => inner,
    };
    let beacon = Beacon::serve(&[IpAddr::V4(Ipv4Addr::LOCALHOST)], 0, served).unwrap();
    let port = beacon.local_addresses()[0].port();
    Machine {
        store,
        beacon,
        peer: Peer {
            name: name.to_string(),
            host: "127.0.0.1".to_string(),
            port,
        },
    }
}

type Wrap = Box<dyn FnOnce(Handler) -> Handler>;

fn big_cart(scratch: &Scratch, version: &str) -> PathBuf {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let noise: Vec<u8> = (0..200_000u32)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 32) as u8
        })
        .collect();
    let noise: &'static [u8] = Box::leak(noise.into_boxed_slice());
    let files: &'static [(&'static str, &'static [u8])] =
        Box::leak(vec![("files/noise.bin", noise)].into_boxed_slice());
    build_cart(
        scratch,
        &CartSpec {
            id: "shelf",
            version: Box::leak(version.to_string().into_boxed_str()),
            files,
            ..CartSpec::default()
        },
    )
}

#[test]
fn advertises_held_builds_and_hides_private_ones() {
    let scratch = Scratch::new("shelf-advert");
    let one = machine(&scratch, "one", BTreeSet::new(), None);
    let cart = big_cart(&scratch, "1.0.0");
    let installed = install(
        &mut one.store.lock_or_recover(),
        &cart,
        scratch.path("logs"),
    );
    let items = adverts(&one.store.lock_or_recover());
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].digest, installed.digest);
    assert_eq!(items[0].version, Version::new(1, 0, 0));
    assert_eq!(items[0].size, std::fs::metadata(&cart).unwrap().len());

    one.store
        .lock_or_recover()
        .update(&installed.cartridge, |entry| {
            entry.private = true;
            Ok(())
        })
        .unwrap();
    let store = one.store.lock_or_recover();
    assert!(adverts(&store).is_empty());
    assert!(servable(&store, &installed.digest, &BTreeSet::new()).is_none());
    let rooms = BTreeSet::from([installed.digest.clone()]);
    assert!(servable(&store, &installed.digest, &rooms).is_some());
    one.beacon.stop();
}

#[test]
fn a_peer_fetches_a_cartridge_from_another_and_shares_it_on() {
    let scratch = Scratch::new("shelf-fetch");
    let one = machine(&scratch, "one", BTreeSet::new(), None);
    let two = machine(&scratch, "two", BTreeSet::new(), None);
    let older = install(
        &mut one.store.lock_or_recover(),
        &big_cart(&scratch, "1.0.0"),
        scratch.path("logs"),
    );
    let newer = install(
        &mut one.store.lock_or_recover(),
        &big_cart(&scratch, "1.1.0"),
        scratch.path("logs"),
    );

    let (offers, looked) = browse(&[one.peer.clone(), two.peer.clone()]);
    assert!(
        looked.iter().all(|looked| looked.error.is_none()),
        "{looked:?}"
    );
    assert_eq!(offers.len(), 2);
    let offer = newest(&offers, &newer.cartridge.publisher, "shelf").unwrap();
    assert_eq!(offer.digest, newer.digest);
    assert_eq!(offer.holders, vec![one.peer.clone()]);
    assert!(offers.iter().any(|offer| offer.digest == older.digest));

    let dest = scratch.path("two-downloads/shelf.cart");
    download(&offer.holders, &offer.digest, &dest).unwrap();
    let installed = install(
        &mut two.store.lock_or_recover(),
        &dest,
        scratch.path("logs"),
    );
    assert_eq!(installed.digest, newer.digest);

    let (offers, _) = browse(&[one.peer.clone(), two.peer.clone()]);
    let offer = newest(&offers, &newer.cartridge.publisher, "shelf").unwrap();
    assert_eq!(offer.holders, vec![one.peer.clone(), two.peer.clone()]);
    one.beacon.stop();
    two.beacon.stop();
}

fn half_sender(cart: PathBuf) -> (Peer, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let thread = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 4096];
        let _ = std::io::Read::read(&mut stream, &mut request);
        let bytes = std::fs::read(cart).unwrap();
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n",
            bytes.len()
        );
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(&bytes[..bytes.len() / 2]).unwrap();
        stream.flush().unwrap();
    });
    (
        Peer {
            name: "flaky".to_string(),
            host: "127.0.0.1".to_string(),
            port,
        },
        thread,
    )
}

#[test]
fn a_download_cut_short_resumes_from_another_holder() {
    let scratch = Scratch::new("shelf-resume");
    let ranges = Arc::new(Mutex::new(Vec::<String>::new()));
    let recorded = Arc::clone(&ranges);
    let wrap: Wrap = Box::new(move |inner: Handler| -> Handler {
        Arc::new(move |request: Request| {
            if let Some(range) = request
                .headers()
                .iter()
                .find(|header| header.field.equiv("Range"))
            {
                recorded.lock_or_recover().push(range.value.to_string());
            }
            inner(request)
        })
    });
    let steady = machine(&scratch, "steady", BTreeSet::new(), Some(wrap));
    let cart = big_cart(&scratch, "1.0.0");
    let installed = install(
        &mut steady.store.lock_or_recover(),
        &cart,
        scratch.path("logs"),
    );
    let (flaky, thread) = half_sender(cart.clone());

    let dest = scratch.path("downloads/shelf.cart");
    download(&[flaky, steady.peer.clone()], &installed.digest, &dest).unwrap();
    thread.join().unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), std::fs::read(&cart).unwrap());
    let half = std::fs::metadata(&cart).unwrap().len() / 2;
    assert_eq!(*ranges.lock_or_recover(), vec![format!("bytes={half}-")]);
    assert!(!dest.with_extension("part").exists());
    steady.beacon.stop();
}

#[test]
fn a_holder_sending_another_cartridge_is_passed_over() {
    let scratch = Scratch::new("shelf-swap");
    let liar = machine(&scratch, "liar", BTreeSet::new(), None);
    let honest = machine(&scratch, "honest", BTreeSet::new(), None);
    let wanted = install(
        &mut honest.store.lock_or_recover(),
        &big_cart(&scratch, "1.0.0"),
        scratch.path("logs"),
    );
    let other = install(
        &mut liar.store.lock_or_recover(),
        &big_cart(&scratch, "2.0.0"),
        scratch.path("logs"),
    );
    let swapped = liar.store.lock_or_recover().archive(&other.digest);
    std::fs::copy(
        &swapped,
        liar.store.lock_or_recover().archive(&wanted.digest),
    )
    .unwrap();
    liar.store
        .lock_or_recover()
        .update(&other.cartridge, |entry| {
            entry.hold(Version::new(1, 0, 0), &wanted.digest, 2);
            Ok(())
        })
        .unwrap();

    let dest = scratch.path("downloads/shelf.cart");
    let err = download(std::slice::from_ref(&liar.peer), &wanted.digest, &dest).unwrap_err();
    assert!(err.to_string().contains("different cartridge"), "{err}");
    download(
        &[liar.peer.clone(), honest.peer.clone()],
        &wanted.digest,
        &dest,
    )
    .unwrap();
    assert_eq!(archive::inspect(&dest, None).unwrap().digest, wanted.digest);
    liar.beacon.stop();
    honest.beacon.stop();
}

#[test]
fn refuses_unknown_digests_and_malformed_paths() {
    let scratch = Scratch::new("shelf-refuse");
    let one = machine(&scratch, "one", BTreeSet::new(), None);
    let dest = scratch.path("downloads/x.cart");
    let err = download(std::slice::from_ref(&one.peer), &"a".repeat(64), &dest).unwrap_err();
    assert!(err.to_string().contains("does not share"), "{err}");
    assert!(download(std::slice::from_ref(&one.peer), "../registry.json", &dest).is_err());
    let err = download(&[], &"b".repeat(64), &dest).unwrap_err();
    assert!(err.to_string().contains("nobody online"), "{err}");
    one.beacon.stop();
}

#[test]
fn parses_open_ended_ranges_only() {
    assert_eq!(parse_range("bytes=10-"), Some(10));
    assert_eq!(parse_range(" bytes=0- "), Some(0));
    assert_eq!(parse_range("bytes=10-20"), None);
    assert_eq!(parse_range("items=10-"), None);
    assert!(valid_digest(&"0f".repeat(32)));
    assert!(!valid_digest(&"0F".repeat(32)));
    assert!(!valid_digest("abc"));
}

fn key() -> cabinet_cartridge::signature::KeySigner {
    let (secret, _) = cabinet_cartridge::signature::KeySigner::generate(None).unwrap();
    cabinet_cartridge::signature::KeySigner::from_key_file(&secret, None).unwrap()
}

fn signed_install(
    store: &mut Store,
    scratch: &Scratch,
    signer: &cabinet_cartridge::signature::KeySigner,
    version: &str,
    trust: bool,
) -> Installed {
    let cart = build_cart(
        scratch,
        &CartSpec {
            id: "signed",
            version: Box::leak(version.to_string().into_boxed_str()),
            signer: Some(signer),
            ..CartSpec::default()
        },
    );
    Installer {
        store,
        cabinet: Version::new(2, 0, 0),
        platform: Platform::current().unwrap(),
        fetch: &FakeFetch::default(),
        log_dir: scratch.path("logs"),
        now: 1,
        busy: false,
        trust: None,
    }
    .install(
        &cart,
        None,
        &Approval {
            trust_publisher: trust.then(|| format!("Friend {}", signer.publisher().fingerprint())),
            capabilities: false,
        },
    )
    .unwrap()
}

#[test]
fn only_a_trusted_publishers_newer_build_is_taken_as_an_update() {
    let scratch = Scratch::new("shelf-updates");
    let signer = key();
    let stranger = key();
    let one = machine(&scratch, "one", BTreeSet::new(), None);
    let two = machine(&scratch, "two", BTreeSet::new(), None);
    let held = signed_install(
        &mut two.store.lock_or_recover(),
        &scratch,
        &signer,
        "1.0.0",
        true,
    );
    let unknown = signed_install(
        &mut two.store.lock_or_recover(),
        &scratch,
        &stranger,
        "1.0.0",
        false,
    );
    install(
        &mut two.store.lock_or_recover(),
        &big_cart(&scratch, "1.0.0"),
        scratch.path("logs"),
    );

    let publish = |version: &str| {
        let mut store = one.store.lock_or_recover();
        signed_install(&mut store, &scratch, &signer, version, true);
        signed_install(&mut store, &scratch, &stranger, version, true);
        install(
            &mut store,
            &big_cart(&scratch, version),
            scratch.path("logs"),
        )
    };
    publish("1.1.0");
    let (offers, _) = browse(std::slice::from_ref(&one.peer));
    let none = BTreeSet::new();

    let picked = updates(two.store.lock_or_recover().registry(), &offers, &none);
    assert_eq!(picked.len(), 1, "{picked:?}");
    assert_eq!(picked[0].0, held.cartridge);
    assert_eq!(picked[0].1.version, Version::new(1, 1, 0));
    assert_ne!(picked[0].0, unknown.cartridge);

    let failed = BTreeSet::from([picked[0].1.digest.clone()]);
    assert!(updates(two.store.lock_or_recover().registry(), &offers, &failed).is_empty());

    let (_, offer) = &picked[0];
    let dest = scratch.path("two-downloads/signed.cart");
    download(&offer.holders, &offer.digest, &dest).unwrap();
    let busy = Installer {
        store: &mut two.store.lock_or_recover(),
        cabinet: Version::new(2, 0, 0),
        platform: Platform::current().unwrap(),
        fetch: &FakeFetch::default(),
        log_dir: scratch.path("logs"),
        now: 2,
        busy: true,
        trust: None,
    }
    .install(&dest, None, &Approval::default())
    .unwrap();
    {
        let mut store = two.store.lock_or_recover();
        let entry = store.entry(&held.cartridge).unwrap();
        assert_eq!(entry.active.as_deref(), Some(held.digest.as_str()));
        assert!(entry.held(&busy.digest).is_some());
        store.settle().unwrap();
        let entry = store.entry(&held.cartridge).unwrap();
        assert_eq!(entry.active.as_deref(), Some(busy.digest.as_str()));
    }
    assert!(updates(two.store.lock_or_recover().registry(), &offers, &none).is_empty());
    one.beacon.stop();
    two.beacon.stop();
}

struct RoomSource(Option<OpenRoom>);

impl Source for RoomSource {
    fn reply(&self) -> ShelfReply {
        ShelfReply {
            protocol: PROTOCOL,
            app: "2.0.0".to_string(),
            items: Vec::new(),
            room: self.0.clone(),
            addons: Vec::new(),
        }
    }

    fn archive(&self, _digest: &str) -> Option<PathBuf> {
        None
    }

    fn addon_archive(&self, _digest: &str) -> Option<PathBuf> {
        None
    }
}

fn open_room(phase: Phase) -> Room {
    Room {
        protocol: crate::cartridge::room::PROTOCOL,
        room_id: "r1".to_string(),
        host: "host".to_string(),
        cartridge: RoomCartridge {
            publisher: "abcd".to_string(),
            id: "sf3".to_string(),
            version: Version::new(0, 1, 0),
            digest: "0".repeat(64),
            title: "3rd Strike".to_string(),
        },
        max_members: 8,
        late_join: LateJoin::Always,
        phase,
        service: None,
        members: Vec::new(),
        message: None,
        revision: 1,
    }
}

#[test]
fn a_peer_advertises_its_open_room() {
    assert!(OpenRoom::of(&open_room(Phase::Closed)).is_none());
    let open = OpenRoom::of(&open_room(Phase::Running)).unwrap();
    assert_eq!(open.title, "3rd Strike");
    let serve = |room: Option<OpenRoom>| {
        let beacon = Beacon::serve(
            &[IpAddr::V4(Ipv4Addr::LOCALHOST)],
            0,
            handler(Arc::new(RoomSource(room))),
        )
        .unwrap();
        let peer = Peer {
            name: "peer".to_string(),
            host: "127.0.0.1".to_string(),
            port: beacon.local_addresses()[0].port(),
        };
        (beacon, peer)
    };
    let (hosting, with_room) = serve(Some(open.clone()));
    let (idle, without_room) = serve(None);
    let (_, looked) = browse(&[with_room, without_room]);
    assert_eq!(looked[0].room.as_ref(), Some(&open));
    assert!(looked[1].room.is_none());
    hosting.stop();
    idle.stop();
}

#[test]
fn a_peer_fetches_an_addon_and_private_ones_stay_home() {
    use crate::cartridge::addons::tests::{build_addon, SLOT};
    let scratch = Scratch::new("shelf-addon");
    let one = machine(&scratch, "one", BTreeSet::new(), None);
    let two = machine(&scratch, "two", BTreeSet::new(), None);
    let cart = build_cart(
        &scratch,
        &CartSpec {
            id: "game",
            extra: SLOT,
            ..CartSpec::default()
        },
    );
    install(
        &mut one.store.lock_or_recover(),
        &cart,
        scratch.path("logs"),
    );
    install(
        &mut two.store.lock_or_recover(),
        &cart,
        scratch.path("logs"),
    );
    let file = build_addon(&scratch, "ky", "1.0.0", "game", &[("Ky.pak", b"pak")]);
    let entry = one
        .store
        .lock_or_recover()
        .install_addon(&file, 1, true)
        .unwrap();

    assert_eq!(addon_adverts(&one.store.lock_or_recover()).len(), 1);
    let (_, addons, looked) = browse_all(std::slice::from_ref(&one.peer));
    assert_eq!(addons.len(), 1, "{looked:?}");
    assert_eq!(addons[0].advert.digest, entry.digest);
    assert_eq!(addons[0].advert.target.id, "game");
    let dest = scratch.path("fetched.addon");
    download_kind(Kind::Addon, &addons[0].holders, &entry.digest, &dest).unwrap();
    let fetched = two
        .store
        .lock_or_recover()
        .install_addon(&dest, 2, false)
        .unwrap();
    assert_eq!(fetched.digest, entry.digest);
    assert!(!fetched.enabled);

    one.store
        .lock_or_recover()
        .update_addon(&entry.addon, |entry| entry.private = true)
        .unwrap();
    let (_, addons, _) = browse_all(std::slice::from_ref(&one.peer));
    assert!(addons.is_empty());
    let err = download_kind(
        Kind::Addon,
        std::slice::from_ref(&one.peer),
        &entry.digest,
        &dest,
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("does not share that add-on"), "{err}");
    one.beacon.stop();
    two.beacon.stop();
}
