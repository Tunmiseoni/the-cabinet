use super::*;
use crate::cartridge::addons::tests::{build_addon, store_with_game};
use crate::cartridge::testing::Scratch;
use serde_json::{json, Map};

const NOW: u64 = 1_000_000;
const KEEP_SLOT: &str = "[[addons]]\nslot = \"paks\"\nlabel = \"Pak mods\"\nextensions = [\"pak\", \"sig\"]\ninstall = \"${setting:game_dir}/mods\"\nprocess = [\"Game-Win64.exe\"]\n\n[[settings]]\nkey = \"game_dir\"\nlabel = \"Game\"\ntype = \"dir\"\n";

fn game() -> CartridgeRef {
    CartridgeRef::new(None, "game")
}

fn setup(tag: &str) -> (Scratch, Store, PathBuf) {
    let scratch = Scratch::new(tag);
    let mut store = store_with_game(&scratch, KEEP_SLOT);
    let game_dir = scratch.path("game");
    std::fs::create_dir_all(game_dir.join("mods")).unwrap();
    let mut settings = Map::new();
    settings.insert(
        "game_dir".to_string(),
        json!(game_dir.display().to_string()),
    );
    store.set_settings(&game(), settings).unwrap();
    (scratch, store, game_dir.join("mods"))
}

fn keep(store: &mut Store, addon: &CartridgeRef, keep: bool) {
    store
        .update_addon(addon, |entry| entry.keep = keep)
        .unwrap();
}

#[test]
fn a_kept_addon_goes_into_the_game_in_load_order_and_comes_out_again() {
    let (scratch, mut store, mods) = setup("kept-order");
    std::fs::write(mods.join("Mine.pak"), b"mine").unwrap();
    let ky = build_addon(&scratch, "ky", "1.0.0", "game", &[("Ky.pak", b"ky")]);
    let sol = build_addon(&scratch, "sol", "1.0.0", "game", &[("Sol.pak", b"sol")]);
    let ky = store.install_addon(&ky, NOW, true).unwrap();
    let sol = store.install_addon(&sol, NOW, true).unwrap();
    assert!(store.kept_plan(&game(), true).unwrap().is_empty());

    keep(&mut store, &ky.addon, true);
    keep(&mut store, &sol.addon, true);
    assert_eq!(store.kept_plan(&game(), true).unwrap().place.len(), 2);
    assert!(store.apply_kept(&game(), true).unwrap().is_empty());
    let kept = mods.join(KEPT_DIR);
    assert_eq!(std::fs::read(kept.join("01-ky/Ky.pak")).unwrap(), b"ky");
    assert_eq!(std::fs::read(kept.join("02-sol/Sol.pak")).unwrap(), b"sol");
    assert!(store.kept_plan(&game(), true).unwrap().is_empty());
    let manifest = store
        .manifest(&store.active_digest(&game()).unwrap())
        .unwrap();
    assert!(store
        .session_addons(&game(), &manifest)
        .iter()
        .all(|active| active.kept));

    store.move_addon(&sol.addon, true).unwrap();
    store.apply_kept(&game(), true).unwrap();
    assert!(kept.join("01-sol/Sol.pak").is_file());
    assert!(kept.join("02-ky/Ky.pak").is_file());
    assert!(!kept.join("01-ky").exists());

    keep(&mut store, &sol.addon, false);
    store.apply_kept(&game(), true).unwrap();
    assert!(!kept.join("01-sol").exists());
    assert!(!store.is_kept(store.addon(&sol.addon).unwrap()));

    store.apply_kept(&game(), false).unwrap();
    assert!(!kept.exists());
    assert_eq!(std::fs::read(mods.join("Mine.pak")).unwrap(), b"mine");
    assert!(store.ledger().unwrap().placed.is_empty());
}

#[test]
fn a_file_changed_in_the_game_is_left_there() {
    let (scratch, mut store, mods) = setup("kept-changed");
    let ky = build_addon(&scratch, "ky", "1.0.0", "game", &[("Ky.pak", b"ky")]);
    let ky = store.install_addon(&ky, NOW, true).unwrap();
    keep(&mut store, &ky.addon, true);
    store.apply_kept(&game(), true).unwrap();
    let placed = mods.join(KEPT_DIR).join("01-ky/Ky.pak");
    std::fs::write(&placed, b"edited by hand").unwrap();
    let notes = store.apply_kept(&game(), false).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("changed after The Cabinet put it there"));
    assert_eq!(std::fs::read(&placed).unwrap(), b"edited by hand");
    assert!(store.ledger().unwrap().placed.is_empty());
}

#[test]
fn a_newer_build_of_a_kept_addon_replaces_its_files_in_the_game() {
    let (scratch, mut store, mods) = setup("kept-newer");
    let ky = build_addon(&scratch, "ky", "1.0.0", "game", &[("Ky.pak", b"ky")]);
    let ky = store.install_addon(&ky, NOW, true).unwrap();
    keep(&mut store, &ky.addon, true);
    store.apply_kept(&game(), true).unwrap();
    let newer = build_addon(&scratch, "ky", "1.1.0", "game", &[("Ky2.pak", b"ky2")]);
    let newer = store.install_addon(&newer, NOW + 1, false).unwrap();
    assert!(newer.keep);
    store.apply_kept(&game(), true).unwrap();
    let folder = mods.join(KEPT_DIR).join("01-ky");
    assert!(folder.join("Ky2.pak").is_file());
    assert!(!folder.join("Ky.pak").exists());
    let ledger = store.ledger().unwrap();
    assert_eq!(ledger.placed.len(), 1);
    assert_eq!(ledger.placed[0].digest, newer.digest);
}

#[test]
fn the_game_counts_as_running_by_its_program_name() {
    let names = ["GGST-Win64-Shipping.exe".to_string()];
    let wine = "/Applications/CrossOver.app/wine64-preloader C:\\Program Files (x86)\\Steam\\steamapps\\common\\GUILTY GEAR STRIVE\\RED\\Binaries\\Win64\\GGST-Win64-Shipping.exe -eac\n";
    assert_eq!(
        running(&names, wine).as_deref(),
        Some("GGST-Win64-Shipping.exe")
    );
    let tasklist =
        "\"steam.exe\",\"10\",\"Console\"\r\n\"ggst-win64-shipping.exe\",\"12\",\"Console\"\r\n";
    assert!(running(&names, tasklist).is_some());
    assert!(running(
        &names,
        "/usr/bin/zsh\n/opt/OtherGGST-Win64-Shipping.exe.bak\n"
    )
    .is_none());
}
