use crate::error::CommandResult;
use cabinet_helper::protocol::Entry;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HelperStatus {
    pub supported: bool,
    pub installed: bool,
    pub ready: bool,
    pub expected_version: u32,
    pub entries: Vec<Entry>,
    pub error: Option<String>,
    pub blocked: Vec<String>,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod system {
    use super::HelperStatus;
    use crate::cartridge::privileged;
    use cabinet_helper::approvals::Approvals;
    use cabinet_helper::protocol::VERSION;
    use cabinet_helper::system::INSTALLED;
    use std::path::{Path, PathBuf};

    const BUNDLED: &str = "cabinet-helper";
    #[cfg(target_os = "macos")]
    const SCRIPT: &[&str] = &[
        "on run argv",
        "set command to \"\"",
        "repeat with piece in rest of argv",
        "set command to command & quoted form of piece & \" \"",
        "end repeat",
        "do shell script command with prompt (item 1 of argv) with administrator privileges",
        "end run",
    ];

    pub fn status() -> HelperStatus {
        let helper = privileged::system_socket();
        let installed = !helper.absent();
        let entries = if installed {
            helper.connect().and_then(|mut client| client.status())
        } else {
            Ok(Vec::new())
        };
        HelperStatus {
            supported: true,
            installed,
            ready: installed && entries.is_ok(),
            expected_version: VERSION,
            error: entries.as_ref().err().cloned(),
            entries: entries.unwrap_or_default(),
            blocked: Vec::new(),
        }
    }

    fn bundled() -> crate::error::Result<PathBuf> {
        let exe = std::env::current_exe()?;
        let path = exe.with_file_name(BUNDLED);
        if path.is_file() {
            Ok(path)
        } else {
            Err(format!(
                "the helper program is missing from this build ({})",
                path.display()
            )
            .into())
        }
    }

    #[cfg(target_os = "macos")]
    fn as_admin(prompt: &str, program: &Path, args: &[&str]) -> crate::error::Result<()> {
        let mut command = crate::process::command("/usr/bin/osascript");
        for line in SCRIPT {
            command.args(["-e", line]);
        }
        let output = command
            .current_dir("/")
            .arg(prompt)
            .arg(program)
            .args(args)
            .output()?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("-128") {
            return Err("the administrator prompt was cancelled".into());
        }
        Err(format!("the helper could not be changed: {}", stderr.trim()).into())
    }

    #[cfg(target_os = "linux")]
    fn as_admin(prompt: &str, program: &Path, args: &[&str]) -> crate::error::Result<()> {
        log::info!("{prompt}");
        let output = crate::process::command(PKEXEC)
            .arg(program)
            .args(args)
            .output()
            .map_err(|err| format!("cannot run {PKEXEC}: {err}"))?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        match output.status.code() {
            Some(126) => Err("the administrator prompt was cancelled".into()),
            Some(127) => Err(format!(
                "the administrator prompt was refused or no authentication agent is running: {}",
                stderr.trim()
            )
            .into()),
            _ => Err(format!("the helper could not be changed: {}", stderr.trim()).into()),
        }
    }

    #[cfg(target_os = "linux")]
    const PKEXEC: &str = "/usr/bin/pkexec";

    struct Staged(PathBuf);

    impl Staged {
        fn copy(source: &Path) -> crate::error::Result<Self> {
            use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
            let dir =
                std::env::temp_dir().join(format!("the-cabinet-helper-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
            let staged = Self(dir);
            let program = staged.program();
            std::fs::copy(source, &program)?;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700))?;
            Ok(staged)
        }

        fn program(&self) -> PathBuf {
            self.0.join(BUNDLED)
        }
    }

    impl Drop for Staged {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn install_args(uid: &str, approvals: &Approvals) -> Vec<String> {
        let mut args = vec!["install".to_string(), "--uid".to_string(), uid.to_string()];
        args.extend(approvals.args());
        args
    }

    #[cfg(target_os = "macos")]
    pub fn install(approvals: &Approvals) -> crate::error::Result<()> {
        let uid = unsafe { libc::getuid() }.to_string();
        let staged = Staged::copy(&bundled()?)?;
        let args = install_args(&uid, approvals);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        as_admin(&super::install_prompt(approvals), &staged.program(), &args)
    }

    #[cfg(target_os = "linux")]
    pub fn install(approvals: &Approvals) -> crate::error::Result<()> {
        let uid = unsafe { libc::getuid() }.to_string();
        let staged = Staged::copy(&bundled()?)?;
        let args = install_args(&uid, approvals);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        as_admin(&super::install_prompt(approvals), &staged.program(), &args)
    }

    pub fn uninstall() -> crate::error::Result<()> {
        as_admin(
            "The Cabinet wants to remove its helper and undo every change it still holds.",
            Path::new(INSTALLED),
            &["uninstall"],
        )
    }
}

#[cfg(windows)]
mod system {
    use super::HelperStatus;
    use crate::cartridge::privileged;
    use cabinet_helper::approvals::Approvals;
    use cabinet_helper::protocol::VERSION;
    use cabinet_helper::win;
    use std::path::{Path, PathBuf};
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, WaitForSingleObject, INFINITE,
    };
    use windows_sys::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };

    const BUNDLED: &str = "cabinet-helper.exe";

    pub fn status() -> HelperStatus {
        let helper = privileged::ServiceHelper;
        let installed = !helper.absent();
        let entries = if installed {
            helper.connect().and_then(|mut client| client.status())
        } else {
            Ok(Vec::new())
        };
        HelperStatus {
            supported: true,
            installed,
            ready: installed && entries.is_ok(),
            expected_version: VERSION,
            error: entries.as_ref().err().cloned(),
            entries: entries.unwrap_or_default(),
            blocked: Vec::new(),
        }
    }

    fn bundled() -> crate::error::Result<PathBuf> {
        let exe = std::env::current_exe()?;
        let path = exe.with_file_name(BUNDLED);
        if path.is_file() {
            Ok(path)
        } else {
            Err(format!(
                "the helper program is missing from this build ({})",
                path.display()
            )
            .into())
        }
    }

    fn as_admin(program: &Path, args: &str) -> crate::error::Result<()> {
        let verb = win::wide("runas");
        let file = win::wide(program);
        let parameters = win::wide(args);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: verb.as_ptr(),
            lpFile: file.as_ptr(),
            lpParameters: parameters.as_ptr(),
            nShow: 0,
            ..Default::default()
        };
        if unsafe { ShellExecuteExW(&mut info) } == 0 {
            if unsafe { GetLastError() } == ERROR_CANCELLED {
                return Err("the administrator prompt was cancelled".into());
            }
            return Err(win::last_error("cannot start the helper as an administrator").into());
        }
        if info.hProcess.is_null() {
            return Err("the helper did not start as an administrator".into());
        }
        let mut code = 1;
        unsafe {
            WaitForSingleObject(info.hProcess, INFINITE);
            GetExitCodeProcess(info.hProcess, &mut code);
            CloseHandle(info.hProcess);
        }
        if code == 0 {
            Ok(())
        } else {
            Err(format!("the helper could not be changed (exit code {code})").into())
        }
    }

    pub fn install(approvals: &Approvals) -> crate::error::Result<()> {
        log::info!("{}", super::install_prompt(approvals));
        let user = win::current_user()?;
        let mut command = format!("install --sid {user}");
        for arg in approvals.args() {
            command.push_str(&format!(" \"{arg}\""));
        }
        as_admin(&bundled()?, &command)
    }

    pub fn uninstall() -> crate::error::Result<()> {
        log::info!("The Cabinet wants to remove its helper and undo every change it still holds.");
        as_admin(&bundled()?, "uninstall")
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod system {
    use super::HelperStatus;

    const UNAVAILABLE: &str = "The Cabinet's helper is not available on this system yet";

    pub fn status() -> HelperStatus {
        HelperStatus {
            supported: false,
            installed: false,
            ready: false,
            expected_version: cabinet_helper::protocol::VERSION,
            entries: Vec::new(),
            error: None,
            blocked: Vec::new(),
        }
    }

    pub fn install(_: &cabinet_helper::approvals::Approvals) -> crate::error::Result<()> {
        Err(UNAVAILABLE.into())
    }

    pub fn uninstall() -> crate::error::Result<()> {
        Err(UNAVAILABLE.into())
    }
}

pub fn status() -> HelperStatus {
    system::status()
}

#[tauri::command(async)]
pub fn helper_status(app: tauri::AppHandle) -> HelperStatus {
    let mut status = status();
    let Some(helper) = crate::cartridge::privileged::system().filter(|_| status.supported) else {
        return status;
    };
    let compared = super::cartridge::with_store(&app, |store| {
        Ok(crate::cartridge::privileged::approvals(store))
    })
    .map_err(|err| err.to_string())
    .and_then(|needed| {
        crate::cartridge::privileged::blocked(&needed, status.ready.then_some(helper.as_ref()))
    });
    match compared {
        Ok(blocked) => status.blocked = blocked,
        Err(err) => log::warn!("cannot compare the helper's approvals: {err}"),
    }
    status
}

const INSTALL_PROMPT: &str = "The Cabinet wants to install its helper, which makes the system changes a cartridge was approved for and undoes them afterwards.";

fn install_prompt(approvals: &cabinet_helper::approvals::Approvals) -> String {
    let mut prompt = INSTALL_PROMPT.to_string();
    for owned in &approvals.owners {
        let (publisher, id) = owned.owner.split_once('/').unwrap_or(("", &owned.owner));
        let mut allows = Vec::new();
        if !owned.names.is_empty() {
            allows.push(format!(
                "point these names at a friend's machine during a session: {}",
                owned.names.join(", ")
            ));
        }
        if !owned.programs.is_empty() {
            allows.push(format!(
                "let players on your tailnet reach these programs during a session: {}",
                owned.programs.join(", ")
            ));
        }
        prompt.push_str(&format!(
            " For the cartridge {id} (publisher key {publisher}) it may {}.",
            allows.join("; and ")
        ));
    }
    prompt
}

#[tauri::command(async)]
pub fn helper_install(app: tauri::AppHandle) -> CommandResult<HelperStatus> {
    let approvals = super::cartridge::with_store(&app, |store| {
        Ok(crate::cartridge::privileged::approvals(store))
    })?;
    install(&approvals)
}

pub fn install(approvals: &cabinet_helper::approvals::Approvals) -> CommandResult<HelperStatus> {
    use crate::constants::{HELPER_READY_POLL, HELPER_READY_TIMEOUT};
    system::install(approvals)?;
    let deadline = std::time::Instant::now() + HELPER_READY_TIMEOUT;
    loop {
        let status = system::status();
        if status.ready || std::time::Instant::now() >= deadline {
            return Ok(status);
        }
        std::thread::sleep(HELPER_READY_POLL);
    }
}

#[tauri::command(async)]
pub fn helper_uninstall() -> CommandResult<HelperStatus> {
    system::uninstall()?;
    Ok(system::status())
}

pub fn sweep_on_startup() {
    let Some(helper) = crate::cartridge::privileged::system() else {
        return;
    };
    tauri::async_runtime::spawn_blocking(move || match helper.sweep() {
        Ok(0) => {}
        Ok(undone) => log::info!("the helper undid {undone} change(s) left by an earlier run"),
        Err(err) => log::warn!("cannot ask the helper to clean up: {err}"),
    });
}
