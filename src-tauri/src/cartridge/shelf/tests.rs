use super::*;
use crate::beacon::Beacon;
use crate::cartridge::addons::AddonEntry;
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
    members: Vec<IpAddr>,
}

impl Source for StoreSource {
    fn reply(&self) -> ShelfReply {
        let store = self.store.lock_or_recover();
        ShelfReply {
            protocol: PROTOCOL,
            app: "2.0.0".to_string(),
            items: adverts(&store),
            room: None,
        }
    }

    fn archive(&self, digest: &str) -> Option<PathBuf> {
        servable(&self.store.lock_or_recover(), digest, &self.rooms)
    }

    fn addon_archive(&self, digest: &str, from: Option<IpAddr>) -> Option<PathBuf> {
        let store = self.store.lock_or_recover();
        let offered: Vec<String> = store
            .registry()
            .addons
            .iter()
            .map(|entry| entry.digest.clone())
            .collect();
        servable_addon(&store, digest, &offered, &self.members, from)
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
        members: vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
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
fn a_failed_download_keeps_its_part_for_the_next_try() {
    let scratch = Scratch::new("shelf-keep-part");
    let steady = machine(&scratch, "steady", BTreeSet::new(), None);
    let cart = big_cart(&scratch, "1.0.0");
    let installed = install(
        &mut steady.store.lock_or_recover(),
        &cart,
        scratch.path("logs"),
    );
    let (flaky, thread) = half_sender(cart.clone());
    let dest = scratch.path("downloads/shelf.cart");
    assert!(download(&[flaky], &installed.digest, &dest).is_err());
    thread.join().unwrap();
    let half = std::fs::metadata(&cart).unwrap().len() / 2;
    assert_eq!(std::fs::metadata(partial_of(&dest)).unwrap().len(), half);
    download(std::slice::from_ref(&steady.peer), &installed.digest, &dest).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), std::fs::read(&cart).unwrap());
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
        }
    }

    fn archive(&self, _digest: &str) -> Option<PathBuf> {
        None
    }

    fn addon_archive(&self, _digest: &str, _from: Option<IpAddr>) -> Option<PathBuf> {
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
        required: Vec::new(),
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

fn game_with_addon(scratch: &Scratch, one: &Machine, two: &Machine) -> (AddonEntry, PathBuf) {
    use crate::cartridge::addons::tests::{build_addon, SLOT};
    let cart = build_cart(
        scratch,
        &CartSpec {
            id: "game",
            extra: SLOT,
            ..CartSpec::default()
        },
    );
    for machine in [one, two] {
        install(
            &mut machine.store.lock_or_recover(),
            &cart,
            scratch.path("logs"),
        );
    }
    let noise: Vec<u8> = (0..300_000u32).map(|n| (n * 7919 % 251) as u8).collect();
    let file = build_addon(scratch, "ky", "1.0.0", "game", &[("Ky.pak", &noise)]);
    let entry = one
        .store
        .lock_or_recover()
        .install_addon(&file, 1, true)
        .unwrap();
    (entry, file)
}

#[test]
fn a_room_member_fetches_an_addon_and_private_ones_stay_home() {
    let scratch = Scratch::new("shelf-addon");
    let one = machine(&scratch, "one", BTreeSet::new(), None);
    let two = machine(&scratch, "two", BTreeSet::new(), None);
    let (entry, _) = game_with_addon(&scratch, &one, &two);

    let (_, looked) = browse(std::slice::from_ref(&one.peer));
    assert!(looked[0].error.is_none(), "{looked:?}");
    let dest = scratch.path("fetched.addon");
    download_kind(
        Kind::Addon,
        std::slice::from_ref(&one.peer),
        &entry.digest,
        &dest,
    )
    .unwrap();
    let fetched = two
        .store
        .lock_or_recover()
        .install_addon(&dest, 2, false)
        .unwrap();
    assert_eq!(fetched.digest, entry.digest);
    assert_eq!(fetched.files, entry.files);
    assert!(!fetched.enabled);

    one.store
        .lock_or_recover()
        .update_addon(&entry.addon, |entry| entry.private = true)
        .unwrap();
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

#[test]
fn addons_are_served_only_to_room_members() {
    let scratch = Scratch::new("shelf-addon-members");
    let one = machine(&scratch, "one", BTreeSet::new(), None);
    let two = machine(&scratch, "two", BTreeSet::new(), None);
    let (entry, _) = game_with_addon(&scratch, &one, &two);
    let store = one.store.lock_or_recover();
    let friend: IpAddr = "100.64.0.2".parse().unwrap();
    let stranger: IpAddr = "100.64.0.3".parse().unwrap();
    let offered = vec![entry.digest.clone()];
    assert!(servable_addon(&store, &entry.digest, &offered, &[friend], Some(friend)).is_some());
    assert!(servable_addon(&store, &entry.digest, &offered, &[friend], Some(stranger)).is_none());
    assert!(servable_addon(&store, &entry.digest, &offered, &[friend], None).is_none());
    assert!(servable_addon(&store, &entry.digest, &[], &[friend], Some(friend)).is_none());
    drop(store);
    one.beacon.stop();
    two.beacon.stop();
}

#[test]
fn holders_are_ranked_by_how_fast_they_answer() {
    let holder = |name: &str| Holder {
        peer: Peer {
            name: name.to_string(),
            host: "127.0.0.1".to_string(),
            port: 1,
        },
        digest: "a".repeat(64),
    };
    let measure = |peer: &Peer| match peer.name.as_str() {
        "near" => Some(Duration::from_millis(5)),
        "far" => Some(Duration::from_millis(80)),
        _ => None,
    };
    let ranked = rank(
        vec![holder("far"), holder("down"), holder("near")],
        &measure,
    );
    let names: Vec<&str> = ranked
        .iter()
        .map(|holder| holder.peer.name.as_str())
        .collect();
    assert_eq!(names, ["near", "far"]);
}

/// Serves `bytes` with ranges, cutting every connection after `chunk` bytes.
fn cutting_sender(bytes: Vec<u8>, chunk: usize, ranges: Arc<Mutex<Vec<u64>>>) -> Peer {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") {
                match std::io::Read::read(&mut stream, &mut byte) {
                    Ok(1) => request.push(byte[0]),
                    _ => break,
                }
            }
            let text = String::from_utf8_lossy(&request).to_string();
            if !text.starts_with("GET ") {
                continue;
            }
            let start = text
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("range")
                        .then(|| value.trim().strip_prefix("bytes="))
                        .flatten()
                })
                .and_then(|range| range.trim().strip_suffix('-'))
                .and_then(|start| start.parse::<usize>().ok())
                .unwrap_or(0);
            ranges.lock_or_recover().push(start as u64);
            let total = bytes.len();
            let head = if start == 0 {
                format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\n\r\n")
            } else {
                format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{total}\r\nContent-Length: {}\r\n\r\n",
                    total - 1,
                    total - start
                )
            };
            let _ = stream.write_all(head.as_bytes());
            let end = (start + chunk).min(total);
            let _ = stream.write_all(&bytes[start..end]);
            let _ = stream.flush();
            drop(stream);
        }
    });
    Peer {
        name: "cutting".to_string(),
        host: "127.0.0.1".to_string(),
        port,
    }
}

fn dead_peer() -> Peer {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    Peer {
        name: "down".to_string(),
        host: "127.0.0.1".to_string(),
        port,
    }
}

#[test]
fn a_room_download_survives_repeated_drops_and_waits_out_an_outage() {
    let scratch = Scratch::new("shelf-addon-drops");
    let one = machine(&scratch, "one", BTreeSet::new(), None);
    let two = machine(&scratch, "two", BTreeSet::new(), None);
    let (entry, file) = game_with_addon(&scratch, &one, &two);
    let bytes = std::fs::read(&file).unwrap();
    let chunk = bytes.len() / 5 + 1;
    let ranges = Arc::new(Mutex::new(Vec::new()));
    let cutting = cutting_sender(bytes.clone(), chunk, Arc::clone(&ranges));
    let dead = dead_peer();
    let cancel = AtomicBool::new(false);
    let dir = scratch.path("fetch");
    let mut calls = 0;
    let (holder, path) = Ranked {
        kind: Kind::Addon,
        dir: &dir,
        cancel: &cancel,
        wait: Duration::from_millis(20),
    }
    .download(
        &mut || {
            calls += 1;
            let mut holders = vec![Holder {
                peer: dead.clone(),
                digest: entry.digest.clone(),
            }];
            if calls > 3 {
                holders.push(Holder {
                    peer: cutting.clone(),
                    digest: entry.digest.clone(),
                });
            }
            Some(holders)
        },
        &connect_time,
    )
    .unwrap();
    assert_eq!(holder.digest, entry.digest);
    assert_eq!(holder.peer, cutting);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(!partial_of(&path).exists());
    let starts: Vec<u64> = (0..5).map(|n| (n * chunk) as u64).collect();
    assert_eq!(*ranges.lock_or_recover(), starts);
    one.beacon.stop();
    two.beacon.stop();
}

#[test]
fn a_cancelled_download_keeps_its_part_and_resumes_later() {
    let scratch = Scratch::new("shelf-addon-cancel");
    let one = machine(&scratch, "one", BTreeSet::new(), None);
    let two = machine(&scratch, "two", BTreeSet::new(), None);
    let (entry, file) = game_with_addon(&scratch, &one, &two);
    let bytes = std::fs::read(&file).unwrap();
    let chunk = bytes.len() / 3 + 1;
    let ranges = Arc::new(Mutex::new(Vec::new()));
    let cancel = AtomicBool::new(false);
    let cutting = cutting_sender(bytes.clone(), chunk, Arc::clone(&ranges));
    let dir = scratch.path("fetch");
    let holders = vec![Holder {
        peer: cutting,
        digest: entry.digest.clone(),
    }];
    let ranked = |cancel| Ranked {
        kind: Kind::Addon,
        dir: &dir,
        cancel,
        wait: Duration::from_millis(20),
    };
    let mut calls = 0;
    let err = ranked(&cancel)
        .download(
            &mut || {
                calls += 1;
                if calls == 2 {
                    cancel.store(true, Ordering::Relaxed);
                }
                Some(holders.clone())
            },
            &connect_time,
        )
        .unwrap_err();
    assert!(err.to_string().contains("cancelled"), "{err}");
    let part = dir.join(format!("{}.part", entry.digest));
    assert_eq!(std::fs::metadata(&part).unwrap().len(), chunk as u64);

    let fresh = AtomicBool::new(false);
    let (_, path) = ranked(&fresh)
        .download(&mut || Some(holders.clone()), &connect_time)
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(ranges.lock_or_recover()[1], chunk as u64);

    let err = ranked(&fresh)
        .download(&mut || Some(Vec::new()), &connect_time)
        .unwrap_err();
    assert!(err.to_string().contains("nobody in the room"), "{err}");
    one.beacon.stop();
    two.beacon.stop();
}
