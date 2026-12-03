use cabinet_cartridge::manifest::{Manifest, Store as CaStore};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const ROOT_KEY: &str = r"HKLM\Software\Microsoft\SystemCertificates\Root\Certificates";
const MARKER: &str = "bottle-ca.json";
const CROSSOVER_WINE: &str = "Contents/SharedSupport/CrossOver/bin/wine";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    pub bottle: String,
    pub sha1: String,
}

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for chunk in message.chunks(64) {
        let mut w = [0u32; 80];
        for (i, word) in chunk.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = next;
        }
        for (held, add) in h.iter_mut().zip([a, b, c, d, e]) {
            *held = held.wrapping_add(add);
        }
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn upper_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

fn property(id: u32, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + data.len());
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    out
}

pub fn blob(der: &[u8]) -> Vec<u8> {
    let mut out = property(3, &sha1(der));
    out.extend(property(0x20, der));
    out
}

pub fn thumbprint(der: &[u8]) -> String {
    upper_hex(&sha1(der))
}

fn key(sha1: &str) -> String {
    format!(r"{ROOT_KEY}\{sha1}")
}

pub fn add_args(der: &[u8]) -> Vec<String> {
    let hex: String = blob(der).iter().map(|byte| format!("{byte:02x}")).collect();
    [
        "reg",
        "add",
        &key(&thumbprint(der)),
        "/v",
        "Blob",
        "/t",
        "REG_BINARY",
        "/d",
        &hex,
        "/f",
    ]
    .iter()
    .map(|word| word.to_string())
    .collect()
}

pub fn query_args(sha1: &str) -> Vec<String> {
    vec![
        "reg".into(),
        "query".into(),
        key(sha1),
        "/v".into(),
        "Blob".into(),
    ]
}

pub fn delete_args(sha1: &str) -> Vec<String> {
    vec!["reg".into(), "delete".into(), key(sha1), "/f".into()]
}

pub fn wanted(manifest: &Manifest) -> Option<&str> {
    let ca = manifest.capabilities.trust_ca.as_ref()?;
    if cfg!(target_os = "macos") && ca.stores.contains(&CaStore::Bottle) {
        ca.bottle_setting.as_deref()
    } else {
        None
    }
}

pub fn crossover_wine() -> Option<PathBuf> {
    let home = crate::env::home_dir();
    let apps = home
        .iter()
        .map(|home| home.join("Applications"))
        .chain([PathBuf::from("/Applications")]);
    apps.map(|apps| apps.join("CrossOver.app").join(CROSSOVER_WINE))
        .find(|wine| wine.is_file())
}

pub trait Wine: Send + Sync {
    fn run(&self, bottle: &Path, args: &[String]) -> Result<bool, String>;
}

pub struct CrossOver(pub PathBuf);

impl Wine for CrossOver {
    fn run(&self, bottle: &Path, args: &[String]) -> Result<bool, String> {
        let (Some(parent), Some(name)) = (bottle.parent(), bottle.file_name()) else {
            return Err(format!("{} is not a CrossOver bottle", bottle.display()));
        };
        let output = crate::process::command(&self.0)
            .env("CX_BOTTLE_PATH", parent)
            .arg("--bottle")
            .arg(name)
            .args(args)
            .output()
            .map_err(|err| format!("cannot run CrossOver's wine: {err}"))?;
        Ok(output.status.success())
    }
}

fn is_bottle(bottle: &Path) -> bool {
    bottle.join("system.reg").is_file() && bottle.join("drive_c").is_dir()
}

pub fn ensure(wine: &dyn Wine, bottle: &Path, der: &[u8], data_dir: &Path) -> Result<(), String> {
    if !is_bottle(bottle) {
        return Err(format!(
            "{} is not a CrossOver bottle (no system.reg and drive_c)",
            bottle.display()
        ));
    }
    let sha1 = thumbprint(der);
    let placed = Placed {
        bottle: bottle.to_string_lossy().into_owned(),
        sha1: sha1.clone(),
    };
    let marker = data_dir.join(MARKER);
    let recorded = read_marker(data_dir);
    if recorded.as_ref() != Some(&placed) {
        if let Some(old) = &recorded {
            remove(wine, old)?;
        }
    }
    if !wine.run(bottle, &query_args(&sha1))? {
        if !wine.run(bottle, &add_args(der))? {
            return Err(format!(
                "cannot add the certificate authority to the bottle {}",
                bottle.display()
            ));
        }
        log::info!("trusted {sha1} in the bottle {}", bottle.display());
    }
    std::fs::create_dir_all(data_dir)
        .and_then(|()| {
            std::fs::write(
                &marker,
                serde_json::to_vec(&placed).expect("the marker serializes"),
            )
        })
        .map_err(|err| format!("cannot write {}: {err}", marker.display()))
}

fn read_marker(data_dir: &Path) -> Option<Placed> {
    let text = std::fs::read(data_dir.join(MARKER)).ok()?;
    serde_json::from_slice(&text).ok()
}

fn remove(wine: &dyn Wine, placed: &Placed) -> Result<(), String> {
    let bottle = Path::new(&placed.bottle);
    if !is_bottle(bottle) {
        log::info!(
            "the bottle {} is gone; nothing to untrust",
            bottle.display()
        );
        return Ok(());
    }
    if wine.run(bottle, &query_args(&placed.sha1))?
        && !wine.run(bottle, &delete_args(&placed.sha1))?
    {
        return Err(format!(
            "cannot remove the certificate authority {} from the bottle {}",
            placed.sha1,
            bottle.display()
        ));
    }
    log::info!(
        "untrusted {} in the bottle {}",
        placed.sha1,
        bottle.display()
    );
    Ok(())
}

pub fn release(wine: Option<&dyn Wine>, data_dir: &Path) -> Result<(), String> {
    let Some(placed) = read_marker(data_dir) else {
        return Ok(());
    };
    let wine = wine.ok_or_else(|| {
        format!(
            "CrossOver is needed to remove the certificate authority from the bottle {}",
            placed.bottle
        )
    })?;
    remove(wine, &placed)?;
    let _ = std::fs::remove_file(data_dir.join(MARKER));
    Ok(())
}

pub fn system() -> Option<CrossOver> {
    crossover_wine().map(CrossOver)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::MutexExt;
    use std::sync::Mutex;

    #[test]
    fn sha1_matches_the_published_vectors() {
        assert_eq!(
            upper_hex(&sha1(b"abc")),
            "A9993E364706816ABA3E25717850C26C9CD0D89D"
        );
        assert_eq!(
            upper_hex(&sha1(b"")),
            "DA39A3EE5E6B4B0D3255BFEF95601890AFD80709"
        );
        assert_eq!(
            upper_hex(&sha1(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "84983E441C3BD26EBAAE4AA1F95129E5E54670F1"
        );
        assert_eq!(
            upper_hex(&sha1(&vec![b'a'; 1_000_000])),
            "34AA973CD4C4DAA4F61EEB2BDBAD27316534016F"
        );
    }

    #[test]
    fn the_thumbprint_of_a_real_certificate_matches_openssl() {
        let pem = include_bytes!("../../cartridge/src/fixtures/ca-good.pem");
        let der = cabinet_cartridge::ca::der(pem).unwrap();
        assert_eq!(thumbprint(&der), "1EBA6BC6D3E4ADA9CA2CADB8B239E36673A273B6");
    }

    #[test]
    fn the_blob_is_the_hash_then_the_certificate() {
        let der = b"not really a certificate";
        let blob = blob(der);
        assert_eq!(&blob[..12], &[3, 0, 0, 0, 1, 0, 0, 0, 20, 0, 0, 0]);
        assert_eq!(&blob[12..32], &sha1(der));
        assert_eq!(&blob[32..36], &[0x20, 0, 0, 0]);
        assert_eq!(&blob[40..44], &(der.len() as u32).to_le_bytes());
        assert_eq!(&blob[44..], der);
        let args = add_args(der);
        assert_eq!(args[2], format!(r"{ROOT_KEY}\{}", thumbprint(der)));
    }

    #[derive(Default)]
    struct FakeWine {
        held: Mutex<Vec<String>>,
        calls: Mutex<Vec<Vec<String>>>,
    }

    impl Wine for FakeWine {
        fn run(&self, _: &Path, args: &[String]) -> Result<bool, String> {
            self.calls.lock_or_recover().push(args.to_vec());
            let key = args[2].clone();
            let mut held = self.held.lock_or_recover();
            Ok(match args[1].as_str() {
                "query" => held.contains(&key),
                "add" => {
                    held.push(key);
                    true
                }
                "delete" => {
                    held.retain(|other| other != &key);
                    true
                }
                _ => false,
            })
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bottle-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Bottles/Game/drive_c")).unwrap();
        std::fs::write(dir.join("Bottles/Game/system.reg"), "").unwrap();
        dir
    }

    #[test]
    fn trusts_once_records_it_and_removes_it_on_release() {
        let dir = scratch("cycle");
        let bottle = dir.join("Bottles/Game");
        let data = dir.join("data");
        let wine = FakeWine::default();
        ensure(&wine, &bottle, b"ca one", &data).unwrap();
        ensure(&wine, &bottle, b"ca one", &data).unwrap();
        let adds = |wine: &FakeWine| {
            wine.calls
                .lock_or_recover()
                .iter()
                .filter(|call| call[1] == "add")
                .count()
        };
        assert_eq!(adds(&wine), 1);
        assert_eq!(wine.held.lock_or_recover().len(), 1);
        ensure(&wine, &bottle, b"ca two", &data).unwrap();
        assert_eq!(
            *wine.held.lock_or_recover(),
            vec![key(&thumbprint(b"ca two"))]
        );
        release(Some(&wine), &data).unwrap();
        assert!(wine.held.lock_or_recover().is_empty());
        assert!(read_marker(&data).is_none());
        release(None, &data).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_a_folder_that_is_not_a_bottle() {
        let dir = scratch("refuse");
        let wine = FakeWine::default();
        assert!(ensure(&wine, &dir, b"ca", &dir.join("data")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
