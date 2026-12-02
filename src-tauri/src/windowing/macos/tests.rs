use super::*;

#[test]
fn window_host_reports_macos() {
    let host = MacosWindowHost::default();
    assert_eq!(host.platform(), "macos");
    let status = host.status();
    assert!(status.supported);
}

#[test]
fn rejects_invalid_rect_before_touching_the_window() {
    let host = MacosWindowHost::default();
    let result = host.place(1, Rect::new(0.0, 0.0, 0.0, 0.0));
    assert!(result.is_err());
    assert_eq!(result.unwrap_err().to_string(), "invalid viewport rect");
}

#[test]
fn lists_no_windows_without_owner_pids() {
    let host = MacosWindowHost::default();
    assert!(host.list_windows(&[]).unwrap().is_empty());
}

#[test]
fn does_not_fall_back_to_unrelated_windows() {
    let host = MacosWindowHost::default();
    let windows = host.list_windows(&[-1]).unwrap();
    assert!(
        windows.is_empty(),
        "a pid with no matching window must not surface unrelated windows"
    );
}

#[test]
fn framing_windows_have_stable_keys() {
    let key = CFString::new("X");
    assert_eq!(key.to_string(), "X");
}

#[test]
#[ignore = "reads the live macOS on-screen window list"]
fn live_lists_windows() {
    let windows = enumerate_windows();
    eprintln!("windowing: found {} on-screen windows", windows.len());
    for window in windows.iter().take(20) {
        eprintln!(
            "windowing: id={} pid={} size={}x{} owner={:?} has_title={}",
            window.id,
            window.owner_pid,
            window.bounds.width.round(),
            window.bounds.height.round(),
            window.owner_name,
            !window.title.is_empty()
        );
    }
    assert!(
        !windows.is_empty(),
        "expected at least one on-screen window"
    );
}

#[test]
#[ignore = "reads the live macOS Accessibility permission state"]
fn live_reports_permission() {
    eprintln!("windowing: accessibility trusted = {}", is_trusted());
}
