use super::registry::{CartridgeRef, Registry, UNSIGNED};
use super::room::{Phase, Room};
use super::store::Store;
use crate::beacon::Handler;
use cabinet_cartridge::manifest::{LateJoin, Look};
use cabinet_cartridge::{addon, archive, Version};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_http::{Header, Method, Request, Response, StatusCode};

pub const PROTOCOL: u32 = 1;
const SHELF_PATH: &str = "/v2/shelf";
const CART_PREFIX: &str = "/v2/cart/";
const ADDON_PREFIX: &str = "/v2/addon/";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Cartridge,
    Addon,
}

impl Kind {
    fn prefix(self) -> &'static str {
        match self {
            Kind::Cartridge => CART_PREFIX,
            Kind::Addon => ADDON_PREFIX,
        }
    }

    fn noun(self) -> &'static str {
        match self {
            Kind::Cartridge => "cartridge",
            Kind::Addon => "add-on",
        }
    }

    fn digest_of(self, path: &Path) -> Result<String, String> {
        match self {
            Kind::Cartridge => archive::inspect(path, None)
                .map(|inspected| inspected.digest)
                .map_err(|err| err.to_string()),
            Kind::Addon => addon::inspect(path)
                .map(|inspected| inspected.digest)
                .map_err(|err| err.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Advert {
    pub publisher: String,
    pub id: String,
    pub title: String,
    pub version: Version,
    pub digest: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenRoom {
    pub publisher: String,
    pub id: String,
    pub title: String,
    pub version: Version,
    pub digest: String,
    pub phase: Phase,
    pub members: usize,
    pub max_members: u32,
    pub late_join: LateJoin,
}

impl OpenRoom {
    pub fn of(room: &Room) -> Option<Self> {
        (room.phase != Phase::Closed).then(|| Self {
            publisher: room.cartridge.publisher.clone(),
            id: room.cartridge.id.clone(),
            title: room.cartridge.title.clone(),
            version: room.cartridge.version.clone(),
            digest: room.cartridge.digest.clone(),
            phase: room.phase,
            members: room.members.len(),
            max_members: room.max_members,
            late_join: room.late_join,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelfReply {
    pub protocol: u32,
    pub app: String,
    pub items: Vec<Advert>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<OpenRoom>,
}

pub fn adverts(store: &Store) -> Vec<Advert> {
    let mut items = Vec::new();
    for entry in store
        .registry()
        .entries
        .iter()
        .filter(|entry| !entry.private)
    {
        for held in &entry.versions {
            let Ok(size) = std::fs::metadata(store.archive(&held.digest)).map(|meta| meta.len())
            else {
                continue;
            };
            let Ok(manifest) = store.manifest(&held.digest) else {
                continue;
            };
            items.push(Advert {
                publisher: entry.cartridge.publisher.clone(),
                id: entry.cartridge.id.clone(),
                title: manifest.title,
                version: held.version.clone(),
                digest: held.digest.clone(),
                size,
                look: manifest.look,
            });
        }
    }
    items
}

pub fn servable(store: &Store, digest: &str, rooms: &BTreeSet<String>) -> Option<PathBuf> {
    let shared = store
        .registry()
        .entries
        .iter()
        .any(|entry| !entry.private && entry.held(digest).is_some());
    let path = store.archive(digest);
    ((shared || rooms.contains(digest)) && path.is_file()).then_some(path)
}

/// An add-on is served only to the members of the room it is offered in, so the shelf never spends
/// a friend's upload on someone they are not playing with.
pub fn servable_addon(
    store: &Store,
    digest: &str,
    offered: &[String],
    members: &[IpAddr],
    from: Option<IpAddr>,
) -> Option<PathBuf> {
    let from = from?;
    let member = members
        .iter()
        .any(|member| *member == from || (member.is_loopback() && from.is_loopback()));
    (member && offered.iter().any(|offered| offered == digest))
        .then(|| store.shareable_addon(digest))
        .flatten()
}

pub fn valid_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub trait Source: Send + Sync {
    fn reply(&self) -> ShelfReply;
    fn archive(&self, digest: &str) -> Option<PathBuf>;
    fn addon_archive(&self, digest: &str, from: Option<IpAddr>) -> Option<PathBuf>;
}

pub fn handler(source: Arc<dyn Source>) -> Handler {
    Arc::new(move |request| handle(&*source, request))
}

fn handle(source: &dyn Source, request: Request) {
    let url = request.url().to_string();
    let path = url.split('?').next().unwrap_or("");
    if request.method() != &Method::Get {
        let _ = request.respond(refusal(405, "only GET is served here"));
        return;
    }
    if path == SHELF_PATH {
        let body = serde_json::to_vec(&source.reply()).unwrap_or_else(|_| b"{}".to_vec());
        let _ = request.respond(
            Response::from_data(body).with_header(header("Content-Type", "application/json")),
        );
        return;
    }
    let (kind, digest) = match path.strip_prefix(ADDON_PREFIX) {
        Some(digest) => (Kind::Addon, digest),
        None => (
            Kind::Cartridge,
            path.strip_prefix(CART_PREFIX).unwrap_or(""),
        ),
    };
    let file = valid_digest(digest)
        .then(|| match kind {
            Kind::Cartridge => source.archive(digest),
            Kind::Addon => {
                source.addon_archive(digest, request.remote_addr().map(|addr| addr.ip()))
            }
        })
        .flatten()
        .and_then(|archive| File::open(archive).ok());
    let Some(file) = file else {
        let message = format!("this Cabinet does not share that {}", kind.noun());
        let _ = request.respond(refusal(404, &message));
        return;
    };
    let _ = serve_file(request, file);
}

fn serve_file(request: Request, mut file: File) -> std::io::Result<()> {
    let total = file.metadata()?.len();
    let start = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("Range"))
        .and_then(|header| parse_range(header.value.as_str()));
    let Some(start) = start else {
        let response = Response::new(
            StatusCode(200),
            vec![header("Content-Type", "application/octet-stream")],
            file,
            Some(total as usize),
            None,
        )
        .with_chunked_threshold(usize::MAX);
        return request.respond(response);
    };
    if start >= total {
        let response = refusal(416, "the range starts past the end of the file")
            .with_header(header("Content-Range", &format!("bytes */{total}")));
        return request.respond(response);
    }
    file.seek(SeekFrom::Start(start))?;
    let response = Response::new(
        StatusCode(206),
        vec![
            header("Content-Type", "application/octet-stream"),
            header(
                "Content-Range",
                &format!("bytes {start}-{}/{total}", total - 1),
            ),
        ],
        file,
        Some((total - start) as usize),
        None,
    )
    .with_chunked_threshold(usize::MAX);
    request.respond(response)
}

fn parse_range(value: &str) -> Option<u64> {
    value
        .trim()
        .strip_prefix("bytes=")?
        .strip_suffix('-')?
        .parse()
        .ok()
}

fn header(field: &str, value: &str) -> Header {
    Header::from_bytes(field.as_bytes(), value.as_bytes()).expect("valid header")
}

fn refusal(status: u16, error: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let body = serde_json::json!({ "error": error }).to_string();
    Response::from_string(body)
        .with_status_code(status)
        .with_header(header("Content-Type", "application/json"))
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    pub name: String,
    pub host: String,
    pub port: u16,
}

impl Peer {
    fn base(&self) -> String {
        if self.host.contains(':') {
            format!("http://[{}]:{}", self.host, self.port)
        } else {
            format!("http://{}:{}", self.host, self.port)
        }
    }
}

fn agent(timeout: std::time::Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build()
        .into()
}

fn refusal_text(response: &mut ureq::http::Response<ureq::Body>) -> String {
    let status = response.status().as_u16();
    response
        .body_mut()
        .with_config()
        .limit(64 * 1024)
        .read_to_string()
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value["error"].as_str().map(str::to_string))
        .unwrap_or_else(|| format!("the peer answered {status}"))
}

pub fn shelf(peer: &Peer) -> Result<ShelfReply, String> {
    let mut response = agent(crate::constants::SHELF_REQUEST_TIMEOUT)
        .get(format!("{}{SHELF_PATH}", peer.base()))
        .call()
        .map_err(|err| format!("cannot reach {}: {err}", peer.name))?;
    if response.status().as_u16() != 200 {
        return Err(refusal_text(&mut response));
    }
    let text = response
        .body_mut()
        .with_config()
        .limit(4 * 1024 * 1024)
        .read_to_string()
        .map_err(|err| format!("unreadable shelf from {}: {err}", peer.name))?;
    let reply: ShelfReply = serde_json::from_str(&text)
        .map_err(|err| format!("unexpected shelf from {}: {err}", peer.name))?;
    if reply.protocol != PROTOCOL {
        return Err(format!(
            "{} runs shelf protocol {} (The Cabinet {}); this Cabinet speaks {PROTOCOL}",
            peer.name, reply.protocol, reply.app
        ));
    }
    Ok(reply)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Looked {
    pub peer: Peer,
    pub error: Option<String>,
    pub room: Option<OpenRoom>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub publisher: String,
    pub id: String,
    pub title: String,
    pub version: Version,
    pub digest: String,
    pub size: u64,
    pub look: Option<Look>,
    pub holders: Vec<Peer>,
}

pub fn browse(peers: &[Peer]) -> (Vec<Offer>, Vec<Looked>) {
    let replies: Vec<(Peer, Result<ShelfReply, String>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = peers
            .iter()
            .map(|peer| scope.spawn(move || (peer.clone(), shelf(peer))))
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok())
            .collect()
    });
    let looked = replies
        .iter()
        .map(|(peer, reply)| Looked {
            peer: peer.clone(),
            error: reply.as_ref().err().cloned(),
            room: reply.as_ref().ok().and_then(|reply| reply.room.clone()),
        })
        .collect();
    (merge(replies), looked)
}

fn merge(replies: Vec<(Peer, Result<ShelfReply, String>)>) -> Vec<Offer> {
    let mut offers: BTreeMap<String, Offer> = BTreeMap::new();
    for (peer, reply) in replies {
        let Ok(reply) = reply else {
            continue;
        };
        for advert in reply.items {
            if !valid_digest(&advert.digest) {
                continue;
            }
            let offer = offers
                .entry(advert.digest.clone())
                .or_insert_with(|| Offer {
                    publisher: advert.publisher,
                    id: advert.id,
                    title: advert.title,
                    version: advert.version,
                    digest: advert.digest,
                    size: advert.size,
                    look: advert.look,
                    holders: Vec::new(),
                });
            if !offer.holders.contains(&peer) {
                offer.holders.push(peer.clone());
            }
        }
    }
    let mut offers: Vec<Offer> = offers.into_values().collect();
    offers.sort_by(|a, b| {
        (&a.publisher, &a.id)
            .cmp(&(&b.publisher, &b.id))
            .then_with(|| b.version.cmp(&a.version))
    });
    offers
}

pub fn newest<'a>(offers: &'a [Offer], publisher: &str, id: &str) -> Option<&'a Offer> {
    offers
        .iter()
        .filter(|offer| offer.publisher == publisher && offer.id == id)
        .max_by(|a, b| a.version.cmp(&b.version))
}

pub fn updates(
    registry: &Registry,
    offers: &[Offer],
    failed: &BTreeSet<String>,
) -> Vec<(CartridgeRef, Offer)> {
    registry
        .entries
        .iter()
        .filter(|entry| {
            entry.cartridge.publisher != UNSIGNED
                && registry.is_trusted(entry.publisher_key.as_ref())
        })
        .filter_map(|entry| {
            let offer = newest(offers, &entry.cartridge.publisher, &entry.cartridge.id)?;
            let newer = entry
                .newest()
                .is_some_and(|held| offer.version > held.version);
            let waiting = entry
                .waiting
                .as_ref()
                .is_some_and(|waiting| waiting.digest == offer.digest);
            let seen = entry.seen.contains_key(&offer.version.to_string());
            (newer && !waiting && !seen && !failed.contains(&offer.digest))
                .then(|| (entry.cartridge.clone(), offer.clone()))
        })
        .collect()
}

pub fn download(holders: &[Peer], digest: &str, dest: &Path) -> crate::error::Result<()> {
    download_kind(Kind::Cartridge, holders, digest, dest)
}

fn partial_of(dest: &Path) -> PathBuf {
    dest.with_extension("part")
}

fn length_of(path: &Path) -> u64 {
    std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

fn finish(
    kind: Kind,
    peer: &Peer,
    digest: &str,
    partial: &Path,
    dest: &Path,
) -> Result<(), String> {
    let noun = kind.noun();
    let checked = match kind.digest_of(partial) {
        Ok(got) if got == digest => {
            return std::fs::rename(partial, dest)
                .map_err(|err| format!("cannot keep the {noun}: {err}"))
        }
        Ok(got) => format!("{} sent a different {noun} ({})", peer.name, &got[..12]),
        Err(err) => format!("{} sent a broken {noun}: {err}", peer.name),
    };
    let _ = std::fs::remove_file(partial);
    Err(checked)
}

/// Downloads from the holders in turn. A part left by an earlier attempt is resumed, and a holder
/// is asked again for as long as each request moves the download on.
pub fn download_kind(
    kind: Kind,
    holders: &[Peer],
    digest: &str,
    dest: &Path,
) -> crate::error::Result<()> {
    let noun = kind.noun();
    if !valid_digest(digest) {
        return Err(format!("{digest} is not a {noun} digest").into());
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let partial = partial_of(dest);
    let mut total: Option<u64> = None;
    let mut problems = Vec::new();
    for peer in holders {
        loop {
            let before = length_of(&partial);
            match fetch_from(kind, peer, digest, &partial, &mut total, None) {
                Ok(()) => match finish(kind, peer, digest, &partial, dest) {
                    Ok(()) => return Ok(()),
                    Err(err) => {
                        problems.push(err);
                        total = None;
                    }
                },
                Err(err) if length_of(&partial) > before => {
                    log::info!(
                        "shelf download of {} from {} paused: {err}",
                        &digest[..12],
                        peer.name
                    );
                    continue;
                }
                Err(err) => {
                    log::warn!(
                        "shelf download of {} from {} stopped: {err}",
                        &digest[..12],
                        peer.name
                    );
                    problems.push(err);
                }
            }
            break;
        }
    }
    Err(if problems.is_empty() {
        format!("nobody online holds that {noun}")
    } else {
        format!("could not fetch the {noun}: {}", problems.join("; "))
    }
    .into())
}

/// One holder of a download; holders of different digests are interchangeable (the same add-on
/// files packed twice), and each digest keeps its own part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holder {
    pub peer: Peer,
    pub digest: String,
}

pub struct Ranked<'a> {
    pub kind: Kind,
    pub dir: &'a Path,
    pub cancel: &'a AtomicBool,
    pub wait: Duration,
}

const TRIES: u32 = 3;

impl Ranked<'_> {
    fn dest(&self, digest: &str) -> PathBuf {
        let extension = match self.kind {
            Kind::Cartridge => archive::EXTENSION,
            Kind::Addon => addon::EXTENSION,
        };
        self.dir.join(format!("{digest}.{extension}"))
    }

    /// Downloads from whichever holder answers fastest, measured again before every request so a
    /// holder that drops out is passed over. While nobody answers it waits, keeping the part, until
    /// `holders` returns `None` or nothing, or the download is cancelled. Returns the holder that
    /// finished it and the file.
    pub fn download(
        &self,
        holders: &mut dyn FnMut() -> Option<Vec<Holder>>,
        measure: &(dyn Fn(&Peer) -> Option<Duration> + Sync),
    ) -> crate::error::Result<(Holder, PathBuf)> {
        let noun = self.kind.noun();
        std::fs::create_dir_all(self.dir)?;
        let mut failures: BTreeMap<(Peer, String), u32> = BTreeMap::new();
        let mut broken: BTreeSet<(Peer, String)> = BTreeSet::new();
        let mut totals: BTreeMap<String, Option<u64>> = BTreeMap::new();
        loop {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(format!("the {noun} download was cancelled").into());
            }
            let offered: Vec<Holder> = holders()
                .unwrap_or_default()
                .into_iter()
                .filter(|holder| valid_digest(&holder.digest))
                .filter(|holder| !broken.contains(&(holder.peer.clone(), holder.digest.clone())))
                .collect();
            if offered.is_empty() {
                return Err(format!("nobody in the room offers that {noun} any more").into());
            }
            let trying: Vec<Holder> = offered
                .iter()
                .filter(|holder| {
                    failures
                        .get(&(holder.peer.clone(), holder.digest.clone()))
                        .is_none_or(|tries| *tries < TRIES)
                })
                .cloned()
                .collect();
            let Some(best) = rank(trying, measure).into_iter().next() else {
                failures.clear();
                self.pause();
                continue;
            };
            let key = (best.peer.clone(), best.digest.clone());
            let dest = self.dest(&best.digest);
            let partial = partial_of(&dest);
            let before = length_of(&partial);
            let total = totals.entry(best.digest.clone()).or_default();
            match fetch_from(
                self.kind,
                &best.peer,
                &best.digest,
                &partial,
                total,
                Some(self.cancel),
            ) {
                Ok(()) => match finish(self.kind, &best.peer, &best.digest, &partial, &dest) {
                    Ok(()) => return Ok((best, dest)),
                    Err(err) => {
                        log::warn!("{err}");
                        totals.remove(&best.digest);
                        broken.insert(key);
                    }
                },
                Err(err) if length_of(&partial) > before => {
                    log::info!("{noun} download from {} paused: {err}", best.peer.name);
                    failures.remove(&key);
                }
                Err(err) => {
                    log::warn!("{noun} download from {} stopped: {err}", best.peer.name);
                    *failures.entry(key).or_default() += 1;
                }
            }
        }
    }

    fn pause(&self) {
        let until = Instant::now() + self.wait;
        while Instant::now() < until && !self.cancel.load(Ordering::Relaxed) {
            std::thread::sleep(self.wait.min(Duration::from_millis(100)));
        }
    }
}

/// The holders that answer, fastest first.
pub fn rank(
    holders: Vec<Holder>,
    measure: &(dyn Fn(&Peer) -> Option<Duration> + Sync),
) -> Vec<Holder> {
    let mut timed: Vec<(Duration, Holder)> = std::thread::scope(|scope| {
        let handles: Vec<_> = holders
            .into_iter()
            .map(|holder| scope.spawn(move || measure(&holder.peer).map(|time| (time, holder))))
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok().flatten())
            .collect()
    });
    timed.sort_by_key(|(time, _)| *time);
    timed.into_iter().map(|(_, holder)| holder).collect()
}

/// How long a connection to the holder's Cabinet takes to open: a ping that also shows the
/// Cabinet is there to answer.
pub fn connect_time(peer: &Peer) -> Option<Duration> {
    use std::net::ToSocketAddrs;
    let address = (peer.host.as_str(), peer.port)
        .to_socket_addrs()
        .ok()?
        .next()?;
    let started = Instant::now();
    std::net::TcpStream::connect_timeout(&address, crate::constants::SHELF_REQUEST_TIMEOUT).ok()?;
    Some(started.elapsed())
}

struct Stoppable<'a, W: Write> {
    inner: W,
    cancel: Option<&'a AtomicBool>,
}

impl<W: Write> Write for Stoppable<'_, W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self
            .cancel
            .is_some_and(|cancel| cancel.load(Ordering::Relaxed))
        {
            return Err(std::io::Error::other("cancelled"));
        }
        self.inner.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn fetch_from(
    kind: Kind,
    peer: &Peer,
    digest: &str,
    partial: &Path,
    total: &mut Option<u64>,
    cancel: Option<&AtomicBool>,
) -> Result<(), String> {
    let noun = kind.noun();
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(partial)
        .map_err(|err| format!("cannot write the download: {err}"))?;
    let offset = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    if total.is_some_and(|total| offset >= total) {
        return Ok(());
    }
    let mut request = agent(crate::constants::SHELF_DOWNLOAD_SLICE).get(format!(
        "{}{}{digest}",
        peer.base(),
        kind.prefix()
    ));
    if offset > 0 {
        request = request.header("Range", format!("bytes={offset}-"));
    }
    let mut response = request
        .call()
        .map_err(|err| format!("cannot reach {}: {err}", peer.name))?;
    let status = response.status().as_u16();
    let (start, length) = match status {
        200 => (0, header_u64(&response, "Content-Length")),
        206 => content_range(&response)
            .ok_or_else(|| format!("{} sent a range without Content-Range", peer.name))?,
        416 if offset > 0 => {
            drop(response);
            file.set_len(0)
                .map_err(|err| format!("cannot restart the download: {err}"))?;
            drop(file);
            return fetch_from(kind, peer, digest, partial, total, cancel);
        }
        _ => return Err(format!("{}: {}", peer.name, refusal_text(&mut response))),
    };
    let length =
        length.ok_or_else(|| format!("{} did not say how large the {noun} is", peer.name))?;
    if length > archive::MAX_TOTAL_BYTES {
        return Err(format!("{} offers a {noun} larger than allowed", peer.name));
    }
    if total.is_some_and(|total| total != length) {
        return Err(format!("{} offers a {noun} of a different size", peer.name));
    }
    *total = Some(length);
    if start != offset {
        file.set_len(0)
            .map_err(|err| format!("cannot restart the download: {err}"))?;
    }
    let remaining = length - start;
    let mut reader = response
        .body_mut()
        .with_config()
        .limit(remaining + 1)
        .reader();
    let mut counted = crate::progress::Counted::new(
        Stoppable {
            inner: &mut file,
            cancel,
        },
        format!("Fetching from {}", peer.name),
        start,
        Some(length),
    );
    let copied = std::io::copy(&mut (&mut reader).take(remaining + 1), &mut counted);
    drop(counted);
    file.flush()
        .map_err(|err| format!("cannot write the download: {err}"))?;
    let copied = copied.map_err(|err| format!("{} stopped sending: {err}", peer.name))?;
    if copied > remaining {
        return Err(format!("{} sent more than it announced", peer.name));
    }
    if copied < remaining {
        return Err(format!(
            "{} stopped sending after {copied} bytes",
            peer.name
        ));
    }
    Ok(())
}

fn header_u64(response: &ureq::http::Response<ureq::Body>, name: &str) -> Option<u64> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse().ok())
}

fn content_range(response: &ureq::http::Response<ureq::Body>) -> Option<(u64, Option<u64>)> {
    let value = response.headers().get("Content-Range")?.to_str().ok()?;
    let (range, total) = value.trim().strip_prefix("bytes ")?.split_once('/')?;
    let (start, _) = range.split_once('-')?;
    Some((start.parse().ok()?, total.parse().ok()))
}

#[cfg(test)]
mod tests;
