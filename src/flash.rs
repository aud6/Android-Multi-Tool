//! Flashage de partitions via fastboot : analyse des images boot, diagnostics
//! de l'appareil, sauvegarde de la partition et déroulement du flashage.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::adb::{self, CmdOutput};

pub const PARTITION_BASE: &str = "boot";

pub const STEP_TITLES: [&str; 6] = [
    "Sauvegarde de la partition actuelle",
    "Passage en mode bootloader",
    "Contrôles dans le bootloader",
    "Écriture de l'image",
    "Redémarrage du téléphone",
    "Retour dans Android",
];

pub const BOOT_STEP_TITLES: [&str; 6] = [
    "Sauvegarde de la partition actuelle",
    "Passage en mode bootloader",
    "Contrôles dans le bootloader",
    "Démarrage temporaire de l'image",
    "Redémarrage du téléphone",
    "Retour dans Android",
];

pub const HEIMDALL_STEP_TITLES: [&str; 6] = [
    "Sauvegarde de la partition actuelle",
    "Détection du téléphone en mode Download",
    "Contrôles Heimdall",
    "Écriture de l'image avec Heimdall",
    "Redémarrage du téléphone",
    "Retour dans Android",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashMode {
    Flash,
    Boot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashBackend {
    Fastboot,
    Heimdall,
}

pub fn step_titles(mode: FlashMode, backend: FlashBackend) -> &'static [&'static str; 6] {
    if backend == FlashBackend::Heimdall {
        return &HEIMDALL_STEP_TITLES;
    }
    match mode {
        FlashMode::Flash => &STEP_TITLES,
        FlashMode::Boot => &BOOT_STEP_TITLES,
    }
}

pub const PARTITION_PRESETS: &[&str] = &[
    "boot",
    "init_boot",
    "recovery",
    "vendor_boot",
    "vendor",
    "dtbo",
    "vbmeta",
    "vbmeta_system",
    "system",
    "product",
    "odm",
    "system_ext",
];

/// Partitions whose write is refused: bootloader firmware, radio/IMEI data,
/// critical metadata or data-erasing partitions.
pub const BLOCKED_PARTITIONS: &[&str] = &[
    "bootloader",
    "abl",
    "xbl",
    "xbl_config",
    "aop",
    "tz",
    "hyp",
    "devcfg",
    "keymaster",
    "cmnlib",
    "cmnlib64",
    "modem",
    "modemst1",
    "modemst2",
    "fsg",
    "fsc",
    "persist",
    "misc",
    "frp",
    "devinfo",
    "userdata",
    "super",
    "metadata",
];

const UNSLOTTED_PARTITIONS: &[&str] = &[
    "super",
    "userdata",
    "misc",
    "persist",
    "modem",
    "modemst1",
    "modemst2",
    "fsg",
    "fsc",
    "frp",
    "devinfo",
    "metadata",
    "bootloader",
    "abl",
    "xbl",
    "xbl_config",
    "aop",
    "tz",
    "hyp",
    "devcfg",
    "keymaster",
    "cmnlib",
    "cmnlib64",
];

pub fn partition_name(slot: &str) -> String {
    let slot = slot.trim().trim_start_matches('_');
    if slot.is_empty() {
        PARTITION_BASE.to_string()
    } else {
        format!("{PARTITION_BASE}_{slot}")
    }
}

pub fn partition_base(partition: &str) -> &str {
    let p = partition.trim();
    if p.len() > 2
        && (p.ends_with("_a")
            || p.ends_with("_b")
            || p.ends_with("_A")
            || p.ends_with("_B"))
    {
        &p[..p.len() - 2]
    } else {
        p
    }
}

/// Returns the exact partition name, adding the active slot suffix when needed.
pub fn effective_partition(input: &str, slot: &str) -> String {
    let p = input.trim().to_lowercase();
    if p.is_empty() {
        return p;
    }
    if p.ends_with("_a") || p.ends_with("_b") {
        return p;
    }
    let slot = slot.trim().trim_start_matches('_');
    let slot = if slot.len() > 1 { &slot[..1] } else { slot };
    if slot == "a" || slot == "b" {
        if !UNSLOTTED_PARTITIONS.iter().any(|u| *u == p.as_str()) {
            return format!("{p}_{slot}");
        }
    }
    p
}

pub fn partition_blocked(partition: &str) -> bool {
    let base = partition_base(partition).to_lowercase();
    BLOCKED_PARTITIONS.iter().any(|b| *b == base)
}

// ------------------------------------------------------------------ processus

pub fn fastboot_bin() -> String {
    std::env::var("FASTBOOT").unwrap_or_else(|_| "fastboot".to_string())
}

pub fn heimdall_bin() -> String {
    std::env::var("HEIMDALL").unwrap_or_else(|_| "heimdall".to_string())
}

/// True when a Samsung phone is connected in Download mode and visible to Heimdall.
pub fn heimdall_detect() -> bool {
    let out = run_local(&heimdall_bin(), &["detect".to_string()], Duration::from_secs(5));
    let low = out.text.to_lowercase();
    out.code == 0 && !out.timed_out && !low.contains("failed to detect")
}

/// Heimdall PIT partition names are uppercase and do not use the fastboot slot suffix.
pub fn effective_heimdall_partition(input: &str) -> String {
    input.trim().to_uppercase()
}

fn heimdall_success(out: &CmdOutput) -> bool {
    let low = out.text.to_lowercase();
    out.code == 0
        && !out.timed_out
        && !low.contains("error")
        && !low.contains("failed")
}

pub fn heimdall_print_pit(file: Option<&Path>) -> CmdOutput {
    let mut args = vec!["print-pit".to_string(), "--no-reboot".to_string()];
    if let Some(f) = file {
        args.push("--file".to_string());
        args.push(f.to_string_lossy().to_string());
    }
    run_local(&heimdall_bin(), &args, Duration::from_secs(120))
}

pub fn heimdall_download_pit(output: &Path) -> CmdOutput {
    let args = vec![
        "download-pit".to_string(),
        "--output".to_string(),
        output.to_string_lossy().to_string(),
        "--no-reboot".to_string(),
    ];
    run_local(&heimdall_bin(), &args, Duration::from_secs(120))
}

pub fn heimdall_close_pc_screen(no_reboot: bool) -> CmdOutput {
    let mut args = vec!["close-pc-screen".to_string()];
    if no_reboot {
        args.push("--no-reboot".to_string());
    }
    run_local(&heimdall_bin(), &args, Duration::from_secs(60))
}

pub fn heimdall_detect_output() -> CmdOutput {
    run_local(&heimdall_bin(), &["detect".to_string()], Duration::from_secs(5))
}

pub fn heimdall_info() -> CmdOutput {
    run_local(&heimdall_bin(), &["info".to_string()], Duration::from_secs(10))
}

/// Default destination for a downloaded PIT file.
pub fn default_pit_path() -> PathBuf {
    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/"));
    let dir = if home.join("Downloads").is_dir() {
        home.join("Downloads")
    } else {
        home
    };
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    dir.join(format!("pit-samsung-{secs}.pit"))
}

/// Runs a local command and merges stdout + stderr, with a timeout.
pub fn run_local(program: &str, args: &[String], timeout: Duration) -> CmdOutput {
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
                text: format!(
                    "Impossible de lancer « {program} » : {e}. Installez fastboot (android-tools / platform-tools)."
                ),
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
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    timed_out = true;
                    break None;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => break None,
        }
    };
    let out_buf = out_thread.join().unwrap_or_default();
    let err_buf = err_thread.join().unwrap_or_default();
    let code = status
        .and_then(|s| s.code())
        .unwrap_or(if timed_out { 124 } else { -1 });
    let mut text = String::from_utf8_lossy(&out_buf).into_owned();
    let err_text = String::from_utf8_lossy(&err_buf);
    if !err_text.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&err_text);
    }
    if timed_out {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&format!("[délai dépassé après {} s]", timeout.as_secs()));
    }
    CmdOutput {
        code,
        text,
        timed_out,
        cancelled: false,
    }
}

/// Lists serials of devices currently visible to fastboot.
pub fn fastboot_devices() -> Vec<String> {
    let out = run_local(&fastboot_bin(), &["devices".to_string()], Duration::from_secs(8));
    let mut list = Vec::new();
    for line in out.text.lines() {
        let mut it = line.split_whitespace();
        let Some(serial) = it.next() else { continue };
        let Some(state) = it.next() else { continue };
        if state == "fastboot" {
            list.push(serial.to_string());
        }
    }
    list
}

/// Checks that fastboot flashing is supported for this device.
/// In recovery mode, the manufacturer is read with adb and Samsung devices
/// (which use Download/Odin instead of fastboot) are refused.
pub fn fastboot_support(serial: &str, state: &str) -> Result<String, String> {
    let ver = run_local(&fastboot_bin(), &["--version".to_string()], Duration::from_secs(5));
    let fb_ok = ver.code == 0 && !ver.timed_out;
    if state == "recovery" {
        let script = "getprop ro.product.manufacturer; getprop ro.product.model; getprop ro.product.device; getprop ro.product.brand; getprop ro.product.name; getprop ro.bootloader";
        let out = adb::shell(serial, script, Duration::from_secs(10));
        let props: Vec<&str> = out.text.lines().map(|l| l.trim()).collect();
        let non_empty: Vec<&str> = props.iter().copied().filter(|s| !s.is_empty()).collect();
        if !out.ok() || non_empty.is_empty() {
            return Err(
                "Impossible de vérifier le support fastboot en mode Recovery. Démarrez le téléphone en mode Bootloader pour flasher."
                    .to_string(),
            );
        }
        let hay = non_empty.join(" ").to_lowercase();
        let model = props.get(1).copied().unwrap_or("");
        if hay.contains("samsung")
            || model.starts_with("SM-")
            || model.starts_with("GT-")
            || non_empty.iter().any(|p| p.starts_with("SM-") || p.starts_with("GT-"))
        {
            return Err(
                "Ce téléphone Samsung ne prend pas en charge fastboot : il utilise le mode Download (Odin / Heimdall). Redémarrez-le en mode Download et ouvrez l'onglet Heimdall."
                    .to_string(),
            );
        }
        if !fb_ok {
            let detail = ver.text.trim();
            return Err(format!(
                "fastboot n'est pas installé ou ne répond pas sur ce PC.{}",
                if detail.is_empty() {
                    String::new()
                } else {
                    format!(" {detail}")
                }
            ));
        }
        let man = props.first().copied().unwrap_or("");
        let mdl = props.get(1).copied().unwrap_or("");
        let label = format!("{man} {mdl}").trim().to_string();
        return Ok(format!(
            "{} · fastboot est pris en charge",
            if label.is_empty() {
                "Appareil détecté"
            } else {
                label.as_str()
            }
        ));
    }
    if !fb_ok {
        let detail = ver.text.trim();
        return Err(format!(
            "fastboot n'est pas installé ou ne répond pas sur ce PC.{}",
            if detail.is_empty() {
                String::new()
            } else {
                format!(" {detail}")
            }
        ));
    }
    let mut product = fastboot_getvar(serial, "product");
    if product.is_empty() {
        product = fastboot_getvar_all(serial, "product");
    }
    let mut version = fastboot_getvar(serial, "version");
    if version.is_empty() {
        version = fastboot_getvar_all(serial, "version");
    }
    if product.is_empty() && version.is_empty() {
        return Err(
            "Le téléphone est en mode bootloader mais fastboot ne répond pas. Vérifiez le câble USB et les droits USB (udev)."
                .to_string(),
        );
    }
    let detail = match (product.is_empty(), version.is_empty()) {
        (false, false) => format!("produit {product} · fastboot {version}"),
        (false, true) => format!("produit {product}"),
        (true, false) => format!("fastboot {version}"),
        (true, true) => unreachable!(),
    };
    Ok(detail)
}

/// Reads a fastboot variable for a device already in bootloader mode.
pub fn fastboot_getvar(serial: &str, var: &str) -> String {
    let args: Vec<String> = vec![
        "-s".into(),
        serial.into(),
        "getvar".into(),
        var.into(),
    ];
    let out = run_local(&fastboot_bin(), &args, Duration::from_secs(15));
    for line in out.text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix(&format!("{var}:")) {
            let v = rest.trim();
            if !v.is_empty() {
                return v.to_string();
            }
        }
    }
    String::new()
}

fn fastboot_getvar_all(serial: &str, var: &str) -> String {
    let args: Vec<String> = vec![
        "-s".into(),
        serial.into(),
        "getvar".into(),
        "all".into(),
    ];
    let out = run_local(&fastboot_bin(), &args, Duration::from_secs(20));
    for line in out.text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix(&format!("{var}:")) {
            let v = rest.trim();
            if !v.is_empty() {
                return v.to_string();
            }
        }
    }
    String::new()
}

// --------------------------------------------------------------- image boot

#[derive(Debug, Clone, Default)]
pub struct ImageInfo {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub sha256: String,
    pub header_version: u32,
    pub kernel_size: u64,
    pub ramdisk_size: u64,
    pub os_version: String,
    pub os_major: String,
    pub os_patch: String,
    pub cmdline: String,
    pub kind: String,
    pub bootable: bool,
    pub vendor_boot: bool,
    pub error: Option<String>,
}

fn u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let b = buf.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn cstr(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).trim().to_string()
}

fn decode_os_version(v: u32) -> (String, String, String) {
    let a = (v >> 25) & 0x7f;
    let b = (v >> 18) & 0x7f;
    let c = (v >> 11) & 0x7f;
    let year = 2000 + ((v >> 4) & 0x7f);
    let month = v & 0xf;
    let version = format!("{a}.{b}.{c}");
    let major = a.to_string();
    let patch = if (1..=12).contains(&month) && year >= 2000 && year < 2100 {
        format!("{year:04}-{month:02}")
    } else {
        String::new()
    };
    (version, major, patch)
}

fn sha256_file(path: &Path) -> String {
    let out = run_local(
        "sha256sum",
        &[path.to_string_lossy().to_string()],
        Duration::from_secs(120),
    );
    if out.code == 0 && !out.timed_out {
        if let Some(first) = out.text.split_whitespace().next() {
            if first.len() == 64 && first.chars().all(|c| c.is_ascii_hexdigit()) {
                return first.to_lowercase();
            }
        }
    }
    String::new()
}

/// Reads the boot image header and checksum of a local `.img` file.
pub fn analyze_image(path: &Path) -> Result<ImageInfo, String> {
    let meta = std::fs::metadata(path)
        .map_err(|e| format!("Fichier illisible : {e}"))?;
    if !meta.is_file() {
        return Err("Ce n'est pas un fichier.".to_string());
    }
    let mut info = ImageInfo {
        path: path.to_path_buf(),
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        size: meta.len(),
        ..Default::default()
    };
    let mut file = File::open(path).map_err(|e| format!("Ouverture impossible : {e}"))?;
    let mut head = vec![0u8; 4096];
    let n = file.read(&mut head).unwrap_or(0);
    head.truncate(n);
    if n < 64 {
        let msg = "Fichier trop petit pour être une image.".to_string();
        info.error = Some(msg.clone());
        return Err(msg);
    }
    if &head[0..8] == b"ANDROID!" {
        info.kind = "Image boot Android".to_string();
        info.bootable = true;
        let hv = u32_le(&head, 40).unwrap_or(0);
        info.header_version = hv;
        if hv >= 3 {
            info.kernel_size = u32_le(&head, 8).unwrap_or(0) as u64;
            info.ramdisk_size = u32_le(&head, 12).unwrap_or(0) as u64;
            let os = u32_le(&head, 16).unwrap_or(0);
            let (ver, major, patch) = decode_os_version(os);
            info.os_version = ver;
            info.os_major = major;
            info.os_patch = patch;
            info.cmdline = cstr(&head[44..1580]);
        } else {
            info.kernel_size = u32_le(&head, 8).unwrap_or(0) as u64;
            info.ramdisk_size = u32_le(&head, 16).unwrap_or(0) as u64;
            let os = u32_le(&head, 44).unwrap_or(0);
            let (ver, major, patch) = decode_os_version(os);
            info.os_version = ver;
            info.os_major = major;
            info.os_patch = patch;
            let mut cmd = cstr(&head[64..576]);
            if n >= 608 {
                let extra = cstr(&head[608..n.min(608 + 1024)]);
                if !extra.is_empty() {
                    if !cmd.is_empty() {
                        cmd.push(' ');
                    }
                    cmd.push_str(&extra);
                }
            }
            info.cmdline = cmd;
        }
        if info.kernel_size == 0 {
            let msg = "En-tête boot illisible : taille de noyau nulle.".to_string();
            info.error = Some(msg.clone());
            return Err(msg);
        }
    } else if &head[0..8] == b"VNDRBOOT" {
        info.kind = "Image vendor_boot".to_string();
        info.vendor_boot = true;
    } else if head[0..4] == [0x3A, 0xFF, 0x26, 0xED] {
        info.kind = "Image sparse Android".to_string();
    } else if &head[0..4] == b"AVB0" {
        info.kind = "Image vbmeta (AVB)".to_string();
    } else if head.starts_with(b"PK\x03\x04") {
        let msg = "Ce fichier est une archive ZIP, pas une image .img.".to_string();
        info.error = Some(msg.clone());
        return Err(msg);
    } else {
        info.kind = "Image binaire brute".to_string();
    }
    info.sha256 = sha256_file(path);
    Ok(info)
}

// ---------------------------------------------------------------- diagnostic

#[derive(Debug, Clone, Default)]
pub struct FlashDiag {
    pub serial: String,
    pub manufacturer: String,
    pub model: String,
    pub device: String,
    pub release: String,
    pub sdk: String,
    pub security_patch: String,
    pub build_id: String,
    pub slot: String,
    pub ab_update: bool,
    pub cmdline_vb: String,
    pub prop_vb: String,
    pub prop_locked: String,
    pub battery_level: Option<u32>,
    pub battery_charging: bool,
    pub rooted: bool,
    pub magisk_version: String,
    pub partition: String,
    pub partition_size: Option<u64>,
    pub error: Option<String>,
}

impl FlashDiag {
    /// Real bootloader state, read from the kernel command line.
    pub fn bootloader_unlocked(&self) -> bool {
        matches!(self.cmdline_vb.as_str(), "orange" | "yellow")
    }

    pub fn props_spoofed(&self) -> bool {
        !self.cmdline_vb.is_empty()
            && (self.prop_vb != self.cmdline_vb
                || (self.bootloader_unlocked() && self.prop_locked == "1"))
    }

    pub fn patch_month(&self) -> String {
        let p = self.security_patch.trim();
        if p.len() >= 7 {
            p[..7].to_string()
        } else {
            p.to_string()
        }
    }
}

fn diag_script() -> &'static str {
    r#"echo @@PROPS
getprop ro.product.manufacturer
getprop ro.product.model
getprop ro.product.device
getprop ro.build.version.release
getprop ro.build.version.sdk
getprop ro.build.version.security_patch
getprop ro.build.id
getprop ro.build.display.id
getprop ro.boot.slot_suffix
getprop ro.build.ab_update
getprop ro.boot.verifiedbootstate
getprop ro.boot.flash.locked
echo @@CMDLINE
cat /proc/cmdline 2>/dev/null
echo @@BATTERY
dumpsys battery 2>/dev/null
echo @@SU
su -c 'echo ROOT_OK; magisk -v 2>/dev/null; magisk -V 2>/dev/null' 2>/dev/null
echo @@PART
SLOT=$(getprop ro.boot.slot_suffix)
if [ -n "$SLOT" ]; then P="boot$SLOT"; else P="boot"; fi
echo "PART=$P"
su -c "blockdev --getsize64 /dev/block/by-name/$P" 2>/dev/null
echo @@END
"#
}

/// Reads the device state needed to prepare a flash (read-only, via adb).
pub fn load_diag(serial: &str) -> FlashDiag {
    let mut diag = FlashDiag {
        serial: serial.to_string(),
        ..Default::default()
    };
    let out = adb::shell(serial, diag_script(), Duration::from_secs(35));
    if !out.ok() && !out.text.contains("@@PROPS") {
        let msg = out.text.trim();
        diag.error = Some(if msg.is_empty() {
            "Impossible de lire l'état du téléphone.".to_string()
        } else {
            msg.lines().next().unwrap_or(msg).to_string()
        });
        return diag;
    }
    let mut sections: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut current: Option<&str> = None;
    for line in out.text.lines() {
        if let Some(name) = line.strip_prefix("@@") {
            let name = name.trim();
            sections.entry(name).or_default();
            current = Some(name);
            continue;
        }
        if let Some(c) = current {
            sections.entry(c).or_default().push(line);
        }
    }
    let sec = |name: &str| -> Vec<&str> { sections.get(name).cloned().unwrap_or_default() };

    let props = sec("PROPS");
    let get = |i: usize| -> String {
        props
            .get(i)
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    diag.manufacturer = get(0);
    diag.model = get(1);
    diag.device = get(2);
    diag.release = get(3);
    diag.sdk = get(4);
    diag.security_patch = get(5);
    diag.build_id = get(7);
    if diag.build_id.is_empty() {
        diag.build_id = get(6);
    }
    diag.slot = get(8).trim_start_matches('_').to_string();
    diag.ab_update = get(9) == "true";
    diag.prop_vb = get(10);
    diag.prop_locked = get(11);

    if diag.slot.len() > 1 {
        diag.slot = diag.slot.chars().next().unwrap_or_default().to_string();
    }

    let cmdline = sec("CMDLINE").join(" ");
    for tok in cmdline.split_whitespace() {
        if let Some(v) = tok.strip_prefix("androidboot.verifiedbootstate=") {
            diag.cmdline_vb = v.trim().to_string();
        }
    }

    for line in sec("BATTERY") {
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim();
            let v = v.trim();
            match k {
                "level" => diag.battery_level = v.parse().ok(),
                "status" => diag.battery_charging = matches!(v, "2" | "5"),
                "USB powered" | "AC powered" | "Wireless powered" | "Dock powered" => {
                    if v == "true" {
                        diag.battery_charging = true;
                    }
                }
                _ => {}
            }
        }
    }

    let su: Vec<&str> = sec("SU").iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    if let Some(first) = su.first() {
        if *first == "ROOT_OK" {
            diag.rooted = true;
            let ver = su.get(1).map(|s| s.split(':').next().unwrap_or(s)).unwrap_or("");
            let code = su.get(2).copied().unwrap_or("");
            diag.magisk_version = match (ver.is_empty(), code.is_empty()) {
                (false, false) => format!("{ver} ({code})"),
                (false, true) => ver.to_string(),
                (true, false) => code.to_string(),
                _ => String::new(),
            };
        }
    }

    for line in sec("PART") {
        let l = line.trim();
        if let Some(p) = l.strip_prefix("PART=") {
            diag.partition = p.trim().to_string();
        } else if let Ok(n) = l.parse::<u64>() {
            diag.partition_size = Some(n);
        }
    }
    if diag.partition.is_empty() {
        diag.partition = partition_name(&diag.slot);
    }
    diag
}

// ------------------------------------------------------------------ sauvegarde

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as i64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn timestamp_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

pub fn backup_dir() -> PathBuf {
    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/"));
    home.join("MultiTool").join("backups")
}

/// Backup path for an exact partition name (for example `boot_a` or `vendor_a`).
pub fn default_backup_path(serial: &str, partition: &str) -> PathBuf {
    let safe_serial: String = serial
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let safe_serial = if safe_serial.is_empty() {
        "appareil".to_string()
    } else {
        safe_serial
    };
    let safe_part: String = partition
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    let safe_part = if safe_part.is_empty() {
        PARTITION_BASE.to_string()
    } else {
        safe_part
    };
    backup_dir().join(format!(
        "{safe_part}_{safe_serial}_{}.img",
        timestamp_utc()
    ))
}

fn backup_partition(
    serial: &str,
    partition: &str,
    dest: &Path,
    timeout: Duration,
) -> Result<u64, String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Impossible de créer le dossier de sauvegarde : {e}"))?;
    }
    let cmd = format!("su -c 'dd if=/dev/block/by-name/{partition} bs=1M 2>/dev/null'");
    let mut child = Command::new(adb::adb_bin())
        .args(["-s", serial, "exec-out", &cmd])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Impossible de lancer adb : {e}"))?;
    let mut stdout = child.stdout.take().expect("stdout pipe");
    let dest_owned = dest.to_path_buf();
    let writer = std::thread::spawn(move || -> Result<u64, String> {
        let mut file = File::create(&dest_owned)
            .map_err(|e| format!("Impossible de créer « {} » : {e}", dest_owned.display()))?;
        let mut buf = [0u8; 1 << 20];
        let mut total = 0u64;
        loop {
            match stdout.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    file.write_all(&buf[..n])
                        .map_err(|e| format!("Écriture impossible : {e}"))?;
                    total += n as u64;
                }
                Err(e) => return Err(format!("Lecture impossible : {e}")),
            }
        }
        let _ = file.flush();
        Ok(total)
    });
    let start = Instant::now();
    let mut timed_out = false;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    timed_out = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(_) => break,
        }
    }
    let res = writer.join().unwrap_or_else(|_| Err("Thread de copie interrompu.".to_string()));
    match res {
        Ok(n) if !timed_out && n > 0 => Ok(n),
        Ok(_) => {
            let _ = std::fs::remove_file(dest);
            Err(if timed_out {
                "Délai dépassé pendant la lecture de la partition.".to_string()
            } else {
                "La lecture de la partition est vide (root refusé ou partition introuvable).".to_string()
            })
        }
        Err(e) => {
            let _ = std::fs::remove_file(dest);
            Err(e)
        }
    }
}

// -------------------------------------------------------------------- flashage

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    Running,
    Ok,
    Failed,
    Skipped,
}

#[derive(Debug, Clone)]
pub enum FlashEvent {
    Step {
        index: usize,
        state: StepState,
        detail: String,
    },
    Log(String),
    Done {
        ok: bool,
        message: String,
    },
}

#[derive(Debug, Clone)]
pub struct FlashRequest {
    pub mode: FlashMode,
    pub backend: FlashBackend,
    pub serial: String,
    pub slot: String,
    pub partition: String,
    pub partition_size: Option<u64>,
    pub image: PathBuf,
    pub image_name: String,
    pub do_backup: bool,
    pub backup_path: PathBuf,
    pub heimdall_pit: Option<PathBuf>,
    pub heimdall_no_reboot: bool,
    pub heimdall_resume: bool,
    pub heimdall_skip_size_check: bool,
    pub heimdall_tflash: bool,
    pub heimdall_repartition: bool,
}

fn emit_step(emit: &mut dyn FnMut(FlashEvent), index: usize, state: StepState, detail: impl Into<String>) {
    emit(FlashEvent::Step {
        index,
        state,
        detail: detail.into(),
    });
}

fn emit_log(emit: &mut dyn FnMut(FlashEvent), text: &str) {
    for line in text.lines() {
        let line = line.trim_end();
        if !line.is_empty() {
            emit(FlashEvent::Log(line.to_string()));
        }
    }
}

fn emit_done(emit: &mut dyn FnMut(FlashEvent), ok: bool, message: impl Into<String>) {
    emit(FlashEvent::Done {
        ok,
        message: message.into(),
    });
}

fn fmt_bytes(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.2} Go", n as f64 / 1e9)
    } else {
        format!("{:.1} Mo", n as f64 / 1e6)
    }
}

/// Runs the full flash sequence. Never returns early without emitting `Done`.
pub fn run_flash(req: &FlashRequest, emit: &mut dyn FnMut(FlashEvent)) {
    if req.backend == FlashBackend::Heimdall {
        run_flash_heimdall(req, emit);
    } else {
        run_flash_fastboot(req, emit);
    }
}

fn run_flash_fastboot(req: &FlashRequest, emit: &mut dyn FnMut(FlashEvent)) {
    let fb = fastboot_bin();
    let is_boot = req.mode == FlashMode::Boot;
    let mut partition = req.partition.clone();
    let serial = req.serial.clone();

    // 0. Backup -------------------------------------------------------------
    if is_boot {
        emit_step(
            emit,
            0,
            StepState::Skipped,
            "Non nécessaire : le boot temporaire n'écrit rien",
        );
    } else if req.do_backup {
        if partition.is_empty() {
            partition = partition_name(&req.slot);
        }
        emit_step(emit, 0, StepState::Running, format!("Lecture de {partition}…"));
        match backup_partition(&serial, &partition, &req.backup_path, Duration::from_secs(300)) {
            Ok(n) => {
                if let Some(expected) = req.partition_size {
                    if expected > 0 && n != expected {
                        let _ = std::fs::remove_file(&req.backup_path);
                        emit_step(
                            emit,
                            0,
                            StepState::Failed,
                            format!("Sauvegarde incomplète ({n} octets au lieu de {expected})"),
                        );
                        emit_done(
                            emit,
                            false,
                            "Sauvegarde incomplète : le flashage est annulé et rien n'a été modifié. Vérifiez l'autorisation root (Magisk) puis réessayez.",
                        );
                        return;
                    }
                }
                emit_step(
                    emit,
                    0,
                    StepState::Ok,
                    format!(
                        "{} · {} · {}",
                        req.backup_path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default(),
                        fmt_bytes(n),
                        req.backup_path.display()
                    ),
                );
                emit_log(emit, &format!("Sauvegarde créée : {}", req.backup_path.display()));
            }
            Err(e) => {
                emit_step(emit, 0, StepState::Failed, e.clone());
                emit_done(
                    emit,
                    false,
                    format!("Sauvegarde impossible : {e}. Le flashage est annulé et rien n'a été modifié."),
                );
                return;
            }
        }
    } else {
        emit_step(emit, 0, StepState::Skipped, "Sauvegarde désactivée");
    }

    // 1. Bootloader ---------------------------------------------------------
    let already = fastboot_devices().iter().any(|s| s == &serial);
    if already {
        emit_step(emit, 1, StepState::Skipped, "Téléphone déjà en mode bootloader");
    } else {
        if let Err(e) = fastboot_support(&serial, "recovery") {
            emit_step(emit, 1, StepState::Failed, "Fastboot non supporté par cet appareil");
            emit_done(emit, false, format!("{e} Aucun flash n'a été effectué."));
            return;
        }
        emit_step(emit, 1, StepState::Running, "Redémarrage dans le bootloader…");
        let out = run_local(
            &adb::adb_bin(),
            &[
                "-s".to_string(),
                serial.clone(),
                "reboot".to_string(),
                "bootloader".to_string(),
            ],
            Duration::from_secs(20),
        );
        emit_log(emit, &out.text);
        let start = Instant::now();
        let mut found = false;
        while start.elapsed() < Duration::from_secs(90) {
            if fastboot_devices().iter().any(|s| s == &serial) {
                found = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(700));
        }
        if !found {
            emit_step(
                emit,
                1,
                StepState::Failed,
                "Téléphone non détecté par fastboot après 90 s",
            );
            emit_done(
                emit,
                false,
                "Le téléphone n'est pas apparu en mode bootloader. Vérifiez le câble USB et les droits USB (udev) pour fastboot. Aucun flash n'a été effectué.",
            );
            return;
        }
        emit_step(emit, 1, StepState::Ok, "Téléphone détecté en mode bootloader (fastboot)");
    }

    // 2. Fastboot checks ----------------------------------------------------
    emit_step(emit, 2, StepState::Running, "Lecture de l'état du bootloader…");
    let mut unlocked = fastboot_getvar(&serial, "unlocked");
    if unlocked.is_empty() {
        unlocked = fastboot_getvar_all(&serial, "unlocked");
    }
    let mut slot = fastboot_getvar(&serial, "current-slot");
    if slot.is_empty() {
        slot = fastboot_getvar_all(&serial, "current-slot");
    }
    emit_log(
        emit,
        &format!("fastboot getvar : unlocked={unlocked:?} current-slot={slot:?}"),
    );
    let ul = unlocked.to_lowercase();
    if !matches!(ul.as_str(), "yes" | "true" | "1") {
        emit_step(
            emit,
            2,
            StepState::Failed,
            if unlocked.is_empty() {
                "Bootloader verrouillé ou état illisible".to_string()
            } else {
                format!("Bootloader verrouillé (unlocked: {unlocked})")
            },
        );
        let _ = run_local(
            &fb,
            &["-s".to_string(), serial.clone(), "reboot".to_string()],
            Duration::from_secs(15),
        );
        emit_done(
            emit,
            false,
            "Bootloader verrouillé ou état non confirmé : le flashage est annulé. Le téléphone redémarre normalement.",
        );
        return;
    }
    let slot_now = slot.trim().trim_start_matches('_').to_string();
    let slot_now = if slot_now.len() > 1 {
        slot_now.chars().next().unwrap_or_default().to_string()
    } else {
        slot_now
    };
    if !req.slot.is_empty() && !slot_now.is_empty() && slot_now != req.slot {
        emit_step(
            emit,
            2,
            StepState::Failed,
            format!("Slot actif inattendu : {slot_now} (attendu : {})", req.slot),
        );
        let _ = run_local(
            &fb,
            &["-s".to_string(), serial.clone(), "reboot".to_string()],
            Duration::from_secs(15),
        );
        emit_done(
            emit,
            false,
            format!(
                "Le slot actif a changé ({slot_now} au lieu de {}). Flashage annulé par sécurité ; actualisez le diagnostic et réessayez.",
                req.slot
            ),
        );
        return;
    }
    if partition.is_empty() {
        partition = partition_name(if slot_now.is_empty() {
            &req.slot
        } else {
            &slot_now
        });
    } else if !is_boot {
        partition = effective_partition(&partition, &slot_now);
    }
    let slot_detail = if slot_now.is_empty() {
        if req.slot.is_empty() {
            "partition unique".to_string()
        } else {
            format!("slot actif {}", req.slot)
        }
    } else {
        format!("slot actif {slot_now}")
    };
    emit_step(
        emit,
        2,
        StepState::Ok,
        if is_boot {
            format!("Bootloader déverrouillé · {slot_detail}")
        } else {
            format!("Bootloader déverrouillé · {slot_detail} · cible {partition}")
        },
    );

    let img_arg = req.image.to_string_lossy().to_string();

    // 3. Boot temporary image ------------------------------------------------
    if is_boot {
        emit_step(
            emit,
            3,
            StepState::Running,
            "Envoi de l'image pour un boot temporaire…",
        );
        let out = run_local(
            &fb,
            &[
                "-s".to_string(),
                serial.clone(),
                "boot".to_string(),
                img_arg,
            ],
            Duration::from_secs(240),
        );
        emit_log(emit, &out.text);
        let low = out.text.to_lowercase();
        let success = out.code == 0
            && !out.timed_out
            && !low.contains("failed")
            && !low.contains("error")
            && (low.contains("finished") || low.contains("okay"));
        if !success {
            let reason = out
                .text
                .lines()
                .map(|l| l.trim())
                .find(|l| !l.is_empty())
                .unwrap_or("réponse inconnue de fastboot");
            emit_step(
                emit,
                3,
                StepState::Failed,
                format!("Échec du boot temporaire : {reason}"),
            );
            emit_done(
                emit,
                false,
                format!(
                    "Échec du boot temporaire de « {} ». Aucune partition n'a été modifiée. Le téléphone reste en mode bootloader. Vérifiez que l'image est une image boot compatible (boot.img ou recovery.img).",
                    req.image_name
                ),
            );
            return;
        }
        emit_step(
            emit,
            3,
            StepState::Ok,
            "Image envoyée : le téléphone démarre dessus temporairement",
        );
        emit_step(
            emit,
            4,
            StepState::Skipped,
            "Non nécessaire : le boot temporaire démarre directement",
        );
        emit_step(emit, 5, StepState::Skipped, "Aucune partition modifiée");
        emit_done(
            emit,
            true,
            format!(
                "Boot temporaire terminé : le téléphone démarre sur « {} » sans modifier la mémoire. Un redémarrage normal restaure le système installé.",
                req.image_name
            ),
        );
        return;
    }

    // 3. Write the image ----------------------------------------------------
    emit_step(emit, 3, StepState::Running, format!("Écriture de {partition}…"));
    let out = run_local(
        &fb,
        &[
            "-s".to_string(),
            serial.clone(),
            "flash".to_string(),
            partition.clone(),
            img_arg,
        ],
        Duration::from_secs(240),
    );
    emit_log(emit, &out.text);
    let low = out.text.to_lowercase();
    let success = out.code == 0
        && !out.timed_out
        && !low.contains("failed")
        && !low.contains("error")
        && (low.contains("finished") || low.contains("okay"));
    if !success {
        let reason = out
            .text
            .lines()
            .map(|l| l.trim())
            .find(|l| !l.is_empty())
            .unwrap_or("réponse inconnue de fastboot");
        emit_step(emit, 3, StepState::Failed, format!("Échec de l'écriture : {reason}"));
        emit_done(
            emit,
            false,
            format!(
                "Échec du flashage de {partition} (image « {} »). Le téléphone reste en mode bootloader. Ne débranchez pas le câble. Pour restaurer : fastboot flash {partition} {}",
                req.image_name,
                if req.do_backup {
                    format!("« {} »", req.backup_path.display())
                } else {
                    "« votre_sauvegarde.img »".to_string()
                }
            ),
        );
        return;
    }
    emit_step(emit, 3, StepState::Ok, format!("{partition} écrite dans la mémoire"));

    // 4. Reboot -------------------------------------------------------------
    emit_step(emit, 4, StepState::Running, "Envoi de la commande de redémarrage…");
    let out = run_local(
        &fb,
        &["-s".to_string(), serial.clone(), "reboot".to_string()],
        Duration::from_secs(20),
    );
    emit_log(emit, &out.text);
    let low = out.text.to_lowercase();
    if out.code != 0 || out.timed_out || low.contains("failed") || low.contains("error") {
        emit_step(emit, 4, StepState::Failed, "La commande de redémarrage a échoué");
        emit_done(
            emit,
            false,
            format!(
                "L'image est écrite mais le téléphone n'a pas redémarré. Maintenez Marche/Arrêt pour l'éteindre puis rallumez-le. En cas de problème, flashez la sauvegarde : fastboot flash {partition} « {} »",
                req.backup_path.display()
            ),
        );
        return;
    }
    emit_step(emit, 4, StepState::Ok, "Le téléphone redémarre");

    // 5. Wait for Android ---------------------------------------------------
    emit_step(emit, 5, StepState::Running, "Attente du téléphone (jusqu'à 3 min)…");
    let start = Instant::now();
    let mut back = false;
    while start.elapsed() < Duration::from_secs(180) {
        if let Ok(devs) = adb::list_devices() {
            if devs.iter().any(|d| d.serial == serial && d.online()) {
                back = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(1500));
    }
    if !back {
        emit_step(
            emit,
            5,
            StepState::Failed,
            "Le téléphone n'a pas répondu en 3 min",
        );
        emit_done(
            emit,
            false,
            format!(
                "L'image est écrite mais le téléphone n'a pas répondu dans les 3 minutes. Attendez encore un peu. S'il ne démarre pas, maintenez Volume bas + Marche/Arrêt pour entrer dans le bootloader, puis restaurez : fastboot flash {partition} « {} »",
                req.backup_path.display()
            ),
        );
        return;
    }
    let mut booted = false;
    let start2 = Instant::now();
    while start2.elapsed() < Duration::from_secs(120) {
        let out = adb::shell(&serial, "getprop sys.boot_completed", Duration::from_secs(8));
        if out.ok() && out.text.trim() == "1" {
            booted = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(1500));
    }
    if booted {
        emit_step(emit, 5, StepState::Ok, "Téléphone démarré dans Android");
        emit_done(
            emit,
            true,
            "Flashage terminé : le téléphone a redémarré dans Android.",
        );
    } else {
        emit_step(emit, 5, StepState::Ok, "Téléphone détecté en ADB");
        emit_done(
            emit,
            true,
            "Flashage terminé. Le téléphone répond en ADB mais Android n'a pas encore fini de démarrer.",
        );
    }
}

/// Flashes one partition of a Samsung phone in Download mode through Heimdall.
fn run_flash_heimdall(req: &FlashRequest, emit: &mut dyn FnMut(FlashEvent)) {
    // 0. Backup -------------------------------------------------------------
    if req.do_backup {
        emit_step(
            emit,
            0,
            StepState::Failed,
            "Sauvegarde impossible en mode Download (Heimdall)",
        );
        emit_done(
            emit,
            false,
            "La sauvegarde de partition n'est pas disponible avec Heimdall. Désactivez la sauvegarde automatique puis réessayez. Rien n'a été modifié.",
        );
        return;
    }
    emit_step(emit, 0, StepState::Skipped, "Sauvegarde désactivée");

    // 1. Detect -------------------------------------------------------------
    emit_step(emit, 1, StepState::Running, "Détection du téléphone avec Heimdall…");
    if !heimdall_detect() {
        emit_step(
            emit,
            1,
            StepState::Failed,
            "Téléphone non détecté par Heimdall",
        );
        emit_done(
            emit,
            false,
            "Le téléphone n'est pas détecté en mode Download par Heimdall. Vérifiez le câble USB, le mode Download et les droits USB (udev) pour Samsung. Aucune écriture n'a été effectuée.",
        );
        return;
    }
    emit_step(
        emit,
        1,
        StepState::Ok,
        "Téléphone détecté en mode Download",
    );

    // 2. Checks -------------------------------------------------------------
    emit_step(emit, 2, StepState::Running, "Vérification de la partition…");
    if req.mode == FlashMode::Boot {
        emit_step(
            emit,
            2,
            StepState::Failed,
            "Boot temporaire indisponible avec Heimdall",
        );
        emit_done(
            emit,
            false,
            "Heimdall ne permet pas de démarrer une image temporairement. Choisissez l'action Flasher. Aucune écriture n'a été effectuée.",
        );
        return;
    }
    let partition = effective_heimdall_partition(&req.partition);
    let valid = !partition.is_empty()
        && partition
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !valid || partition_blocked(&partition) {
        emit_step(
            emit,
            2,
            StepState::Failed,
            format!("Partition refusée : {partition}"),
        );
        emit_done(
            emit,
            false,
            format!("La partition « {partition} » est invalide ou bloquée par sécurité. Aucune écriture n'a été effectuée."),
        );
        return;
    }
    emit_step(
        emit,
        2,
        StepState::Ok,
        format!("Mode Download vérifié · cible {partition}"),
    );

    // 3. Write with Heimdall ------------------------------------------------
    emit_step(
        emit,
        3,
        StepState::Running,
        format!("Écriture de {partition} avec Heimdall…"),
    );
    let img_arg = req.image.to_string_lossy().to_string();
    let mut args = vec!["flash".to_string()];
    if req.heimdall_repartition {
        args.push("--repartition".to_string());
    }
    if let Some(pit) = &req.heimdall_pit {
        args.push("--pit".to_string());
        args.push(pit.to_string_lossy().to_string());
    }
    args.push(format!("--{partition}"));
    args.push(img_arg);
    if req.heimdall_no_reboot {
        args.push("--no-reboot".to_string());
    }
    if req.heimdall_resume {
        args.push("--resume".to_string());
    }
    if req.heimdall_skip_size_check {
        args.push("--skip-size-check".to_string());
    }
    if req.heimdall_tflash {
        args.push("--tflash".to_string());
    }
    emit_log(emit, &format!("heimdall {}", args.join(" ")));
    let out = run_local(&heimdall_bin(), &args, Duration::from_secs(900));
    emit_log(emit, &out.text);
    let success = heimdall_success(&out);
    if !success {
        let reason = out
            .text
            .lines()
            .map(|l| l.trim())
            .find(|l| !l.is_empty())
            .unwrap_or("réponse inconnue de Heimdall");
        emit_step(
            emit,
            3,
            StepState::Failed,
            format!("Échec de l'écriture Heimdall : {reason}"),
        );
        emit_done(
            emit,
            false,
            format!(
                "Échec du flashage de {partition} avec Heimdall (image « {} »). Le téléphone reste en mode Download. Ne débranchez pas le câble. Vérifiez que « {partition} » est un nom de partition PIT valide et que l'image correspond.",
                req.image_name
            ),
        );
        return;
    }
    emit_step(
        emit,
        3,
        StepState::Ok,
        format!("{partition} écrite dans la mémoire (Heimdall)"),
    );

    // 4. Reboot -------------------------------------------------------------
    if req.heimdall_no_reboot {
        emit_step(
            emit,
            4,
            StepState::Ok,
            "Le téléphone reste en mode Download (--no-reboot)",
        );
        emit_step(
            emit,
            5,
            StepState::Skipped,
            "Aucun redémarrage demandé",
        );
        emit_done(
            emit,
            true,
            "Flashage Heimdall terminé. Le téléphone reste en mode Download.",
        );
        return;
    }
    emit_step(
        emit,
        4,
        StepState::Ok,
        "Le téléphone redémarre automatiquement (Heimdall)",
    );

    // 5. Wait for Android ---------------------------------------------------
    emit_step(emit, 5, StepState::Running, "Attente du téléphone (jusqu'à 3 min)…");
    let start = Instant::now();
    let mut adb_serial: Option<String> = None;
    while start.elapsed() < Duration::from_secs(180) {
        if let Ok(devs) = adb::list_devices() {
            if let Some(d) = devs.iter().find(|d| d.online()) {
                adb_serial = Some(d.serial.clone());
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(1500));
    }
    let Some(adb_serial) = adb_serial else {
        emit_step(
            emit,
            5,
            StepState::Failed,
            "Le téléphone n'a pas répondu en 3 min",
        );
        emit_done(
            emit,
            false,
            format!(
                "L'image a été écrite avec Heimdall mais le téléphone n'a pas répondu dans les 3 minutes. Attendez encore un peu ou redémarrez-le manuellement. Si besoin, reflashez {partition} avec Heimdall."
            ),
        );
        return;
    };
    let mut booted = false;
    let start2 = Instant::now();
    while start2.elapsed() < Duration::from_secs(120) {
        let out = adb::shell(&adb_serial, "getprop sys.boot_completed", Duration::from_secs(8));
        if out.ok() && out.text.trim() == "1" {
            booted = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(1500));
    }
    if booted {
        emit_step(emit, 5, StepState::Ok, "Téléphone démarré dans Android");
        emit_done(
            emit,
            true,
            "Flashage Heimdall terminé : le téléphone a redémarré dans Android.",
        );
    } else {
        emit_step(emit, 5, StepState::Ok, "Téléphone détecté en ADB");
        emit_done(
            emit,
            true,
            "Flashage Heimdall terminé. Le téléphone répond en ADB mais Android n'a pas encore fini de démarrer.",
        );
    }
}
