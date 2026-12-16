//! Thin wrapper around the `adb` command line tool.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct CmdOutput {
    pub code: i32,
    pub text: String,
    pub timed_out: bool,
    pub cancelled: bool,
}

impl CmdOutput {
    pub fn ok(&self) -> bool {
        self.code == 0 && !self.timed_out && !self.cancelled
    }
}

pub fn adb_bin() -> String {
    std::env::var("ADB").unwrap_or_else(|_| "adb".to_string())
}

fn run_proc(program: &str, args: &[String], timeout: Duration) -> CmdOutput {
    run_proc_inner(program, args, timeout, None)
}

fn run_proc_inner(
    program: &str,
    args: &[String],
    timeout: Duration,
    cancel: Option<&AtomicBool>,
) -> CmdOutput {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return CmdOutput {
                code: -1,
                text: format!("Impossible de lancer « {program} » : {e}. Installez adb (android-tools / platform-tools)."),
                timed_out: false,
                cancelled: false,
            }
        }
    };

    let mut stdout = child.stdout.take().expect("stdout pipe");
    let mut stderr = child.stderr.take().expect("stderr pipe");
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf);
        buf
    });

    let start = Instant::now();
    let mut timed_out = false;
    let mut cancelled = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
                    let _ = child.kill();
                    let _ = child.wait();
                    cancelled = true;
                    break None;
                }
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    timed_out = true;
                    break None;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => break None,
        }
    };

    let out_buf = out_thread.join().unwrap_or_default();
    let err_buf = err_thread.join().unwrap_or_default();
    let code = status
        .and_then(|s| s.code())
        .unwrap_or(if cancelled {
            -9
        } else if timed_out {
            124
        } else {
            -1
        });

    let mut text = String::from_utf8_lossy(&out_buf).into_owned();
    let err_text = String::from_utf8_lossy(&err_buf);
    if !err_text.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&err_text);
    }
    if cancelled {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str("[commande arrêtée par l'utilisateur]");
    } else if timed_out {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&format!(
            "[délai dépassé après {} s]",
            timeout.as_secs()
        ));
    }

    CmdOutput {
        code,
        text,
        timed_out,
        cancelled,
    }
}

/// Runs a raw shell command on the device and returns its stdout bytes (stderr ignored).
pub fn exec_out_bytes(serial: &str, command: &str, timeout: Duration) -> Vec<u8> {
    let args: Vec<String> = vec![
        "-s".into(),
        serial.into(),
        "exec-out".into(),
        command.into(),
    ];
    let mut cmd = Command::new(adb_bin());
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok(mut child) = cmd.spawn() else {
        return Vec::new();
    };
    let Some(mut stdout) = child.stdout.take() else {
        return Vec::new();
    };
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(_) => break,
        }
    }
    reader.join().unwrap_or_default()
}

fn adb(args: &[&str], timeout: Duration) -> CmdOutput {
    let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    run_proc(&adb_bin(), &owned, timeout)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub serial: String,
    pub state: String,
    pub model: String,
    pub product: String,
    pub device: String,
}

impl Device {
    /// True when Android is running and full adb features are available.
    pub fn online(&self) -> bool {
        self.state == "device"
    }

    /// True when adb can see the device (Android, recovery, sideload or rescue).
    pub fn adb_available(&self) -> bool {
        matches!(
            self.state.as_str(),
            "device" | "recovery" | "sideload" | "rescue"
        )
    }

    /// True when adb shell and adb reboot can be used in this mode.
    pub fn adb_shell_ok(&self) -> bool {
        matches!(self.state.as_str(), "device" | "recovery" | "rescue")
    }

    /// True when the device is in bootloader / fastboot mode.
    pub fn is_fastboot(&self) -> bool {
        matches!(self.state.as_str(), "fastboot" | "bootloader")
    }

    /// True when a Samsung phone is in Download mode and detected by Heimdall.
    pub fn is_heimdall(&self) -> bool {
        self.state == "download"
    }

    /// True when the device is detected in any mode (adb, fastboot or Heimdall).
    pub fn detected(&self) -> bool {
        self.adb_available() || self.is_fastboot() || self.is_heimdall()
    }

    pub fn display_name(&self) -> String {
        if self.model.is_empty() {
            self.serial.clone()
        } else {
            self.model.clone()
        }
    }

    pub fn state_label(&self) -> &str {
        match self.state.as_str() {
            "device" => "Connecté",
            "unauthorized" => "Non autorisé",
            "offline" => "Hors ligne",
            "recovery" => "Recovery",
            "sideload" => "Sideload",
            "rescue" => "Rescue",
            "bootloader" => "Bootloader",
            "fastboot" => "Fastboot",
            "download" => "Download (Heimdall)",
            "no permissions" => "Accès refusé",
            other => other,
        }
    }
}

pub fn list_devices() -> Result<Vec<Device>, String> {
    let out = adb(&["devices", "-l"], Duration::from_secs(12));
    if out.code == -1 {
        return Err(out.text.trim().to_string());
    }
    if out.timed_out {
        return Err("adb ne répond pas (délai dépassé).".to_string());
    }
    if out.code != 0 && out.text.trim().is_empty() {
        return Err(format!("adb a échoué (code {}).", out.code));
    }

    let mut devices = Vec::new();
    for line in out.text.lines().skip(1) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('*') {
            continue;
        }
        let mut it = line.split_whitespace();
        let Some(serial) = it.next() else { continue };
        let Some(state) = it.next() else { continue };
        let mut model = String::new();
        let mut product = String::new();
        let mut device = String::new();
        for tok in it {
            if let Some(v) = tok.strip_prefix("model:") {
                model = v.replace('_', " ");
            } else if let Some(v) = tok.strip_prefix("product:") {
                product = v.replace('_', " ");
            } else if let Some(v) = tok.strip_prefix("device:") {
                device = v.to_string();
            }
        }
        devices.push(Device {
            serial: serial.to_string(),
            state: state.to_string(),
            model,
            product,
            device,
        });
    }
    Ok(devices)
}

pub fn shell(serial: &str, command: &str, timeout: Duration) -> CmdOutput {
    adb(&["-s", serial, "shell", command], timeout)
}

/// Same as `shell`, but the process can be killed early by setting `cancel` to true.
pub fn shell_cancellable(
    serial: &str,
    command: &str,
    timeout: Duration,
    cancel: Arc<AtomicBool>,
) -> CmdOutput {
    let args: Vec<String> = vec![
        "-s".into(),
        serial.into(),
        "shell".into(),
        command.into(),
    ];
    run_proc_inner(&adb_bin(), &args, timeout, Some(cancel.as_ref()))
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeviceInfo {
    pub serial: String,
    pub manufacturer: String,
    pub model: String,
    pub release: String,
    pub sdk: String,
    pub abi: String,
    pub slot: String,
    pub battery: String,
}

pub fn device_info(serial: &str) -> DeviceInfo {
    let mut info = DeviceInfo {
        serial: serial.to_string(),
        ..Default::default()
    };
    let props = [
        "ro.product.manufacturer",
        "ro.product.model",
        "ro.build.version.release",
        "ro.build.version.sdk",
        "ro.product.cpu.abi",
        "ro.boot.slot_suffix",
    ];
    let cmd = props
        .iter()
        .map(|p| format!("getprop {p}"))
        .collect::<Vec<_>>()
        .join("; ");
    let out = shell(serial, &cmd, Duration::from_secs(12));
    if !out.ok() {
        return info;
    }
    let lines: Vec<&str> = out.text.lines().map(|l| l.trim()).collect();
    let get = |i: usize| lines.get(i).copied().unwrap_or("").to_string();
    info.manufacturer = get(0);
    info.model = get(1);
    info.release = get(2);
    info.sdk = get(3);
    info.abi = get(4);
    info.slot = get(5);

    let bat = shell(
        serial,
        "dumpsys battery | grep -m1 level",
        Duration::from_secs(8),
    );
    if bat.ok() {
        if let Some(v) = bat.text.trim().strip_prefix("level:") {
            info.battery = v.trim().to_string();
        }
    }
    info
}

pub fn install_apk(serial: &str, path: &str, replace: bool, downgrade: bool) -> CmdOutput {
    let mut args: Vec<String> = vec![
        "-s".into(),
        serial.into(),
        "install".into(),
    ];
    if replace {
        args.push("-r".into());
    }
    if downgrade {
        args.push("-d".into());
    }
    args.push(path.into());
    run_proc(&adb_bin(), &args, Duration::from_secs(300))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RebootMode {
    System,
    Recovery,
    Bootloader,
    Fastboot,
    Edl,
    Download,
    PowerOff,
}

impl RebootMode {
    pub const ALL: [RebootMode; 6] = [
        RebootMode::System,
        RebootMode::Recovery,
        RebootMode::Bootloader,
        RebootMode::Fastboot,
        RebootMode::Edl,
        RebootMode::PowerOff,
    ];

    pub const SAMSUNG: [RebootMode; 4] = [
        RebootMode::System,
        RebootMode::Recovery,
        RebootMode::Download,
        RebootMode::PowerOff,
    ];

    pub const GENERIC: [RebootMode; 5] = [
        RebootMode::System,
        RebootMode::Recovery,
        RebootMode::Bootloader,
        RebootMode::Fastboot,
        RebootMode::PowerOff,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RebootMode::System => "Système",
            RebootMode::Recovery => "Recovery",
            RebootMode::Bootloader => "Bootloader",
            RebootMode::Fastboot => "Fastbootd",
            RebootMode::Edl => "EDL",
            RebootMode::Download => "Download",
            RebootMode::PowerOff => "Éteindre",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            RebootMode::System => "Redémarrage normal du téléphone",
            RebootMode::Recovery => "Mode de récupération",
            RebootMode::Bootloader => "Fastboot / bootloader",
            RebootMode::Fastboot => "Fastboot utilisateur (userspace)",
            RebootMode::Edl => "Mode urgence Qualcomm (Xiaomi)",
            RebootMode::Download => "Mode Download (Odin / Heimdall)",
            RebootMode::PowerOff => "Couper l'alimentation",
        }
    }

    pub fn confirm_title(self) -> &'static str {
        match self {
            RebootMode::System => "Redémarrer le téléphone ?",
            RebootMode::Recovery => "Démarrer en mode Recovery ?",
            RebootMode::Bootloader => "Démarrer en mode Bootloader ?",
            RebootMode::Fastboot => "Démarrer en mode Fastbootd ?",
            RebootMode::Edl => "Passer en mode EDL ?",
            RebootMode::Download => "Démarrer en mode Download ?",
            RebootMode::PowerOff => "Éteindre le téléphone ?",
        }
    }

    pub fn confirm_body(self) -> &'static str {
        match self {
            RebootMode::System => "Le téléphone redémarre normalement dans Android.",
            RebootMode::Recovery => "Le téléphone redémarre dans le menu de récupération. Utilisez les touches volume pour naviguer.",
            RebootMode::Bootloader => "Le téléphone redémarre dans le bootloader (Fastboot). Pour en sortir, maintenez le bouton Marche/Arrêt.",
            RebootMode::Fastboot => "Le téléphone redémarre dans Fastbootd, le mode fastboot utilisateur. Certaines opérations de flashage y sont disponibles.",
            RebootMode::Edl => "Le téléphone passe en mode Emergency Download (Qualcomm). L'écran reste noir : c'est normal. Ce mode sert à flasher avec QFIL ou MiFlash.",
            RebootMode::Download => "Le téléphone Samsung redémarre en mode Download. Ce mode sert à flasher avec Odin ou Heimdall. Ne débranchez pas le câble pendant une écriture.",
            RebootMode::PowerOff => "Le téléphone s'éteint complètement. Le débogage USB ne sera plus disponible tant qu'il n'est pas rallumé.",
        }
    }

    pub fn danger(self) -> bool {
        matches!(self, RebootMode::Edl | RebootMode::PowerOff)
    }

    fn adb_args(self, serial: &str) -> Vec<String> {
        let s = serial.to_string();
        match self {
            RebootMode::System => vec!["-s".into(), s, "reboot".into()],
            RebootMode::Recovery => vec!["-s".into(), s, "reboot".into(), "recovery".into()],
            RebootMode::Bootloader => vec!["-s".into(), s, "reboot".into(), "bootloader".into()],
            RebootMode::Fastboot => vec!["-s".into(), s, "reboot".into(), "fastboot".into()],
            RebootMode::Edl => vec!["-s".into(), s, "reboot".into(), "edl".into()],
            RebootMode::Download => vec!["-s".into(), s, "reboot".into(), "download".into()],
            RebootMode::PowerOff => vec!["-s".into(), s, "shell".into(), "reboot".into(), "-p".into()],
        }
    }
}

/// Reboot modes available for a given manufacturer.
pub fn reboot_modes_for(brand: &str) -> &'static [RebootMode] {
    let b = brand.trim().to_ascii_lowercase();
    if b.is_empty() {
        &RebootMode::ALL
    } else if b.contains("samsung") {
        &RebootMode::SAMSUNG
    } else if b.contains("xiaomi")
        || b.contains("redmi")
        || b.contains("poco")
        || b.contains("black shark")
    {
        &RebootMode::ALL
    } else {
        &RebootMode::GENERIC
    }
}

pub fn reboot(serial: &str, mode: RebootMode) -> CmdOutput {
    let args = mode.adb_args(serial);
    run_proc(&adb_bin(), &args, Duration::from_secs(25))
}

// --------------------------------------------------------------- applications

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppInfo {
    pub package: String,
    pub apk_path: String,
    pub system: bool,
}

/// Lists the installed applications (user and system) with their base APK path.
pub fn list_apps(serial: &str) -> Result<Vec<AppInfo>, String> {
    let out = shell(
        serial,
        "pm list packages -3 -f; echo '---SYSTEM---'; pm list packages -s -f",
        Duration::from_secs(45),
    );
    if !out.ok() {
        let msg = out.text.trim();
        return Err(if msg.is_empty() {
            "Impossible de lire la liste des applications.".to_string()
        } else {
            msg.lines().next().unwrap_or(msg).to_string()
        });
    }
    let mut apps: Vec<AppInfo> = Vec::new();
    let mut system = false;
    for line in out.text.lines() {
        let line = line.trim();
        if line == "---SYSTEM---" {
            system = true;
            continue;
        }
        let Some(rest) = line.strip_prefix("package:") else {
            continue;
        };
        let (path, package) = match rest.rsplit_once('=') {
            Some((p, n)) => (p, n),
            None => ("", rest),
        };
        let package = package.trim();
        if package.is_empty() || apps.iter().any(|a| a.package == package) {
            continue;
        }
        apps.push(AppInfo {
            package: package.to_string(),
            apk_path: path.trim().to_string(),
            system,
        });
    }
    apps.sort_by(|a, b| a.package.to_lowercase().cmp(&b.package.to_lowercase()));
    Ok(apps)
}

fn valid_pkg(package: &str) -> bool {
    !package.is_empty()
        && package
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
}

fn invalid_pkg() -> CmdOutput {
    CmdOutput {
        code: -1,
        text: "Nom de paquet invalide.".to_string(),
        timed_out: false,
        cancelled: false,
    }
}

/// Clears only the cache of an application.
///
/// Recent Android versions refuse `pm clear --cache-only` for the shell user
/// (missing `INTERNAL_DELETE_CACHE_FILES` permission), so the cache folders are
/// emptied with root when `su` is available. Without root, the official command
/// is tried as a fallback.
pub fn app_clear_cache(serial: &str, package: &str) -> CmdOutput {
    if !valid_pkg(package) {
        return invalid_pkg();
    }
    let p = package;
    let root_cmd = format!(
        "su -c 'rm -rf /data/user/0/{p}/cache/* /data/user/0/{p}/code_cache/* /data/data/{p}/cache/* /data/data/{p}/code_cache/* /data/media/0/Android/data/{p}/cache/* 2>/dev/null; echo Success'"
    );
    let out = shell(serial, &root_cmd, Duration::from_secs(30));
    if out.ok() && !out.timed_out && out.text.contains("Success") {
        return CmdOutput {
            code: 0,
            text: "Success".to_string(),
            timed_out: false,
            cancelled: false,
        };
    }
    let out2 = shell(
        serial,
        &format!("pm clear --cache-only '{package}'"),
        Duration::from_secs(20),
    );
    if out2.ok() && !out2.timed_out && out2.text.contains("Success") {
        return out2;
    }
    if out2.timed_out {
        return CmdOutput {
            code: 1,
            text: "Vidage du cache impossible : le téléphone n'est pas rooté et Android refuse pm clear --cache-only.".to_string(),
            timed_out: false,
            cancelled: false,
        };
    }
    out2
}

/// Clears all data and storage of an application (`pm clear`).
pub fn app_clear_data(serial: &str, package: &str) -> CmdOutput {
    if !valid_pkg(package) {
        return invalid_pkg();
    }
    shell(
        serial,
        &format!("pm clear '{package}'"),
        Duration::from_secs(180),
    )
}

/// Stops an application immediately.
pub fn app_force_stop(serial: &str, package: &str) -> CmdOutput {
    if !valid_pkg(package) {
        return invalid_pkg();
    }
    shell(
        serial,
        &format!("am force-stop '{package}'"),
        Duration::from_secs(30),
    )
}

/// Uninstalls an application from the device.
pub fn uninstall_app(serial: &str, package: &str) -> CmdOutput {
    if !valid_pkg(package) {
        return invalid_pkg();
    }
    adb(&["-s", serial, "uninstall", package], Duration::from_secs(120))
}

// ------------------------------------------------------------------- scrcpy

pub fn scrcpy_bin() -> String {
    std::env::var("SCRCPY").unwrap_or_else(|_| "scrcpy".to_string())
}

/// Returns the first line of `scrcpy --version` (e.g. "scrcpy 5.1"), or None
/// when scrcpy is not installed / cannot be started.
pub fn scrcpy_version() -> Option<String> {
    let out = run_proc(&scrcpy_bin(), &["--version".to_string()], Duration::from_secs(6));
    if out.code == 0 && !out.timed_out {
        out.text
            .lines()
            .map(|l| l.trim())
            .find(|l| !l.is_empty())
            .map(|l| l.split(" <").next().unwrap_or(l).trim().to_string())
    } else {
        None
    }
}
