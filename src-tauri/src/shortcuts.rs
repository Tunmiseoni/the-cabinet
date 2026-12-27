use crate::cartridge::registry::CartridgeRef;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const SCHEME: &str = "the-cabinet";
const HOST: &str = "cartridge";
const MAX_NAME: usize = 80;

pub fn link(cartridge: &CartridgeRef) -> String {
    format!(
        "{SCHEME}://{HOST}/{}/{}",
        encode(&cartridge.publisher),
        encode(&cartridge.id)
    )
}

pub fn parse(link: &str) -> Option<CartridgeRef> {
    let rest = link.strip_prefix(SCHEME)?.strip_prefix("://")?;
    let rest = rest.strip_prefix(HOST)?.strip_prefix('/')?;
    let rest = rest.trim_end_matches('/');
    let (publisher, id) = rest.split_once('/')?;
    if id.contains('/') {
        return None;
    }
    let publisher = decode(publisher)?;
    let id = decode(id)?;
    if publisher.is_empty() || id.is_empty() {
        return None;
    }
    Some(CartridgeRef { publisher, id })
}

fn encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = value.get(at + 1..at + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    App,
    Url,
    Desktop,
}

impl Kind {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Kind::App
        } else if cfg!(windows) {
            Kind::Url
        } else {
            Kind::Desktop
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Kind::App => "app",
            Kind::Url => "url",
            Kind::Desktop => "desktop",
        }
    }
}

/// What a shortcut points at: the program that opens the link (Linux runs it with the link as its
/// only argument) and the icon it shows.
#[derive(Debug, Clone)]
pub struct Launcher {
    pub kind: Kind,
    pub program: Option<PathBuf>,
    pub icon: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub cartridge: CartridgeRef,
    pub title: String,
}

/// One file of a shortcut, at `rel` inside it (empty when the shortcut is a single file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub rel: &'static str,
    pub bytes: Vec<u8>,
    pub executable: bool,
}

const APP_PLIST: &str = "Contents/Info.plist";
const APP_PROGRAM: &str = "Contents/MacOS/open-cartridge";
const APP_ICON: &str = "Contents/Resources/icon.icns";

fn single(text: String) -> Vec<Part> {
    vec![Part {
        rel: "",
        bytes: text.into_bytes(),
        executable: cfg!(target_os = "linux"),
    }]
}

pub fn parts(launcher: &Launcher, wanted: &Wanted) -> Vec<Part> {
    let link = link(&wanted.cartridge);
    match launcher.kind {
        Kind::App => {
            let icon = launcher
                .icon
                .as_deref()
                .and_then(|icon| fs::read(icon).ok());
            let title = xml_escape(&one_line(&wanted.title));
            let id = format!(
                "com.the-cabinet.shortcut.{}",
                hash(&link).chars().take(16).collect::<String>()
            );
            let icon_key = if icon.is_some() {
                "\t<key>CFBundleIconFile</key>\n\t<string>icon</string>\n"
            } else {
                ""
            };
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                 <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                 <plist version=\"1.0\">\n<dict>\n\
                 \t<key>CFBundleExecutable</key>\n\t<string>open-cartridge</string>\n\
                 \t<key>CFBundleIdentifier</key>\n\t<string>{id}</string>\n\
                 \t<key>CFBundleName</key>\n\t<string>{title}</string>\n\
                 \t<key>CFBundlePackageType</key>\n\t<string>APPL</string>\n\
                 {icon_key}\
                 \t<key>LSUIElement</key>\n\t<true/>\n\
                 </dict>\n</plist>\n"
            );
            let mut parts = vec![
                Part {
                    rel: APP_PLIST,
                    bytes: plist.into_bytes(),
                    executable: false,
                },
                Part {
                    rel: APP_PROGRAM,
                    bytes: format!("#!/bin/sh\nexec /usr/bin/open '{link}'\n").into_bytes(),
                    executable: true,
                },
            ];
            if let Some(bytes) = icon {
                parts.push(Part {
                    rel: APP_ICON,
                    bytes,
                    executable: false,
                });
            }
            parts
        }
        Kind::Url => {
            let mut text = format!("[InternetShortcut]\r\nURL={link}\r\n");
            if let Some(icon) = launcher.icon.as_deref().and_then(Path::to_str) {
                if icon.is_ascii() {
                    text.push_str(&format!("IconFile={icon}\r\nIconIndex=0\r\n"));
                }
            }
            single(text)
        }
        Kind::Desktop => {
            let title = one_line(&wanted.title);
            let exec = match launcher.program.as_deref() {
                Some(program) => format!(
                    "{} {}",
                    exec_quote(&program.to_string_lossy()),
                    exec_quote(&link)
                ),
                None => format!("xdg-open {}", exec_quote(&link)),
            };
            let mut text = format!(
                "[Desktop Entry]\nType=Application\nName={title}\nComment=Open {title} in The Cabinet\nExec={exec}\nTerminal=false\nCategories=Game;\n"
            );
            if let Some(icon) = &launcher.icon {
                text.push_str(&format!("Icon={}\n", one_line(&icon.to_string_lossy())));
            }
            single(text)
        }
    }
}

fn one_line(value: &str) -> String {
    value.replace(['\n', '\r'], " ")
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn exec_quote(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' | '`' | '$' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            '%' => out.push_str("%%"),
            '\n' | '\r' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

pub fn file_stem(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            ch if ch.is_control() => ' ',
            ch => ch,
        })
        .collect();
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    let joined = words.join(" ");
    let trimmed: String = joined
        .trim_matches(|ch: char| ch == '.' || ch == ' ')
        .chars()
        .take(MAX_NAME)
        .collect();
    let trimmed = trimmed.trim_end().to_string();
    if trimmed.is_empty() {
        "Cartridge".to_string()
    } else {
        trimmed
    }
}

fn single_file() -> Vec<String> {
    vec![String::new()]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Made {
    pub cartridge: CartridgeRef,
    pub path: PathBuf,
    #[serde(default = "single_file")]
    pub files: Vec<String>,
    pub sha256: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(default)]
    pub made: Vec<Made>,
}

impl Record {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> crate::error::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}

fn hash(text: &str) -> String {
    cabinet_cartridge::digest::sha256_bytes(text.as_bytes())
}

fn hash_parts<'a>(parts: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> String {
    let mut all = Vec::new();
    for (rel, bytes) in parts {
        all.extend_from_slice(rel.as_bytes());
        all.push(0);
        all.extend_from_slice(bytes.len().to_string().as_bytes());
        all.push(0);
        all.extend_from_slice(bytes);
    }
    cabinet_cartridge::digest::sha256_bytes(&all)
}

fn part_path(root: &Path, rel: &str) -> PathBuf {
    if rel.is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    }
}

fn ours(made: &Made) -> bool {
    let mut read = Vec::new();
    for rel in &made.files {
        match fs::read(part_path(&made.path, rel)) {
            Ok(bytes) => read.push((rel.as_str(), bytes)),
            Err(_) => return false,
        }
    }
    hash_parts(read.iter().map(|(rel, bytes)| (*rel, bytes.as_slice()))) == made.sha256
}

fn write_parts(root: &Path, parts: &[Part]) -> crate::error::Result<()> {
    for part in parts {
        let path = part_path(root, part.rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, &part.bytes)?;
        #[cfg(unix)]
        if part.executable {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(())
}

fn remove_parts(made: &Made, keep: &[&str]) -> std::io::Result<()> {
    for rel in &made.files {
        if keep.contains(&rel.as_str()) {
            continue;
        }
        fs::remove_file(part_path(&made.path, rel))?;
    }
    if keep.is_empty() && made.files.iter().any(|rel| !rel.is_empty()) {
        let _ = fs::remove_file(made.path.join("Contents").join(".DS_Store"));
        let _ = fs::remove_file(made.path.join(".DS_Store"));
        let mut dirs: Vec<PathBuf> = made
            .files
            .iter()
            .flat_map(|rel| {
                Path::new(rel)
                    .ancestors()
                    .skip(1)
                    .filter(|dir| !dir.as_os_str().is_empty())
                    .map(|dir| made.path.join(dir))
                    .collect::<Vec<_>>()
            })
            .collect();
        dirs.sort_by_key(|dir| std::cmp::Reverse(dir.components().count()));
        dirs.dedup();
        for dir in dirs {
            let _ = fs::remove_dir(dir);
        }
        fs::remove_dir(&made.path)?;
    }
    Ok(())
}

fn record_of(cartridge: &CartridgeRef, path: PathBuf, parts: &[Part]) -> Made {
    Made {
        cartridge: cartridge.clone(),
        path,
        files: parts.iter().map(|part| part.rel.to_string()).collect(),
        sha256: hash_parts(parts.iter().map(|part| (part.rel, part.bytes.as_slice()))),
    }
}

fn free_path(desktop: &Path, stem: &str, kind: Kind, taken: &[PathBuf]) -> PathBuf {
    let mut number = 1;
    loop {
        let name = if number == 1 {
            format!("{stem}.{}", kind.extension())
        } else {
            format!("{stem} {number}.{}", kind.extension())
        };
        let path = desktop.join(name);
        if !path.exists() && !taken.contains(&path) {
            return path;
        }
        number += 1;
    }
}

/// What a sync did, for the log.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Synced {
    pub written: Vec<PathBuf>,
    pub removed: Vec<PathBuf>,
}

/// Brings the shortcuts on `desktop` in line with `wanted`. A shortcut is only ever rewritten or
/// removed while its files are still exactly what was written, so one the player changed, or one
/// that was there before, is never touched; one the player deleted is not made again until the
/// setting is switched off and on.
pub fn sync(
    desktop: &Path,
    record_path: &Path,
    wanted: &[Wanted],
    launcher: &Launcher,
    after_write: &dyn Fn(&Path),
) -> crate::error::Result<Synced> {
    let record = Record::load(record_path);
    let mut synced = Synced::default();
    let mut kept: Vec<Made> = Vec::new();

    for made in record.made {
        let Some(want) = wanted.iter().find(|want| want.cartridge == made.cartridge) else {
            if ours(&made) {
                match remove_parts(&made, &[]) {
                    Ok(()) => synced.removed.push(made.path.clone()),
                    Err(err) => {
                        log::warn!("cannot remove the shortcut {}: {err}", made.path.display());
                        kept.push(made);
                    }
                }
            }
            continue;
        };
        let parts = parts(launcher, want);
        let fresh = record_of(&made.cartridge, made.path.clone(), &parts);
        if made.sha256 != fresh.sha256 && ours(&made) {
            let keep: Vec<&str> = parts.iter().map(|part| part.rel).collect();
            remove_parts(&made, &keep)?;
            write_parts(&made.path, &parts)?;
            after_write(&made.path);
            synced.written.push(made.path.clone());
            kept.push(fresh);
        } else {
            kept.push(made);
        }
    }

    for want in wanted {
        if kept.iter().any(|made| made.cartridge == want.cartridge) {
            continue;
        }
        fs::create_dir_all(desktop)?;
        let taken: Vec<PathBuf> = kept.iter().map(|made| made.path.clone()).collect();
        let path = free_path(desktop, &file_stem(&want.title), launcher.kind, &taken);
        let parts = parts(launcher, want);
        write_parts(&path, &parts)?;
        after_write(&path);
        synced.written.push(path.clone());
        kept.push(record_of(&want.cartridge, path, &parts));
    }

    Record { made: kept }.save(record_path)?;
    Ok(synced)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cartridge(id: &str) -> CartridgeRef {
        CartridgeRef {
            publisher: "0123abcd".into(),
            id: id.into(),
        }
    }

    fn wanted(id: &str, title: &str) -> Wanted {
        Wanted {
            cartridge: cartridge(id),
            title: title.into(),
        }
    }

    fn text(launcher: &Launcher, wanted: &Wanted) -> String {
        parts(launcher, wanted)
            .into_iter()
            .map(|part| String::from_utf8(part.bytes).unwrap())
            .collect()
    }

    fn launcher(kind: Kind) -> Launcher {
        Launcher {
            kind,
            program: Some(PathBuf::from("/opt/The Cabinet.AppImage")),
            icon: Some(PathBuf::from("/data/shortcut-icon.png")),
        }
    }

    fn scratch(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "the-cabinet-shortcuts-{tag}-{}",
            std::process::id()
        ));
        fs::remove_dir_all(&root).ok();
        let desktop = root.join("Desktop");
        let record = root.join("data").join("shortcuts.json");
        (root, desktop, record)
    }

    fn run(desktop: &Path, record: &Path, wanted: &[Wanted], kind: Kind) -> Synced {
        sync(desktop, record, wanted, &launcher(kind), &|_| {}).unwrap()
    }

    #[test]
    fn a_link_round_trips_and_escapes_what_it_must() {
        let odd = CartridgeRef {
            publisher: "unsigned".into(),
            id: "a b/c%d".into(),
        };
        let text = link(&odd);
        assert_eq!(text, "the-cabinet://cartridge/unsigned/a%20b%2Fc%25d");
        assert_eq!(parse(&text), Some(odd));
        assert_eq!(
            parse("the-cabinet://cartridge/0123abcd/sf3/"),
            Some(cartridge("sf3"))
        );
    }

    #[test]
    fn other_links_are_not_shortcuts() {
        for text in [
            "https://cartridge/0123abcd/sf3",
            "the-cabinet://room/0123abcd/sf3",
            "the-cabinet://cartridge/0123abcd",
            "the-cabinet://cartridge/0123abcd/sf3/extra",
            "the-cabinet://cartridge//sf3",
            "the-cabinet://cartridge/0123abcd/%zz",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn each_kind_points_at_the_link() {
        let want = wanted("sf3", "Street Fighter III: 3rd Strike");
        let link = link(&want.cartridge);

        let url = text(&launcher(Kind::Url), &want);
        assert!(url.starts_with("[InternetShortcut]\r\n"));
        assert!(url.contains(&format!("URL={link}\r\n")));
        assert!(url.contains("IconFile=/data/shortcut-icon.png\r\n"));

        let desktop = text(&launcher(Kind::Desktop), &want);
        assert!(desktop.contains("Name=Street Fighter III: 3rd Strike\n"));
        assert!(desktop.contains(&format!("Exec=\"/opt/The Cabinet.AppImage\" \"{link}\"\n")));
        assert!(desktop.contains("Icon=/data/shortcut-icon.png\n"));
    }

    #[test]
    fn a_desktop_entry_escapes_percent_signs_and_quotes() {
        let want = Wanted {
            cartridge: CartridgeRef {
                publisher: "unsigned".into(),
                id: "a b".into(),
            },
            title: "Line\nbreak".into(),
        };
        let launcher = Launcher {
            kind: Kind::Desktop,
            program: Some(PathBuf::from("/home/x/\"odd\" $dir/app")),
            icon: None,
        };
        let text = text(&launcher, &want);
        assert!(text.contains("Name=Line break\n"));
        assert!(text.contains(
            "Exec=\"/home/x/\\\"odd\\\" \\$dir/app\" \"the-cabinet://cartridge/unsigned/a%%20b\"\n"
        ));
        assert!(!text.contains("Icon="));
    }

    #[test]
    fn a_file_name_drops_what_file_systems_refuse() {
        assert_eq!(
            file_stem("Street Fighter III: 3rd Strike"),
            "Street Fighter III 3rd Strike"
        );
        assert_eq!(file_stem("  ../a/b\\c?  "), "a b c");
        assert_eq!(file_stem("..."), "Cartridge");
        assert_eq!(file_stem(&"x".repeat(200)).len(), MAX_NAME);
    }

    #[test]
    fn sync_writes_updates_and_removes_only_its_own_files() {
        let (root, desktop, record) = scratch("own");
        let sf3 = wanted("sf3", "Third Strike");
        let ggst = wanted("ggst", "Strive");

        let first = run(&desktop, &record, &[sf3.clone(), ggst.clone()], Kind::Url);
        assert_eq!(first.written.len(), 2);
        let sf3_path = desktop.join("Third Strike.url");
        let ggst_path = desktop.join("Strive.url");
        assert!(sf3_path.is_file() && ggst_path.is_file());

        assert_eq!(
            run(&desktop, &record, &[sf3.clone(), ggst.clone()], Kind::Url),
            Synced::default()
        );

        fs::write(&ggst_path, "changed by the player").unwrap();
        let after = run(&desktop, &record, std::slice::from_ref(&sf3), Kind::Url);
        assert_eq!(after.removed, Vec::<PathBuf>::new());
        assert!(ggst_path.is_file());
        assert!(Record::load(&record)
            .made
            .iter()
            .all(|m| m.cartridge == sf3.cartridge));

        let gone = run(&desktop, &record, &[], Kind::Url);
        assert_eq!(gone.removed, vec![sf3_path.clone()]);
        assert!(!sf3_path.exists());
        assert!(Record::load(&record).made.is_empty());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn sync_never_overwrites_a_file_it_did_not_write() {
        let (root, desktop, record) = scratch("clash");
        fs::create_dir_all(&desktop).unwrap();
        let theirs = desktop.join("Third Strike.url");
        fs::write(&theirs, "theirs").unwrap();

        run(
            &desktop,
            &record,
            &[wanted("sf3", "Third Strike")],
            Kind::Url,
        );
        assert_eq!(fs::read_to_string(&theirs).unwrap(), "theirs");
        assert!(desktop.join("Third Strike 2.url").is_file());

        run(&desktop, &record, &[], Kind::Url);
        assert_eq!(fs::read_to_string(&theirs).unwrap(), "theirs");
        assert!(!desktop.join("Third Strike 2.url").exists());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_deleted_shortcut_stays_deleted_until_the_setting_is_switched_again() {
        let (root, desktop, record) = scratch("deleted");
        let sf3 = wanted("sf3", "Third Strike");
        run(&desktop, &record, std::slice::from_ref(&sf3), Kind::Url);
        let path = desktop.join("Third Strike.url");
        fs::remove_file(&path).unwrap();

        assert_eq!(
            run(&desktop, &record, std::slice::from_ref(&sf3), Kind::Url),
            Synced::default()
        );
        assert!(!path.exists());

        run(&desktop, &record, &[], Kind::Url);
        run(&desktop, &record, &[sf3], Kind::Url);
        assert!(path.is_file());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn sync_rewrites_its_own_file_when_the_program_moves() {
        let (root, desktop, record) = scratch("moved");
        let sf3 = wanted("sf3", "Third Strike");
        run(&desktop, &record, std::slice::from_ref(&sf3), Kind::Desktop);
        let moved = Launcher {
            program: Some(PathBuf::from("/new/The Cabinet.AppImage")),
            ..launcher(Kind::Desktop)
        };
        let written = std::cell::RefCell::new(Vec::new());
        let synced = sync(&desktop, &record, &[sf3], &moved, &|path| {
            written.borrow_mut().push(path.to_path_buf())
        })
        .unwrap();
        let path = desktop.join("Third Strike.desktop");
        assert_eq!(synced.written, vec![path.clone()]);
        assert_eq!(written.into_inner(), vec![path.clone()]);
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains("/new/The Cabinet.AppImage"));
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_mac_shortcut_is_an_app_that_opens_the_link_and_goes_away_whole() {
        let (root, desktop, record) = scratch("app");
        fs::create_dir_all(&root).unwrap();
        let icon = root.join("icon.icns");
        fs::write(&icon, b"icns").unwrap();
        let launcher = Launcher {
            kind: Kind::App,
            program: None,
            icon: Some(icon),
        };
        let want = wanted("sf3", "Fish & <Chips>");
        sync(
            &desktop,
            &record,
            std::slice::from_ref(&want),
            &launcher,
            &|_| {},
        )
        .unwrap();

        let app = desktop.join("Fish & Chips.app");
        let plist = fs::read_to_string(app.join(APP_PLIST)).unwrap();
        assert!(plist.contains("<string>Fish &amp; &lt;Chips&gt;</string>"));
        assert!(plist.contains("<key>CFBundleIconFile</key>"));
        let program = fs::read_to_string(app.join(APP_PROGRAM)).unwrap();
        assert_eq!(
            program,
            format!(
                "#!/bin/sh\nexec /usr/bin/open '{}'\n",
                link(&want.cartridge)
            )
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(app.join(APP_PROGRAM))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o111, 0o111);
        }
        assert_eq!(fs::read(app.join(APP_ICON)).unwrap(), b"icns");

        let gone = sync(&desktop, &record, &[], &launcher, &|_| {}).unwrap();
        assert_eq!(gone.removed, vec![app.clone()]);
        assert!(!app.exists());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_changed_app_is_left_alone() {
        let (root, desktop, record) = scratch("app-changed");
        let launcher = Launcher {
            kind: Kind::App,
            program: None,
            icon: None,
        };
        let want = wanted("sf3", "Third Strike");
        sync(
            &desktop,
            &record,
            std::slice::from_ref(&want),
            &launcher,
            &|_| {},
        )
        .unwrap();
        let app = desktop.join("Third Strike.app");
        assert!(!app.join(APP_ICON).exists());
        fs::write(app.join(APP_PROGRAM), "#!/bin/sh\n").unwrap();

        let gone = sync(&desktop, &record, &[], &launcher, &|_| {}).unwrap();
        assert!(gone.removed.is_empty());
        assert!(app.join(APP_PLIST).is_file());
        fs::remove_dir_all(&root).ok();
    }
}
