//! Multi Tool - Material 3 Expressive desktop UI (egui/eframe).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, Layout, Margin, ScrollArea, Sense, Ui, Vec2,
};

use crate::adb::{self, AppInfo, CmdOutput, Device, DeviceInfo, RebootMode};
use crate::flash::{
    self, FlashBackend, FlashDiag, FlashEvent, FlashMode, FlashRequest, ImageInfo, StepState,
};
use crate::odin::{self, OdinDevice, OdinEvent, OdinJob, PitPartition};
use crate::i18n::{self, tr, tr_egui_label, tr_label, tr_rich};
use crate::phoneinfo::{self, PhoneInfo};
use crate::theme::{self, ic, mono, Palette};
use crate::widgets;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Home,
    Apps,
    Mirror,
    Specs,
    Flash,
    Heimdall,
    Odin,
    Sideload,
    Console,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OdinSlotState {
    label: &'static str,
    enabled: bool,
    path: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OdinBrowseTarget {
    Slot(usize),
    Pit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OdinConfirm {
    Flash,
    FlashPit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HeimdallAction {
    Flash,
    PrintPit,
    DownloadPit,
    Detect,
    CloseScreen,
    Info,
}

impl HeimdallAction {
    const ALL: [HeimdallAction; 6] = [
        HeimdallAction::Flash,
        HeimdallAction::PrintPit,
        HeimdallAction::DownloadPit,
        HeimdallAction::Detect,
        HeimdallAction::CloseScreen,
        HeimdallAction::Info,
    ];

    fn label(self) -> &'static str {
        match self {
            HeimdallAction::Flash => "Flasher",
            HeimdallAction::PrintPit => "Imprimer PIT",
            HeimdallAction::DownloadPit => "Télécharger PIT",
            HeimdallAction::Detect => "Détecter",
            HeimdallAction::CloseScreen => "Fermer écran PC",
            HeimdallAction::Info => "Infos",
        }
    }

    fn description(self) -> &'static str {
        match self {
            HeimdallAction::Flash => "Écrire une partition PIT (et plus) avec Heimdall.",
            HeimdallAction::PrintPit => "Afficher les partitions du téléphone ou d'un fichier PIT.",
            HeimdallAction::DownloadPit => "Enregistrer le fichier PIT du téléphone sur le PC.",
            HeimdallAction::Detect => "Vérifier si Heimdall détecte le téléphone en mode Download.",
            HeimdallAction::CloseScreen => "Retirer l'écran « Connect phone to PC » du téléphone.",
            HeimdallAction::Info => "Afficher la version et les informations de Heimdall.",
        }
    }

    fn button_label(self) -> &'static str {
        match self {
            HeimdallAction::Flash => "Flasher",
            HeimdallAction::PrintPit => "Imprimer le PIT",
            HeimdallAction::DownloadPit => "Télécharger le PIT",
            HeimdallAction::Detect => "Lancer la détection",
            HeimdallAction::CloseScreen => "Fermer l'écran PC",
            HeimdallAction::Info => "Afficher les informations",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AppFilter {
    User,
    System,
    All,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AppAction {
    ClearCache,
    ClearData,
    ForceStop,
    Uninstall,
}

impl AppAction {
    fn label(self) -> &'static str {
        match self {
            AppAction::ClearCache => "Vider le cache",
            AppAction::ClearData => "Vider le stockage",
            AppAction::ForceStop => "Forcer l'arrêt",
            AppAction::Uninstall => "Désinstaller",
        }
    }

    fn done_label(self) -> &'static str {
        match self {
            AppAction::ClearCache => "cache vidé",
            AppAction::ClearData => "stockage vidé",
            AppAction::ForceStop => "application arrêtée",
            AppAction::Uninstall => "application désinstallée",
        }
    }
}

struct FileItem {
    path: PathBuf,
    name: String,
    is_dir: bool,
    size: u64,
}

struct InstallResultItem {
    name: String,
    success: bool,
    message: String,
}

struct ConsoleEntry {
    cmd: String,
    output: String,
    running: bool,
    error: bool,
}

struct Snack {
    text: String,
    error: bool,
    at: Instant,
}

struct AppMeta {
    label: String,
    icon: Option<egui::TextureHandle>,
}

struct MetaRequest {
    serial: String,
    package: String,
    apk_path: String,
}

#[derive(Clone)]
struct FlashStepItem {
    state: Option<StepState>,
    detail: String,
}

enum Msg {
    Devices(Result<Vec<Device>, String>),
    Info(DeviceInfo),
    RebootDone {
        mode: RebootMode,
        output: CmdOutput,
    },
    InstallDone {
        index: usize,
        total: usize,
        name: String,
        success: bool,
        message: String,
    },
    CmdDone {
        cmd: String,
        output: CmdOutput,
    },
    AppsLoaded {
        serial: String,
        result: Result<Vec<AppInfo>, String>,
    },
    AppActionDone {
        action: AppAction,
        package: String,
        output: CmdOutput,
    },
    AppMeta {
        serial: String,
        package: String,
        label: String,
        icon: Option<(u32, u32, Vec<u8>)>,
        ok: bool,
    },
    ScrcpyLog(String),
    Spec {
        serial: String,
        result: Result<PhoneInfo, String>,
    },
    FlashDiag {
        serial: String,
        diag: FlashDiag,
    },
    FlashImage {
        gen: u32,
        result: Result<ImageInfo, String>,
    },
    FlashEvent(FlashEvent),
    HeimdallDone {
        title: String,
        ok: bool,
        output: String,
    },
    FastbootSupport {
        key: String,
        result: Result<String, String>,
    },
    Fastboot(Vec<String>),
    OdinDevices(Vec<OdinDevice>),
    OdinEvent(OdinEvent),
}

const QUICK_COMMANDS: [(&str, &str); 8] = [
    ("uname -a", "uname -a"),
    ("Modèle", "getprop ro.product.model"),
    ("Android", "getprop ro.build.version.release"),
    ("Paquets tiers", "pm list packages -3"),
    ("Stockage", "df -h /data"),
    ("Batterie", "dumpsys battery | grep -E 'level|status'"),
    ("Réseau", "ip -4 addr show wlan0"),
    ("Écran", "wm size"),
];

pub struct MultiToolApp {
    dark: bool,
    pal: Palette,
    screen: Screen,

    devices: Vec<Device>,
    selected: Option<String>,
    adb_error: Option<String>,
    info: Option<DeviceInfo>,
    info_for: Option<String>,
    info_loading: bool,

    snack: Option<Snack>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,

    confirm_reboot: Option<RebootMode>,
    reboot_pending: bool,

    browse_dir: PathBuf,
    entries: Vec<FileItem>,
    browse_error: Option<String>,
    selected_apks: Vec<PathBuf>,
    replace: bool,
    downgrade: bool,
    install_running: bool,
    install_results: Vec<InstallResultItem>,

    cmd_input: String,
    history: Vec<ConsoleEntry>,
    cmd_history: Vec<String>,
    history_cursor: Option<usize>,
    cmd_running: bool,
    focus_input: bool,
    cmd_cancel: Option<Arc<AtomicBool>>,

    apps: Vec<AppInfo>,
    apps_for: Option<String>,
    apps_loading: bool,
    apps_error: Option<String>,
    app_query: String,
    app_filter: AppFilter,
    selected_app: Option<String>,
    app_action_running: bool,
    confirm_app: Option<(AppAction, String)>,
    app_meta: HashMap<String, AppMeta>,
    app_meta_requested: HashSet<String>,
    app_meta_pending: usize,
    meta_tx: Sender<MetaRequest>,

    scrcpy_version: Option<String>,
    scrcpy_child: Option<std::process::Child>,
    scrcpy_log: Vec<String>,
    scrcpy_max_size: u32,
    scrcpy_turn_off: bool,
    scrcpy_on_top: bool,
    scrcpy_no_audio: bool,

    spec: Option<PhoneInfo>,
    spec_for: Option<String>,
    spec_loading: bool,
    spec_error: Option<String>,
    spec_props_open: bool,
    spec_prop_query: String,

    flash_img_dir: PathBuf,
    flash_img_entries: Vec<FileItem>,
    flash_img_error: Option<String>,
    flash_img: Option<ImageInfo>,
    flash_img_pending: Option<PathBuf>,
    flash_img_loading: bool,
    flash_seq: u32,
    flash_diag: Option<FlashDiag>,
    flash_diag_for: Option<String>,
    flash_diag_loading: bool,
    flash_fastboot: Vec<String>,
    flash_mode: FlashMode,
    flash_run_mode: FlashMode,
    flash_run_backend: FlashBackend,
    flash_partition: String,
    flash_backup: bool,
    flash_confirm: bool,
    flash_agree: bool,
    flash_running: bool,
    flash_slot: String,
    flash_steps: Vec<FlashStepItem>,
    flash_log: Vec<String>,
    flash_done: Option<(bool, String)>,
    flash_fb_support: Option<Result<String, String>>,
    flash_fb_support_for: Option<String>,
    flash_fb_support_loading: bool,
    heimdall_action: HeimdallAction,
    heimdall_pit_path: String,
    heimdall_no_reboot: bool,
    heimdall_resume: bool,
    heimdall_skip_size_check: bool,
    heimdall_tflash: bool,
    heimdall_repartition: bool,
    heimdall_running: bool,
    heimdall_output_title: String,
    heimdall_output: String,
    heimdall_output_ok: Option<bool>,
    lang_open: bool,
    odin_ports: Vec<OdinDevice>,
    odin_port: Option<String>,
    odin_slots: Vec<OdinSlotState>,
    odin_pit_enabled: bool,
    odin_pit_path: String,
    odin_reboot: bool,
    odin_recovery: bool,
    odin_efs_clear: bool,
    odin_busy: bool,
    odin_cancel: Option<Arc<AtomicBool>>,
    odin_log: Vec<String>,
    odin_parts: Vec<PitPartition>,
    odin_tar_members: Vec<(String, String, String, u64)>,
    odin_tar_sig: String,
    odin_tar_unchecked: HashSet<String>,
    odin_browse_target: OdinBrowseTarget,
    odin_pit_dump_path: String,
    odin_progress_part: String,
    odin_progress_done: u64,
    odin_progress_total: u64,
    odin_last_ok: Option<bool>,
    odin_stopped: bool,
    odin_result_text: String,
    odin_confirm: Option<OdinConfirm>,
}

impl MultiToolApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        theme::install_fonts(ctx);
        let dark = ctx.theme() == egui::Theme::Dark;
        let pal = Palette::for_mode(dark);
        theme::apply_style(ctx, &pal, dark);

        let (tx, rx) = channel();
        spawn_poller(tx.clone(), ctx.clone());
        let (meta_tx, meta_rx) = channel::<MetaRequest>();
        spawn_meta_worker(meta_rx, tx.clone(), ctx.clone());

        let home = std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/"));
        let downloads = home.join("Downloads");
        let flash_img_dir = home.clone();
        let browse_dir = if downloads.is_dir() { downloads } else { home };

        let mut app = Self {
            dark,
            pal,
            screen: Screen::Home,
            devices: Vec::new(),
            selected: None,
            adb_error: None,
            info: None,
            info_for: None,
            info_loading: false,
            snack: None,
            tx,
            rx,
            confirm_reboot: None,
            reboot_pending: false,
            browse_dir,
            entries: Vec::new(),
            browse_error: None,
            selected_apks: Vec::new(),
            replace: true,
            downgrade: false,
            install_running: false,
            install_results: Vec::new(),
            cmd_input: String::new(),
            history: Vec::new(),
            cmd_history: Vec::new(),
            history_cursor: None,
            cmd_running: false,
            focus_input: false,
            cmd_cancel: None,
            apps: Vec::new(),
            apps_for: None,
            apps_loading: false,
            apps_error: None,
            app_query: String::new(),
            app_filter: AppFilter::User,
            selected_app: None,
            app_action_running: false,
            confirm_app: None,
            app_meta: HashMap::new(),
            app_meta_requested: HashSet::new(),
            app_meta_pending: 0,
            meta_tx,
            scrcpy_version: adb::scrcpy_version(),
            scrcpy_child: None,
            scrcpy_log: Vec::new(),
            scrcpy_max_size: 0,
            scrcpy_turn_off: false,
            scrcpy_on_top: false,
            scrcpy_no_audio: false,
            spec: None,
            spec_for: None,
            spec_loading: false,
            spec_error: None,
            spec_props_open: false,
            spec_prop_query: String::new(),
            flash_img_dir,
            flash_img_entries: Vec::new(),
            flash_img_error: None,
            flash_img: None,
            flash_img_pending: None,
            flash_img_loading: false,
            flash_seq: 0,
            flash_diag: None,
            flash_diag_for: None,
            flash_diag_loading: false,
            flash_fastboot: Vec::new(),
            flash_mode: FlashMode::Flash,
            flash_run_mode: FlashMode::Flash,
            flash_run_backend: FlashBackend::Fastboot,
            flash_partition: "boot".to_string(),
            flash_backup: true,
            flash_confirm: false,
            flash_agree: false,
            flash_running: false,
            flash_slot: String::new(),
            flash_steps: Vec::new(),
            flash_log: Vec::new(),
            flash_done: None,
            flash_fb_support: None,
            flash_fb_support_for: None,
            flash_fb_support_loading: false,
            heimdall_action: HeimdallAction::Flash,
            heimdall_pit_path: String::new(),
            heimdall_no_reboot: false,
            heimdall_resume: false,
            heimdall_skip_size_check: false,
            heimdall_tflash: false,
            heimdall_repartition: false,
            heimdall_running: false,
            heimdall_output_title: String::new(),
            heimdall_output: String::new(),
            heimdall_output_ok: None,
            lang_open: false,
            odin_ports: Vec::new(),
            odin_port: None,
            odin_slots: odin::SLOT_KEYS
                .iter()
                .map(|k| OdinSlotState {
                    label: k,
                    enabled: false,
                    path: String::new(),
                })
                .collect(),
            odin_pit_enabled: false,
            odin_pit_path: String::new(),
            odin_reboot: true,
            odin_recovery: false,
            odin_efs_clear: false,
            odin_busy: false,
            odin_cancel: None,
            odin_log: Vec::new(),
            odin_parts: Vec::new(),
            odin_tar_members: Vec::new(),
            odin_tar_sig: String::new(),
            odin_tar_unchecked: HashSet::new(),
            odin_browse_target: OdinBrowseTarget::Slot(1),
            odin_pit_dump_path: odin::default_pit_save_path()
                .to_string_lossy()
                .to_string(),
            odin_progress_part: String::new(),
            odin_progress_done: 0,
            odin_progress_total: 0,
            odin_last_ok: None,
            odin_stopped: false,
            odin_result_text: String::new(),
            odin_confirm: None,
        };
        app.refresh_dir();
        app.flash_refresh_dir();
        app
    }

    // ------------------------------------------------------------------ state

    fn selected_device(&self) -> Option<&Device> {
        let sel = self.selected.as_ref()?;
        self.devices.iter().find(|d| &d.serial == sel)
    }

    fn device_brand(&self) -> String {
        if let Some(i) = &self.info {
            if self.selected.as_ref() == Some(&i.serial) && !i.manufacturer.is_empty() {
                return i.manufacturer.clone();
            }
        }
        if let Some(sp) = &self.spec {
            if self.spec_for.as_deref() == self.selected.as_deref() {
                let m = sp.prop("ro.product.manufacturer");
                if !m.is_empty() {
                    return m.to_string();
                }
                let b = sp.prop("ro.product.brand");
                if !b.is_empty() {
                    return b.to_string();
                }
            }
        }
        if let Some(d) = self.selected_device() {
            if d.is_heimdall() {
                return "samsung".to_string();
            }
            let m = d.model.to_lowercase();
            if m.contains("samsung") || m.contains("galaxy") {
                return "samsung".to_string();
            }
        }
        String::new()
    }

    fn toast(&mut self, text: impl Into<String>) {
        let text = tr(&text.into());
        self.snack = Some(Snack {
            text,
            error: false,
            at: Instant::now(),
        });
    }

    fn toast_error(&mut self, text: impl Into<String>) {
        let text = tr(&text.into());
        self.snack = Some(Snack {
            text,
            error: true,
            at: Instant::now(),
        });
    }

    fn set_theme(&mut self, ctx: &egui::Context, dark: bool) {
        self.dark = dark;
        self.pal = Palette::for_mode(dark);
        theme::apply_style(ctx, &self.pal, dark);
    }

    fn maybe_fetch_info(&mut self, ctx: &egui::Context) {
        let Some(serial) = self
            .devices
            .iter()
            .find(|d| Some(&d.serial) == self.selected.as_ref() && d.online())
            .map(|d| d.serial.clone())
        else {
            return;
        };
        if self.info_loading || self.info_for.as_deref() == Some(serial.as_str()) {
            return;
        }
        self.info_for = Some(serial.clone());
        self.info_loading = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let info = adb::device_info(&serial);
            let _ = tx.send(Msg::Info(info));
            ctx.request_repaint();
        });
    }

    fn drain_messages(&mut self, ctx: &egui::Context) {
        let msgs: Vec<Msg> = self.rx.try_iter().collect();
        for msg in msgs {
            match msg {
                Msg::Devices(res) => {
                    let prev = self.devices.clone();
                    match res {
                        Err(e) => self.adb_error = Some(e),
                        Ok(devs) => {
                            self.adb_error = None;
                            for d in &devs {
                                let was_online = prev
                                    .iter()
                                    .find(|p| p.serial == d.serial)
                                    .map(|p| p.online())
                                    .unwrap_or(false);
                                if was_online && !d.online() {
                                    let s = d.serial.as_str();
                                    if self.info_for.as_deref() == Some(s) {
                                        self.info = None;
                                        self.info_for = None;
                                        self.info_loading = false;
                                    }
                                    if self.spec_for.as_deref() == Some(s) {
                                        self.spec = None;
                                        self.spec_for = None;
                                        self.spec_loading = false;
                                        self.spec_error = None;
                                    }
                                    if self.apps_for.as_deref() == Some(s) {
                                        self.apps.clear();
                                        self.apps_for = None;
                                        self.apps_loading = false;
                                        self.selected_app = None;
                                    }
                                    if self.flash_diag_for.as_deref() == Some(s) {
                                        self.flash_diag = None;
                                        self.flash_diag_for = None;
                                        self.flash_diag_loading = false;
                                    }
                                }
                                if d.online()
                                    && !was_online
                                    && self.info_for.as_deref() == Some(d.serial.as_str())
                                {
                                    self.info_for = None;
                                    self.info = None;
                                }
                                if d.online()
                                    && !was_online
                                    && self.spec_for.as_deref() == Some(d.serial.as_str())
                                {
                                    self.spec_for = None;
                                    self.spec = None;
                                    self.spec_error = None;
                                }
                                if d.online()
                                    && !was_online
                                    && self.apps_for.as_deref() == Some(d.serial.as_str())
                                {
                                    self.apps_for = None;
                                    self.apps.clear();
                                    self.apps_loading = false;
                                    self.selected_app = None;
                                }
                                if d.online()
                                    && !was_online
                                    && self.flash_diag_for.as_deref() == Some(d.serial.as_str())
                                {
                                    self.flash_diag_for = None;
                                    self.flash_diag = None;
                                    self.flash_diag_loading = false;
                                }
                            }
                            self.devices = devs;
                            let sel_ok = self
                                .selected
                                .as_ref()
                                .and_then(|s| self.devices.iter().find(|d| &d.serial == s))
                                .map(|d| d.detected())
                                .unwrap_or(false);
                            if !sel_ok {
                                let new_sel = self
                                    .devices
                                    .iter()
                                    .find(|d| d.online())
                                    .or_else(|| self.devices.iter().find(|d| d.adb_available()))
                                    .or_else(|| self.devices.iter().find(|d| d.is_fastboot()))
                                    .or_else(|| self.devices.first())
                                    .map(|d| d.serial.clone());
                                if new_sel != self.selected {
                                    self.selected = new_sel;
                                    self.info = None;
                                    self.info_for = None;
                                    self.apps.clear();
                                    self.apps_for = None;
                                    self.apps_loading = false;
                                    self.apps_error = None;
                                    self.selected_app = None;
                                    self.flash_diag = None;
                                    self.flash_diag_for = None;
                                    self.flash_diag_loading = false;
                                }
                            }
                            self.maybe_fetch_info(ctx);
                        }
                    }
                }
                Msg::Info(info) => {
                    self.info_loading = false;
                    if self.info_for.as_deref() == Some(info.serial.as_str()) {
                        self.info = Some(info);
                    }
                }
                Msg::RebootDone { mode, output } => {
                    self.reboot_pending = false;
                    let text = output.text.trim().to_string();
                    if output.ok() && text.is_empty() {
                        self.toast(format!("Commande envoyée : {}", mode.label()));
                    } else if output.ok() {
                        let first = text.lines().next().unwrap_or("").to_string();
                        self.toast(format!("{} : {}", mode.label(), first));
                    } else {
                        let first = if text.is_empty() {
                            format!("code {}", output.code)
                        } else {
                            text.lines().next().unwrap_or("").to_string()
                        };
                        self.toast_error(format!("Échec {} : {}", mode.label(), first));
                    }
                }
                Msg::InstallDone {
                    index,
                    total,
                    name,
                    success,
                    message,
                } => {
                    self.install_results.push(InstallResultItem {
                        name,
                        success,
                        message,
                    });
                    if index + 1 >= total {
                        self.install_running = false;
                        let ok = self.install_results.iter().filter(|r| r.success).count();
                        let fail = self.install_results.len() - ok;
                        if fail == 0 {
                            self.toast(format!("Installation terminée : {ok} APK installé(s)"));
                        } else {
                            self.toast_error(format!(
                                "Installation terminée : {ok} réussi(s), {fail} échec(s)"
                            ));
                        }
                    }
                }
                Msg::CmdDone { cmd, output } => {
                    self.cmd_running = false;
                    self.cmd_cancel = None;
                    let mut text = output.text.trim_end().to_string();
                    if text.is_empty() && output.code != 0 {
                        text = format!("[code de sortie {}]", output.code);
                    }
                    const MAX: usize = 60_000;
                    if text.len() > MAX {
                        let mut cut = MAX;
                        while cut > 0 && !text.is_char_boundary(cut) {
                            cut -= 1;
                        }
                        let rest = text.len() - cut;
                        text.truncate(cut);
                        text.push_str(&format!("\n… ({rest} caractères tronqués)"));
                    }
                    if let Some(e) = self
                        .history
                        .iter_mut()
                        .rev()
                        .find(|e| e.running && e.cmd == cmd)
                    {
                        e.running = false;
                        e.error = output.timed_out || output.cancelled;
                        e.output = text;
                    }
                    if output.cancelled {
                        self.toast("Commande arrêtée.");
                    }
                }
                Msg::AppsLoaded { serial, result } => {
                    if self.apps_for.as_deref() == Some(serial.as_str()) {
                        self.apps_loading = false;
                        match result {
                            Ok(list) => {
                                self.apps_error = None;
                                self.apps = list;
                                if let Some(sel) = &self.selected_app {
                                    if !self.apps.iter().any(|a| &a.package == sel) {
                                        self.selected_app = None;
                                    }
                                }
                            }
                            Err(e) => self.apps_error = Some(e),
                        }
                    }
                }
                Msg::AppActionDone {
                    action,
                    package,
                    output,
                } => {
                    self.app_action_running = false;
                    let text = output.text.trim().to_string();
                    let low = text.to_lowercase();
                    let success = output.ok()
                        && !output.timed_out
                        && !low.contains("fail")
                        && !low.contains("error");
                    if success {
                        if action == AppAction::Uninstall {
                            self.apps.retain(|a| a.package != package);
                            if self.selected_app.as_deref() == Some(package.as_str()) {
                                self.selected_app = None;
                            }
                        }
                        self.toast(format!("{} : {}", package, action.done_label()));
                    } else {
                        let first = if text.is_empty() {
                            format!("code {}", output.code)
                        } else {
                            text.lines().next().unwrap_or("").to_string()
                        };
                        self.toast_error(format!(
                            "Échec ({}) : {first}",
                            action.label().to_lowercase()
                        ));
                    }
                }
                Msg::AppMeta {
                    serial,
                    package,
                    label,
                    icon,
                    ok,
                } => {
                    self.app_meta_pending = self.app_meta_pending.saturating_sub(1);
                    if ok && self.apps_for.as_deref() == Some(serial.as_str()) {
                        let tex = icon.and_then(|(w, h, bytes)| {
                            if w == 0 || h == 0 || bytes.len() != (w as usize) * (h as usize) * 4 {
                                return None;
                            }
                            let img = egui::ColorImage::from_rgba_unmultiplied(
                                [w as usize, h as usize],
                                &bytes,
                            );
                            Some(ctx.load_texture(
                                format!("appicon:{package}"),
                                img,
                                egui::TextureOptions::LINEAR,
                            ))
                        });
                        self.app_meta.insert(package, AppMeta { label, icon: tex });
                    }
                }
                Msg::ScrcpyLog(line) => {
                    let line = line.trim_end().to_string();
                    if !line.is_empty() {
                        if self.scrcpy_log.len() >= 80 {
                            self.scrcpy_log.remove(0);
                        }
                        self.scrcpy_log.push(line);
                    }
                }
                Msg::Spec { serial, result } => {
                    if self.spec_for.as_deref() == Some(serial.as_str()) {
                        self.spec_loading = false;
                        match result {
                            Ok(info) => {
                                self.spec = Some(info);
                                self.spec_error = None;
                            }
                            Err(e) => {
                                self.spec = None;
                                self.spec_error = Some(e);
                            }
                        }
                    }
                }
                Msg::FlashDiag { serial, diag } => {
                    if self.flash_diag_for.as_deref() == Some(serial.as_str()) {
                        self.flash_diag_loading = false;
                        if !diag.slot.is_empty() {
                            self.flash_slot = diag.slot.clone();
                        }
                        self.flash_diag = Some(diag);
                    }
                }
                Msg::FlashImage { gen, result } => {
                    if gen == self.flash_seq {
                        self.flash_img_loading = false;
                        self.flash_img_pending = None;
                        match result {
                            Ok(info) => {
                                self.flash_img = Some(info);
                                self.flash_img_error = None;
                            }
                            Err(e) => {
                                self.flash_img = None;
                                self.flash_img_error = Some(e);
                            }
                        }
                    }
                }
                Msg::FlashEvent(ev) => match ev {
                    FlashEvent::Step {
                        index,
                        state,
                        detail,
                    } => {
                        if let Some(s) = self.flash_steps.get_mut(index) {
                            s.state = Some(state);
                            s.detail = detail;
                        }
                    }
                    FlashEvent::Log(line) => {
                        if self.flash_log.len() >= 300 {
                            self.flash_log.remove(0);
                        }
                        self.flash_log.push(line);
                    }
                    FlashEvent::Done { ok, message } => {
                        self.flash_running = false;
                        self.flash_done = Some((ok, message.clone()));
                        if ok {
                            if self.flash_run_backend == FlashBackend::Heimdall {
                                self.toast("Flashage Heimdall terminé.");
                            } else if self.flash_run_mode == FlashMode::Boot {
                                self.toast("Boot temporaire terminé.");
                            } else {
                                self.toast("Flashage terminé.");
                            }
                        } else {
                            self.toast_error(message);
                        }
                        self.flash_diag = None;
                        self.flash_diag_for = None;
                        self.flash_diag_loading = false;
                    }
                },
                Msg::HeimdallDone { title, ok, output } => {
                    self.heimdall_running = false;
                    self.heimdall_output_title = title.clone();
                    self.heimdall_output_ok = Some(ok);
                    self.heimdall_output = output;
                    if ok {
                        self.toast(format!("{title} : terminé."));
                    } else {
                        self.toast_error(format!("{title} : échec."));
                    }
                }
                Msg::FastbootSupport { key, result } => {
                    self.flash_fb_support_loading = false;
                    if self.flash_fb_support_for.as_deref() == Some(key.as_str()) {
                        self.flash_fb_support = Some(result);
                    }
                }
                Msg::Fastboot(list) => {
                    if self.flash_fastboot != list {
                        self.flash_fastboot = list;
                    }
                }
                Msg::OdinDevices(list) => {
                    let ports: Vec<String> = list.iter().map(|p| p.port.clone()).collect();
                    odin::invalidate_missing_ports(&ports);
                    let old_ports: Vec<String> =
                        self.odin_ports.iter().map(|p| p.port.clone()).collect();
                    if old_ports != ports {
                        self.odin_ports = list;
                        let still_there = self
                            .odin_port
                            .as_deref()
                            .map(|p| ports.iter().any(|x| x == p))
                            .unwrap_or(false);
                        if !still_there {
                            self.odin_port = ports.first().cloned();
                        }
                    }
                }
                Msg::OdinEvent(ev) => match ev {
                    OdinEvent::Log(line) => {
                        if self.odin_log.len() >= 400 {
                            self.odin_log.remove(0);
                        }
                        self.odin_log.push(line);
                    }
                    OdinEvent::Progress { part, done, total } => {
                        self.odin_progress_part = part;
                        self.odin_progress_done = done;
                        self.odin_progress_total = total;
                    }
                    OdinEvent::Pit(parts) => {
                        self.odin_parts = parts;
                    }
                    OdinEvent::Done { ok, message } => {
                        self.odin_busy = false;
                        self.odin_cancel = None;
                        self.odin_last_ok = Some(ok);
                        self.odin_stopped = !ok && message.contains("Stopped by user");
                        self.odin_result_text = if self.odin_stopped {
                            "Arrêté".to_string()
                        } else {
                            message.clone()
                        };
                        if self.odin_log.len() >= 400 {
                            self.odin_log.remove(0);
                        }
                        self.odin_log.push(format!(
                            "{}: {}",
                            if ok { "Terminé" } else { "Erreur" },
                            message
                        ));
                        if ok {
                            self.toast("Odin : terminé.");
                        } else {
                            self.toast_error(format!("Odin : {message}"));
                        }
                    }
                },
            }
        }
    }

    fn maybe_fetch_spec(&mut self, ctx: &egui::Context, force: bool) {
        if self.spec_loading {
            return;
        }
        let Some(serial) = self
            .devices
            .iter()
            .find(|d| Some(&d.serial) == self.selected.as_ref() && d.online())
            .map(|d| d.serial.clone())
        else {
            return;
        };
        if self.spec_for.as_deref() == Some(serial.as_str()) {
            if !force {
                return;
            }
        } else {
            self.spec = None;
            self.spec_error = None;
            self.spec_props_open = false;
            self.spec_prop_query.clear();
        }
        self.spec_for = Some(serial.clone());
        self.spec_loading = true;
        self.spec_error = None;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = phoneinfo::load(&serial);
            let _ = tx.send(Msg::Spec { serial, result });
            ctx.request_repaint();
        });
    }

    // -------------------------------------------------------------- sideload

    fn refresh_dir(&mut self) {
        let mut items = Vec::new();
        match std::fs::read_dir(&self.browse_dir) {
            Ok(rd) => {
                self.browse_error = None;
                for ent in rd.flatten() {
                    let name = ent.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') {
                        continue;
                    }
                    let path = ent.path();
                    let Ok(meta) = std::fs::metadata(&path) else {
                        continue;
                    };
                    if meta.is_dir() {
                        items.push(FileItem {
                            path,
                            name,
                            is_dir: true,
                            size: 0,
                        });
                    } else if name.to_lowercase().ends_with(".apk") {
                        items.push(FileItem {
                            path,
                            name,
                            is_dir: false,
                            size: meta.len(),
                        });
                    }
                }
                items.sort_by(|a, b| {
                    b.is_dir
                        .cmp(&a.is_dir)
                        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                });
            }
            Err(e) => {
                self.browse_error = Some(format!("Impossible de lire ce dossier : {e}"));
            }
        }
        self.entries = items;
    }

    fn set_dir(&mut self, path: PathBuf) {
        if std::fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false) {
            self.browse_dir = path;
            self.refresh_dir();
        }
    }

    fn go_up(&mut self) {
        if let Some(parent) = self.browse_dir.parent() {
            let p = parent.to_path_buf();
            self.set_dir(p);
        }
    }

    fn toggle_apk(&mut self, path: PathBuf) {
        if let Some(i) = self.selected_apks.iter().position(|p| p == &path) {
            self.selected_apks.remove(i);
        } else {
            self.selected_apks.push(path);
        }
    }

    fn start_install(&mut self, ctx: &egui::Context) {
        let Some(dev) = self.selected_device().cloned() else {
            self.toast_error("Aucun appareil connecté.");
            return;
        };
        if !dev.online() {
            self.toast_error(adb_not_ready_toast(&dev));
            return;
        }
        if self.install_running || self.selected_apks.is_empty() {
            return;
        }
        let apks = std::mem::take(&mut self.selected_apks);
        self.install_running = true;
        self.install_results.clear();
        self.toast(format!("Installation de {} APK…", apks.len()));
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let replace = self.replace;
        let downgrade = self.downgrade;
        let serial = dev.serial.clone();
        std::thread::spawn(move || {
            let total = apks.len();
            for (index, path) in apks.iter().enumerate() {
                let path_str = path.to_string_lossy().to_string();
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path_str.clone());
                let out = adb::install_apk(&serial, &path_str, replace, downgrade);
                let message = out.text.trim().to_string();
                let success = out.ok() && message.contains("Success");
                let _ = tx.send(Msg::InstallDone {
                    index,
                    total,
                    name,
                    success,
                    message,
                });
                ctx.request_repaint();
            }
        });
    }

    // --------------------------------------------------------------- console

    fn run_command(&mut self, ctx: &egui::Context, cmd: &str) {
        let cmd = cmd.trim().to_string();
        if cmd.is_empty() || self.cmd_running {
            return;
        }
        let Some(dev) = self.selected_device().cloned() else {
            self.toast_error("Aucun appareil connecté.");
            return;
        };
        if !dev.adb_shell_ok() {
            self.toast_error(adb_not_ready_toast(&dev));
            return;
        }
        if self.cmd_history.last().map(|s| s.as_str()) != Some(cmd.as_str()) {
            self.cmd_history.push(cmd.clone());
        }
        self.history_cursor = None;
        self.cmd_running = true;
        self.history.push(ConsoleEntry {
            cmd: cmd.clone(),
            output: String::new(),
            running: true,
            error: false,
        });
        let flag = Arc::new(AtomicBool::new(false));
        self.cmd_cancel = Some(flag.clone());
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let serial = dev.serial.clone();
        std::thread::spawn(move || {
            let output = adb::shell_cancellable(&serial, &cmd, Duration::from_secs(90), flag);
            let _ = tx.send(Msg::CmdDone { cmd, output });
            ctx.request_repaint();
        });
    }

    fn history_prev(&mut self) {
        if self.cmd_history.is_empty() {
            return;
        }
        let idx = match self.history_cursor {
            Some(0) => 0,
            Some(i) => i - 1,
            None => self.cmd_history.len() - 1,
        };
        self.history_cursor = Some(idx);
        self.cmd_input = self.cmd_history[idx].clone();
    }

    fn history_next(&mut self) {
        let Some(i) = self.history_cursor else {
            return;
        };
        if i + 1 >= self.cmd_history.len() {
            self.history_cursor = None;
            self.cmd_input.clear();
        } else {
            self.history_cursor = Some(i + 1);
            self.cmd_input = self.cmd_history[i + 1].clone();
        }
    }

    // ------------------------------------------------------------------- apps

    fn maybe_fetch_apps(&mut self, ctx: &egui::Context) {
        if self.screen != Screen::Apps {
            return;
        }
        let Some(serial) = self
            .devices
            .iter()
            .find(|d| Some(&d.serial) == self.selected.as_ref() && d.online())
            .map(|d| d.serial.clone())
        else {
            return;
        };
        if self.apps_loading || self.apps_for.as_deref() == Some(serial.as_str()) {
            return;
        }
        self.apps_for = Some(serial.clone());
        self.apps_loading = true;
        self.apps_error = None;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = adb::list_apps(&serial);
            let _ = tx.send(Msg::AppsLoaded { serial, result });
            ctx.request_repaint();
        });
    }

    fn request_app_meta(&mut self, serial: &str, package: &str, apk_path: &str) {
        if self.app_meta.contains_key(package)
            || self.app_meta_requested.contains(package)
            || self.app_meta_pending >= 12
        {
            return;
        }
        self.app_meta_requested.insert(package.to_string());
        self.app_meta_pending += 1;
        let _ = self.meta_tx.send(MetaRequest {
            serial: serial.to_string(),
            package: package.to_string(),
            apk_path: apk_path.to_string(),
        });
    }

    fn run_app_action(&mut self, ctx: &egui::Context, action: AppAction, package: String) {
        let Some(dev) = self.selected_device().cloned() else {
            self.toast_error("Aucun appareil connecté.");
            return;
        };
        if !dev.online() {
            self.toast_error(adb_not_ready_toast(&dev));
            return;
        }
        if self.app_action_running {
            return;
        }
        self.app_action_running = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let serial = dev.serial.clone();
        std::thread::spawn(move || {
            let output = match action {
                AppAction::ClearCache => adb::app_clear_cache(&serial, &package),
                AppAction::ClearData => adb::app_clear_data(&serial, &package),
                AppAction::ForceStop => adb::app_force_stop(&serial, &package),
                AppAction::Uninstall => adb::uninstall_app(&serial, &package),
            };
            let _ = tx.send(Msg::AppActionDone {
                action,
                package,
                output,
            });
            ctx.request_repaint();
        });
    }

    // ----------------------------------------------------------------- scrcpy

    fn start_scrcpy(&mut self, ctx: &egui::Context) {
        if self.scrcpy_child.is_some() {
            return;
        }
        let Some(dev) = self.selected_device().cloned() else {
            self.toast_error("Aucun appareil connecté.");
            return;
        };
        if !dev.online() {
            self.toast_error(adb_not_ready_toast(&dev));
            return;
        }
        if self.scrcpy_version.is_none() {
            self.toast_error("scrcpy n'est pas installé sur ce PC.");
            return;
        }
        let mut args: Vec<String> = vec![
            "-s".to_string(),
            dev.serial.clone(),
            format!("--window-title={}", dev.display_name()),
        ];
        if self.scrcpy_max_size > 0 {
            args.push(format!("--max-size={}", self.scrcpy_max_size));
        }
        if self.scrcpy_turn_off {
            args.push("--turn-screen-off".to_string());
        }
        if self.scrcpy_on_top {
            args.push("--always-on-top".to_string());
        }
        if self.scrcpy_no_audio {
            args.push("--no-audio".to_string());
        }
        let mut cmd = std::process::Command::new(adb::scrcpy_bin());
        cmd.args(&args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped());
        match cmd.spawn() {
            Ok(mut child) => {
                self.scrcpy_log.clear();
                self.scrcpy_log
                    .push(format!("scrcpy {}", args.join(" ")));
                if let Some(stderr) = child.stderr.take() {
                    let tx = self.tx.clone();
                    let ctx = ctx.clone();
                    std::thread::spawn(move || {
                        use std::io::{BufRead, BufReader};
                        let reader = BufReader::new(stderr);
                        for line in reader.lines().map_while(Result::ok) {
                            if tx.send(Msg::ScrcpyLog(line)).is_err() {
                                break;
                            }
                            ctx.request_repaint();
                        }
                    });
                }
                self.scrcpy_child = Some(child);
                self.toast("Miroir d'écran lancé.");
            }
            Err(e) => {
                self.toast_error(format!("Impossible de lancer scrcpy : {e}"));
            }
        }
    }

    fn stop_scrcpy(&mut self) {
        let was_running = self.scrcpy_child.is_some();
        if let Some(child) = &mut self.scrcpy_child {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.scrcpy_child = None;
        if was_running {
            self.scrcpy_log.push("Miroir arrêté.".to_string());
            self.toast("Miroir d'écran arrêté.");
        }
    }

    fn poll_scrcpy(&mut self, ctx: &egui::Context) {
        let mut exit: Option<Option<i32>> = None;
        if let Some(child) = &mut self.scrcpy_child {
            match child.try_wait() {
                Ok(Some(status)) => exit = Some(status.code()),
                Ok(None) => {}
                Err(_) => exit = Some(None),
            }
        }
        if let Some(code) = exit {
            self.scrcpy_child = None;
            let suffix = code
                .map(|c| format!(" (code {c})"))
                .unwrap_or_default();
            self.scrcpy_log
                .push(format!("La fenêtre du miroir s'est fermée{suffix}."));
            self.toast("Miroir d'écran fermé.");
        }
        if self.scrcpy_child.is_some() {
            ctx.request_repaint_after(Duration::from_millis(300));
        }
    }

    // ----------------------------------------------------------------- layout

    fn ui_sidebar(&mut self, ui: &mut Ui) {
        let pal = self.pal.clone();
        let mut nav_click: Option<Screen> = None;
        let mut refresh_now = false;
        let mut select: Option<String> = None;
        let mut heimdall_blocked = false;
        let mut odin_blocked = false;

        egui::Panel::left("sidebar")
            .resizable(false)
            .exact_size(292.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(pal.surface)
                    .inner_margin(Margin {
                        left: 20,
                        right: 20,
                        top: 22,
                        bottom: 16,
                    }),
            )
            .show(ui, |ui| {
                let w = ui.available_width();

                // Logo
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
                    ui.painter().rect_filled(rect, 15.0, pal.primary);
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        ic::TERMINAL,
                        theme::icons(26.0),
                        pal.on_primary,
                    );
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        tr_label(ui, 
                            tr_rich("Multi Tool")
                                .font(theme::bold(22.0))
                                .color(pal.on_surface),
                        );
                        tr_label(ui, 
                            tr_rich("Boîte à outils Android")
                                .font(theme::regular(12.0))
                                .color(pal.on_surface_variant),
                        );
                    });
                });
                ui.add_space(22.0);

                let heimdall_ready = self.devices.iter().any(|d| d.is_heimdall());
                let odin_ready = !self.odin_ports.is_empty();
                let nav_items: [(Screen, &str, &str, bool); 9] = [
                    (Screen::Home, ic::WIDGETS, "Outils", true),
                    (Screen::Apps, ic::APPS, "Applications", true),
                    (Screen::Mirror, ic::CAST_CONNECTED, "Écran", true),
                    (Screen::Specs, ic::INFO, "À propos", true),
                    (Screen::Flash, ic::FLASH_ON, "Flashage", true),
                    (Screen::Heimdall, ic::DOWNLOAD, "Heimdall", heimdall_ready),
                    (Screen::Odin, ic::USB, "Odin", odin_ready),
                    (Screen::Sideload, ic::SYSTEM_UPDATE, "Sideload APK", true),
                    (Screen::Console, ic::TERMINAL, "Console", true),
                ];
                for (screen, icon, label, enabled) in nav_items {
                    if widgets::nav_item(
                        ui,
                        &pal,
                        icon,
                        label,
                        self.screen == screen,
                        w,
                        enabled,
                    )
                    .clicked()
                    {
                        if enabled {
                            nav_click = Some(screen);
                        } else if screen == Screen::Odin {
                            odin_blocked = true;
                        } else {
                            heimdall_blocked = true;
                        }
                    }
                    ui.add_space(2.0);
                }

                ui.add_space(16.0);
                widgets::divider(ui, pal.outline_variant, w);
                ui.add_space(12.0);

                ui.horizontal(|ui| {
                    tr_label(ui, 
                        tr_rich("APPAREILS")
                            .font(theme::medium(11.5))
                            .color(pal.on_surface_variant),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button(
                            ui,
                            &pal,
                            ic::REFRESH,
                            32.0,
                            Color32::TRANSPARENT,
                            pal.on_surface_variant,
                            pal.surface_container_high,
                            "Actualiser la liste",
                        )
                        .clicked()
                        {
                            refresh_now = true;
                        }
                    });
                });
                ui.add_space(4.0);

                ScrollArea::vertical()
                    .id_salt("devices")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(w);
                        if let Some(err) = &self.adb_error {
                            egui::Frame::new()
                                .fill(pal.error_container)
                                .corner_radius(18.0)
                                .inner_margin(Margin::symmetric(14, 12))
                                .show(ui, |ui| {
                                    ui.set_width(w - 28.0);
                                    tr_label(ui, 
                                        tr_rich("adb introuvable ou en erreur")
                                            .font(theme::medium(13.0))
                                            .color(pal.on_error_container),
                                    );
                                    ui.add_space(2.0);
                                    ui.add(
                                        tr_egui_label(
                                            tr_rich(err)
                                                .font(theme::regular(11.5))
                                                .color(pal.on_error_container),
                                        )
                                        .wrap(),
                                    );
                                });
                        } else if self.devices.is_empty() {
                            ui.add_space(6.0);
                            ui.add(
                                tr_egui_label(
                                    tr_rich(
                                        "Aucun téléphone détecté. Branchez un appareil en USB avec le débogage USB activé.",
                                    )
                                    .font(theme::regular(12.5))
                                    .color(pal.on_surface_variant),
                                )
                                .wrap(),
                            );
                        }
                        for dev in &self.devices {
                            let selected = self.selected.as_deref() == Some(dev.serial.as_str());
                            let dot = device_dot(dev, &pal);
                            if widgets::device_card(
                                ui,
                                &pal,
                                w,
                                &dev.display_name(),
                                &dev.serial,
                                dev.state_label(),
                                dot,
                                selected,
                            )
                            .clicked()
                            {
                                select = Some(dev.serial.clone());
                            }
                            ui.add_space(4.0);
                        }
                    });
            });

        if heimdall_blocked {
            self.toast_error(
                "Heimdall est disponible seulement quand un téléphone Samsung est détecté en mode Download.",
            );
        }
        if odin_blocked {
            self.toast_error(
                "Odin est disponible seulement quand un port série Samsung est détecté en mode Download.",
            );
        }
        if let Some(screen) = nav_click {
            self.screen = screen;
            if screen == Screen::Console {
                self.focus_input = true;
            }
            if screen == Screen::Apps {
                let ctx = ui.ctx().clone();
                self.maybe_fetch_apps(&ctx);
            }
            if screen == Screen::Specs {
                let ctx = ui.ctx().clone();
                self.maybe_fetch_spec(&ctx, false);
            }
            if screen == Screen::Flash {
                let ctx = ui.ctx().clone();
                self.maybe_fetch_flash_diag(&ctx, false);
            }
            if screen == Screen::Flash || screen == Screen::Heimdall || screen == Screen::Odin {
                self.flash_refresh_dir();
            }
            if screen == Screen::Odin {
                self.odin_sync_tar();
            }
        }
        if refresh_now {
            spawn_refresh(self.tx.clone(), ui.ctx().clone());
        }
        if let Some(serial) = select {
            if self.selected.as_deref() != Some(serial.as_str()) {
                self.selected = Some(serial);
                self.info = None;
                self.info_for = None;
                self.flash_diag = None;
                self.flash_diag_for = None;
                self.flash_diag_loading = false;
                let ctx = ui.ctx().clone();
                self.maybe_fetch_info(&ctx);
            }
        }
    }

    fn ui_content(&mut self, ui: &mut Ui) {
        let pal = self.pal.clone();
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default_margins()
            .frame(
                egui::Frame::new()
                    .fill(pal.surface)
                    .inner_margin(Margin {
                        left: 28,
                        right: 28,
                        top: 24,
                        bottom: 20,
                    }),
            )
            .show(ui, |ui| {
                self.ui_header(ui, &ctx);
                match self.screen {
                    Screen::Home => self.ui_home(ui, &ctx),
                    Screen::Apps => self.ui_apps(ui, &ctx),
                    Screen::Mirror => self.ui_mirror(ui, &ctx),
                    Screen::Specs => self.ui_specs(ui, &ctx),
                    Screen::Flash => self.ui_flash(ui, &ctx),
                    Screen::Heimdall => self.ui_heimdall(ui, &ctx),
                    Screen::Odin => self.ui_odin(ui, &ctx),
                    Screen::Sideload => self.ui_sideload(ui, &ctx),
                    Screen::Console => self.ui_console(ui, &ctx),
                }
            });
    }

    fn ui_header(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        let (title, subtitle) = match self.screen {
            Screen::Home => ("Outils", "Gérez votre téléphone Android depuis le PC."),
            Screen::Apps => (
                "Applications",
                "Gérez les applications installées sur le téléphone.",
            ),
            Screen::Mirror => (
                "Miroir d'écran",
                "Affichez et contrôlez le téléphone sur le PC avec scrcpy.",
            ),
            Screen::Specs => (
                "À propos du téléphone",
                "Fiche technique complète de l'appareil sélectionné.",
            ),
            Screen::Flash => (
                "Flashage",
                "Flashez une partition en mode Recovery ou Fastboot, avec contrôles de sécurité.",
            ),
            Screen::Heimdall => (
                "Heimdall",
                "Flashage Samsung en mode Download : disponible seulement si Heimdall détecte le téléphone.",
            ),
            Screen::Odin => (
                "Odin",
                "Flashage Samsung en mode Download (protocole Odin / LOKE) : firmware BL, AP, CP, CSC et USERDATA.",
            ),
            Screen::Sideload => (
                "Sideload APK",
                "Installez des applications sur l'appareil sélectionné.",
            ),
            Screen::Console => (
                "Console",
                "Exécutez des commandes adb shell sur l'appareil.",
            ),
        };
        let mut toggle_theme = false;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                tr_label(ui, 
                    tr_rich(title)
                        .font(theme::bold(30.0))
                        .color(pal.on_surface),
                );
                tr_label(ui, 
                    tr_rich(subtitle)
                        .font(theme::regular(13.5))
                        .color(pal.on_surface_variant),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let icon = if self.dark {
                    ic::LIGHT_MODE
                } else {
                    ic::DARK_MODE
                };
                if widgets::icon_button(
                    ui,
                    &pal,
                    icon,
                    42.0,
                    pal.surface_container_high,
                    pal.on_surface_variant,
                    pal.surface_container_highest,
                    if self.dark {
                        "Thème clair"
                    } else {
                        "Thème sombre"
                    },
                )
                .clicked()
                {
                    toggle_theme = true;
                }
                if widgets::pill_button(
                    ui,
                    &pal,
                    Vec2::new(92.0, 42.0),
                    Some(ic::LANGUAGE),
                    i18n::lang().code(),
                    pal.surface_container_high,
                    pal.on_surface_variant,
                    true,
                )
                .on_hover_text(i18n::tr("Langue"))
                .clicked()
                {
                    self.lang_open = true;
                }
                ui.add_space(4.0);
                if let Some(dev) = self.selected_device() {
                    ui.add_space(4.0);
                    let (dot, label) = (device_dot(dev, &pal), dev.state_label());
                    widgets::status_chip(
                        ui,
                        pal.surface_container_high,
                        pal.on_surface,
                        dot,
                        &format!("{} · {}", dev.display_name(), label),
                    );
                }
            });
        });
        if toggle_theme {
            self.set_theme(ctx, !self.dark);
        }
        ui.add_space(16.0);
    }

    // ------------------------------------------------------------------- home

    fn ui_home(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        let selected = self.selected_device().cloned();
        let brand = self.device_brand();
        let reboot_modes = adb::reboot_modes_for(&brand);
        let info = self
            .info
            .clone()
            .filter(|i| Some(&i.serial) == self.selected.as_ref());
        let mut refresh_clicked = false;
        let mut reboot_click: Option<RebootMode> = None;
        let mut no_device_click = false;

        ScrollArea::vertical()
            .id_salt("home_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let w = ui.available_width();
                let online = selected.as_ref().map(|d| d.online()).unwrap_or(false);
                let can_reboot = selected.as_ref().map(|d| d.adb_shell_ok()).unwrap_or(false);

                // Hero card -------------------------------------------------
                match &selected {
                    Some(dev) => {
                        let inner_w = (w - 52.0).max(200.0);
                        let title = match &info {
                            Some(i) if !i.model.is_empty() => {
                                let m = i.manufacturer.to_lowercase();
                                if !m.is_empty()
                                    && !i.model.to_lowercase().contains(&m)
                                    && m != "unknown"
                                {
                                    format!("{} {}", i.manufacturer, i.model)
                                } else {
                                    i.model.clone()
                                }
                            }
                            _ => dev.display_name(),
                        };
                        let mut details: Vec<String> = Vec::new();
                        if let Some(i) = &info {
                            if !i.release.is_empty() {
                                details.push(format!("Android {}", i.release));
                            }
                            if !i.sdk.is_empty() {
                                details.push(format!("SDK {}", i.sdk));
                            }
                            if !i.abi.is_empty() {
                                details.push(i.abi.clone());
                            }
                            if !i.battery.is_empty() {
                                details.push(format!("Batterie {} %", i.battery));
                            }
                        }
                        if details.is_empty() {
                            details.push(match dev.state.as_str() {
                                "fastboot" | "bootloader" => "Mode Bootloader (Fastboot)".to_string(),
                                "recovery" => "Mode Recovery · ADB actif".to_string(),
                                "sideload" => "Mode Sideload · ADB actif".to_string(),
                                "rescue" => "Mode Rescue · ADB actif".to_string(),
                                "download" => "Mode Download · Heimdall".to_string(),
                                "unauthorized" => "Débogage USB à autoriser".to_string(),
                                _ if online => "Lecture des informations…".to_string(),
                                _ => format!("Série {}", dev.serial),
                            });
                        }
                        let details_line = details.join(" · ");
                        let warning_line: Option<(String, Color32)> = match dev.state.as_str() {
                            "unauthorized" => Some((
                                "Acceptez la demande « Autoriser le débogage USB » sur le téléphone."
                                    .to_string(),
                                pal.error,
                            )),
                            "offline" => Some((
                                "Appareil hors ligne : rebranchez le câble USB.".to_string(),
                                pal.error,
                            )),
                            "recovery" => Some((
                                "ADB fonctionne en mode Recovery. Redémarrez dans Android pour utiliser toutes les fonctions."
                                    .to_string(),
                                theme::with_alpha(pal.on_primary_container, 225),
                            )),
                            "sideload" => Some((
                                "Le téléphone est en mode Sideload (envoi d'un paquet)."
                                    .to_string(),
                                theme::with_alpha(pal.on_primary_container, 225),
                            )),
                            "fastboot" | "bootloader" => Some((
                                "Téléphone en mode bootloader. Ouvrez l'onglet Flashage pour flasher une image ou redémarrez dans Android."
                                    .to_string(),
                                theme::with_alpha(pal.on_primary_container, 225),
                            )),
                            "download" => Some((
                                "Téléphone Samsung en mode Download (Heimdall). Ouvrez l'onglet Flashage pour écrire une partition."
                                    .to_string(),
                                theme::with_alpha(pal.on_primary_container, 225),
                            )),
                            _ if !online => Some((
                                "Appareil indisponible pour le moment.".to_string(),
                                pal.error,
                            )),
                            _ => None,
                        };

                        egui::Frame::new()
                            .fill(pal.primary_container)
                            .corner_radius(32.0)
                            .inner_margin(Margin::symmetric(26, 22))
                            .show(ui, |ui| {
                                ui.set_width(inner_w);
                                ui.horizontal(|ui| {
                                    ui.allocate_ui_with_layout(
                                        Vec2::new((inner_w - 136.0).max(150.0), 112.0),
                                        Layout::top_down(Align::Min),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.y = 3.0;
                                            tr_label(ui, 
                                                tr_rich("APPAREIL SÉLECTIONNÉ")
                                                    .font(theme::medium(11.0))
                                                    .color(theme::with_alpha(
                                                        pal.on_primary_container,
                                                        185,
                                                    )),
                                            );
                                            ui.add(
                                                tr_egui_label(
                                                    tr_rich(&title)
                                                        .font(theme::bold(28.0))
                                                        .color(pal.on_primary_container),
                                                )
                                                .truncate(),
                                            );
                                            ui.add(
                                                tr_egui_label(
                                                    tr_rich(&details_line)
                                                        .font(theme::regular(13.5))
                                                        .color(theme::with_alpha(
                                                            pal.on_primary_container,
                                                            215,
                                                        )),
                                                )
                                                .truncate(),
                                            );
                                            if let Some((warn, col)) = warning_line {
                                                tr_label(ui, 
                                                    tr_rich(warn)
                                                        .font(theme::medium(12.0))
                                                        .color(col),
                                                );
                                            }
                                            ui.add_space(3.0);
                                            ui.horizontal(|ui| {
                                                widgets::badge(
                                                    ui,
                                                    theme::with_alpha(
                                                        pal.on_primary_container,
                                                        26,
                                                    ),
                                                    pal.on_primary_container,
                                                    &format!("Série {}", dev.serial),
                                                );
                                                if let Some(i) = &info {
                                                    if !i.slot.is_empty() {
                                                        widgets::badge(
                                                            ui,
                                                            theme::with_alpha(
                                                                pal.on_primary_container,
                                                                26,
                                                            ),
                                                            pal.on_primary_container,
                                                            &format!("Slot {}", i.slot),
                                                        );
                                                    }
                                                }
                                                if info.is_none() && self.info_loading && online {
                                                    widgets::loading_dots(
                                                        ui,
                                                        pal.on_primary_container,
                                                        20.0,
                                                    );
                                                }
                                            });
                                        },
                                    );
                                    let (rect, _) = ui.allocate_exact_size(
                                        Vec2::new(136.0, 112.0),
                                        Sense::hover(),
                                    );
                                    let p = ui.painter();
                                    let c = rect.center();
                                    p.circle_filled(
                                        c,
                                        46.0,
                                        theme::with_alpha(pal.on_primary_container, 24),
                                    );
                                    let r2 = egui::Rect::from_center_size(
                                        c + Vec2::new(30.0, -26.0),
                                        Vec2::splat(30.0),
                                    );
                                    p.rect_filled(
                                        r2,
                                        10.0,
                                        theme::with_alpha(pal.on_primary_container, 48),
                                    );
                                    p.text(
                                        c,
                                        Align2::CENTER_CENTER,
                                        ic::SMART_PHONE,
                                        theme::icons(46.0),
                                        pal.on_primary_container,
                                    );
                                });
                            });
                    }
                    None => {
                        let inner_w = (w - 52.0).max(200.0);
                        egui::Frame::new()
                            .fill(pal.surface_container_low)
                            .corner_radius(32.0)
                            .inner_margin(Margin::symmetric(26, 22))
                            .show(ui, |ui| {
                                ui.set_width(inner_w);
                                ui.horizontal(|ui| {
                                    let (r, _) =
                                        ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                                    ui.painter().circle_filled(r.center(), 32.0, pal.tertiary_container);
                                    ui.painter().text(
                                        r.center(),
                                        Align2::CENTER_CENTER,
                                        ic::USB,
                                        theme::icons(30.0),
                                        pal.on_tertiary_container,
                                    );
                                    ui.add_space(6.0);
                                    ui.allocate_ui_with_layout(
                                        Vec2::new((inner_w - 246.0).max(140.0), 96.0),
                                        Layout::top_down(Align::Min),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.y = 4.0;
                                            tr_label(ui, 
                                                tr_rich("Aucun téléphone connecté")
                                                    .font(theme::bold(21.0))
                                                    .color(pal.on_surface),
                                            );
                                            ui.add(
                                                tr_egui_label(
                                                    tr_rich(
                                                        "Branchez un téléphone en USB, activez le débogage USB dans les options pour développeurs, puis autorisez ce PC sur le téléphone.",
                                                    )
                                                    .font(theme::regular(13.0))
                                                    .color(pal.on_surface_variant),
                                                )
                                                .wrap(),
                                            );
                                        },
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if widgets::pill_button(
                                            ui,
                                            &pal,
                                            Vec2::new(150.0, 46.0),
                                            Some(ic::REFRESH),
                                            "Actualiser",
                                            pal.primary,
                                            pal.on_primary,
                                            true,
                                        )
                                        .clicked()
                                        {
                                            refresh_clicked = true;
                                        }
                                    });
                                });
                            });
                    }
                }

                ui.add_space(22.0);
                tr_label(ui, 
                    tr_rich("Redémarrage")
                        .font(theme::bold(20.0))
                        .color(pal.on_surface),
                );
                tr_label(ui, 
                    tr_rich("Choisissez le mode dans lequel redémarrer le téléphone.")
                        .font(theme::regular(13.0))
                        .color(pal.on_surface_variant),
                );
                ui.add_space(10.0);

                let cell_w = ((w - 14.0) / 2.0).floor().max(160.0);
                for row in reboot_modes.chunks(2) {
                    ui.horizontal(|ui| {
                        for (i, mode) in row.iter().enumerate() {
                            if i > 0 {
                                ui.add_space(6.0);
                            }
                            let (bg, fg) = reboot_colors(*mode, &pal);
                            if widgets::tonal_button(
                                ui,
                                &pal,
                                Vec2::new(cell_w, 104.0),
                                reboot_icon(*mode),
                                mode.label(),
                                mode.description(),
                                bg,
                                fg,
                                can_reboot,
                            )
                            .clicked()
                            {
                                if can_reboot {
                                    reboot_click = Some(*mode);
                                } else {
                                    no_device_click = true;
                                }
                            }
                        }
                    });
                    ui.add_space(6.0);
                }
            });

        if refresh_clicked {
            spawn_refresh(self.tx.clone(), ctx.clone());
        }
        if no_device_click {
            let msg = match selected.as_ref() {
                Some(dev) if dev.is_fastboot() => {
                    "Téléphone en mode Bootloader : le redémarrage ADB n'est pas disponible."
                }
                Some(dev) if dev.is_heimdall() => {
                    "Téléphone en mode Download (Heimdall) : le redémarrage ADB n'est pas disponible."
                }
                Some(dev) if dev.adb_available() => {
                    "Le redémarrage ADB n'est pas disponible dans ce mode."
                }
                _ => "Aucun appareil connecté.",
            };
            self.toast_error(msg);
        }
        if let Some(mode) = reboot_click {
            self.confirm_reboot = Some(mode);
        }
    }

    // ---------------------------------------------------------------- specs UI

    fn ui_specs(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        self.maybe_fetch_spec(ctx, false);
        let online = self.selected_device().map(|d| d.online()).unwrap_or(false);
        let offline_msg = match self.selected_device() {
            Some(d) if d.is_fastboot() => {
                "Téléphone en mode Bootloader (Fastboot) : la fiche technique nécessite Android."
            }
            Some(d) if d.adb_available() => {
                "Téléphone en mode Recovery (ADB actif) : la fiche technique nécessite Android."
            }
            Some(d) if d.is_heimdall() => {
                "Téléphone en mode Download (Heimdall) : la fiche technique nécessite Android."
            }
            _ => "Aucun téléphone connecté : branchez un appareil pour lire sa fiche technique.",
        };
        let dev_label = match self.selected_device() {
            Some(d) if d.online() => format!("{} ({})", d.display_name(), d.serial),
            Some(d) => format!("{} · {}", d.display_name(), d.state_label()),
            None => "Aucun téléphone connecté".to_string(),
        };
        let spec = self.spec.clone();
        let spec_err = self.spec_error.clone();
        let loading = self.spec_loading;
        let mut refresh = false;

        ScrollArea::vertical()
            .id_salt("specs_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let full_w = ui.available_width().max(300.0);
                ui.set_width(full_w);

                // Hero card -------------------------------------------------
                egui::Frame::new()
                    .fill(pal.primary_container)
                    .corner_radius(32.0)
                    .inner_margin(Margin::symmetric(22, 20))
                    .show(ui, |ui| {
                        let inner_w = (full_w - 44.0).max(120.0);
                        ui.set_width(inner_w);
                        ui.horizontal(|ui| {
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                            ui.painter().circle_filled(
                                r.center(),
                                32.0,
                                theme::with_alpha(pal.on_primary_container, 28),
                            );
                            ui.painter().text(
                                r.center(),
                                Align2::CENTER_CENTER,
                                ic::SMART_PHONE,
                                theme::icons(32.0),
                                pal.on_primary_container,
                            );
                            ui.add_space(6.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let brand = spec
                                    .as_ref()
                                    .map(|sp| sp.prop("ro.product.manufacturer"))
                                    .unwrap_or("");
                                let model = spec
                                    .as_ref()
                                    .map(|sp| sp.prop("ro.product.model"))
                                    .unwrap_or("");
                                let title = format!("{brand} {model}").trim().to_string();
                                let title = if title.is_empty() {
                                    dev_label.clone()
                                } else {
                                    title
                                };
                                tr_label(ui, 
                                    tr_rich(title)
                                        .font(theme::bold(24.0))
                                        .color(pal.on_primary_container),
                                );
                                let sub = match &spec {
                                    Some(sp) => format!(
                                        "Nom de code {} · Numéro de série {}",
                                        sp.prop_or("ro.product.device", "—"),
                                        sp.prop_or("ro.serialno", "—")
                                    ),
                                    None => "Fiche technique complète du téléphone".to_string(),
                                };
                                tr_label(ui, 
                                    tr_rich(sub)
                                        .font(theme::regular(13.0))
                                        .color(theme::with_alpha(pal.on_primary_container, 215)),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::pill_button(
                                    ui,
                                    &pal,
                                    Vec2::new(138.0, 42.0),
                                    Some(ic::REFRESH),
                                    "Actualiser",
                                    pal.primary,
                                    pal.on_primary,
                                    online && !loading,
                                )
                                .clicked()
                                {
                                    refresh = true;
                                }
                            });
                        });
                        ui.add_space(12.0);
                        if let Some(sp) = &spec {
                            ui.horizontal_wrapped(|ui| {
                                let bg = theme::with_alpha(pal.on_primary_container, 26);
                                let fg = pal.on_primary_container;
                                widgets::badge(
                                    ui,
                                    bg,
                                    fg,
                                    &format!(
                                        "Android {}",
                                        sp.prop_or("ro.build.version.release", "?")
                                    ),
                                );
                                widgets::badge(
                                    ui,
                                    bg,
                                    fg,
                                    &format!(
                                        "SDK {}",
                                        sp.prop_or("ro.build.version.sdk", "?")
                                    ),
                                );
                                let build = sp.prop("ro.build.display.id");
                                if !build.is_empty() {
                                    widgets::badge(ui, bg, fg, &format!("Build {build}"));
                                }
                                let patch = sp.prop("ro.build.version.security_patch");
                                if !patch.is_empty() {
                                    widgets::badge(
                                        ui,
                                        bg,
                                        fg,
                                        &format!("Sécurité {}", fr_iso_date(patch)),
                                    );
                                }
                                let abi = sp.prop("ro.product.cpu.abi");
                                if !abi.is_empty() {
                                    widgets::badge(ui, bg, fg, abi);
                                }
                                let rom = sp.prop("ro.modversion");
                                if !rom.is_empty() {
                                    widgets::badge(ui, bg, fg, &format!("ROM {rom}"));
                                }
                                let soc = format!(
                                    "{} {}",
                                    sp.prop("ro.soc.manufacturer"),
                                    sp.prop("ro.soc.model")
                                );
                                let soc = soc.trim();
                                if !soc.is_empty() {
                                    widgets::badge(ui, bg, fg, soc);
                                }
                            });
                        } else if loading {
                            ui.horizontal(|ui| {
                                widgets::loading_dots(ui, pal.on_primary_container, 22.0);
                                tr_label(ui, 
                                    tr_rich("Lecture des informations du téléphone…")
                                        .font(theme::regular(13.0))
                                        .color(pal.on_primary_container),
                                );
                            });
                        } else {
                            let msg = if !online {
                                offline_msg
                            } else {
                                "Cliquez sur Actualiser pour lire la fiche technique."
                            };
                            tr_label(ui, 
                                tr_rich(msg)
                                    .font(theme::medium(13.0))
                                    .color(pal.on_primary_container),
                            );
                        }
                    });

                if let Some(err) = &spec_err {
                    ui.add_space(12.0);
                    egui::Frame::new()
                        .fill(pal.error_container)
                        .corner_radius(24.0)
                        .inner_margin(Margin::symmetric(18, 14))
                        .show(ui, |ui| {
                            ui.set_width((full_w - 36.0).max(120.0));
                            tr_label(ui, 
                                tr_rich("Impossible de lire la fiche technique")
                                    .font(theme::medium(15.0))
                                    .color(pal.on_error_container),
                            );
                            ui.add(
                                tr_egui_label(
                                    tr_rich(err)
                                        .font(theme::regular(12.5))
                                        .color(pal.on_error_container),
                                )
                                .wrap(),
                            );
                        });
                }

                if let Some(sp) = &spec {
                    ui.add_space(14.0);
                    let gap = 16.0;
                    let col_w = ((full_w - gap) / 2.0).max(300.0);
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(col_w);

                            // Identité & construction -------------------
                            spec_card(
                                ui,
                                &pal,
                                col_w,
                                ic::PERM_DEVICE_INFORMATION,
                                "Identité & construction",
                                |ui| {
                                    let w = col_w - 36.0;
                                    kv(ui, &pal, w, "Marque", sp.prop_or("ro.product.manufacturer", "—"));
                                    kv(ui, &pal, w, "Modèle", sp.prop_or("ro.product.model", "—"));
                                    kv(ui, &pal, w, "Nom de code", sp.prop_or("ro.product.device", "—"));
                                    kv(ui, &pal, w, "Nom du produit", sp.prop_or("ro.product.name", "—"));
                                    kv(ui, &pal, w, "Numéro de série", sp.prop_or("ro.serialno", "—"));
                                    kv(ui, &pal, w, "Slot actif", sp.prop_or("ro.boot.slot_suffix", "—"));
                                    kv(ui, &pal, w, "Matériel", sp.prop_or("ro.hardware", "—"));
                                    kv(ui, &pal, w, "Plateforme", sp.prop_or("ro.board.platform", "—"));
                                    kv(ui, &pal, w, "Carte", sp.prop_or("ro.product.board", "—"));
                                    kv(ui, &pal, w, "Bootloader", sp.prop_or("ro.bootloader", "—"));
                                    kv(ui, &pal, w, "Baseband", sp.prop_or("gsm.version.baseband", "—"));
                                    kv(ui, &pal, w, "Numéro de build", sp.prop_or("ro.build.id", "—"));
                                    kv(ui, &pal, w, "Build affiché", sp.prop_or("ro.build.display.id", "—"));
                                    kv(ui, &pal, w, "Version incrémentale", sp.prop_or("ro.build.version.incremental", "—"));
                                    kv(ui, &pal, w, "Type de build", &format!("{} ({})", sp.prop_or("ro.build.type", "—"), sp.prop_or("ro.build.tags", "—")));
                                    let build_date = sp.num("ro.build.date.utc").map(|v| phoneinfo::format_date_utc(v as i64)).unwrap_or_default();
                                    kv(ui, &pal, w, "Date de compilation", &build_date);
                                    kv(ui, &pal, w, "Empreinte du build", sp.prop_or("ro.build.fingerprint", "—"));
                                },
                            );
                            ui.add_space(12.0);

                            // Système & sécurité ------------------------
                            spec_card(
                                ui,
                                &pal,
                                col_w,
                                ic::ANDROID,
                                "Système & sécurité",
                                |ui| {
                                    let w = col_w - 36.0;
                                    kv(ui, &pal, w, "Version Android", sp.prop_or("ro.build.version.release", "—"));
                                    kv(ui, &pal, w, "Niveau API (SDK)", sp.prop_or("ro.build.version.sdk", "—"));
                                    kv(ui, &pal, w, "Correctif de sécurité", &fr_iso_date(sp.prop("ro.build.version.security_patch")));
                                    let rom = sp.prop("ro.modversion");
                                    let lineage = sp.prop("ro.lineage.device");
                                    let sw = if !rom.is_empty() && !lineage.is_empty() {
                                        format!("{rom} (LineageOS {lineage})")
                                    } else if !rom.is_empty() {
                                        rom.to_string()
                                    } else {
                                        String::new()
                                    };
                                    kv(ui, &pal, w, "Version logicielle", &sw);
                                    kv(ui, &pal, w, "Noyau", &sp.kernel_release());
                                    kv(ui, &pal, w, "Version du noyau", &sp.kernel_version());
                                    kv(ui, &pal, w, "SELinux", &selinux_label(&sp.selinux));
                                    kv(ui, &pal, w, "Démarrage vérifié", &verified_boot_label(sp.prop("ro.boot.verifiedbootstate")));
                                    kv(ui, &pal, w, "Bootloader", &if sp.prop("ro.boot.flash.locked") == "1" { "Verrouillé".to_string() } else if sp.prop("ro.boot.flash.locked") == "0" { "Déverrouillé".to_string() } else { String::new() });
                                    kv(ui, &pal, w, "Débogueur (debuggable)", &if sp.prop("ro.debuggable") == "1" { "Oui".to_string() } else if sp.prop("ro.debuggable") == "0" { "Non".to_string() } else { String::new() });
                                    kv(ui, &pal, w, "Langue", &sp.net.locale);
                                    kv(ui, &pal, w, "Fuseau horaire", &sp.net.timezone);
                                    kv(ui, &pal, w, "Temps de fonctionnement", &phoneinfo::format_uptime(sp.uptime_s));
                                    kv(ui, &pal, w, "Caractéristiques", sp.prop_or("ro.build.characteristics", "—"));
                                },
                            );
                            ui.add_space(12.0);

                            // Écran --------------------------------------
                            spec_card(ui, &pal, col_w, ic::ASPECT_RATIO, "Écran", |ui| {
                                let w = col_w - 36.0;
                                let sc = &sp.screen;
                                let res = if sc.width > 0 && sc.height > 0 {
                                    format!("{} × {} px", sc.width, sc.height)
                                } else {
                                    String::new()
                                };
                                kv(ui, &pal, w, "Définition", &res);
                                kv(ui, &pal, w, "Format d'image", &phoneinfo::closure_card_ratio(sc.width, sc.height));
                                kv(ui, &pal, w, "Densité", &sc.density.map(|d| format!("{d} ppp")).unwrap_or_default());
                                let dpi = match (sc.xdpi, sc.ydpi) {
                                    (Some(x), Some(y)) => format!("{} × {} ppp", fr_num(x, 1), fr_num(y, 1)),
                                    _ => String::new(),
                                };
                                kv(ui, &pal, w, "DPI (X × Y)", &dpi);
                                let rates = if sc.refresh_rates.is_empty() {
                                    String::new()
                                } else {
                                    let list = sc.refresh_rates.iter().map(|r| fr_num(*r, 0)).collect::<Vec<_>>().join(" / ");
                                    match sc.refresh_current {
                                        Some(cur) => format!("{list} Hz (actuel : {} Hz)", fr_num(cur, 0)),
                                        None => format!("{list} Hz"),
                                    }
                                };
                                kv(ui, &pal, w, "Rafraîchissement", &rates);
                                let hdr_types: Vec<&str> = sc.hdr_types.iter().filter_map(|t| { let l = phoneinfo::hdr_label(*t); if l.is_empty() { None } else { Some(l) } }).collect();
                                let hdr = if hdr_types.is_empty() {
                                    "SDR".to_string()
                                } else {
                                    format!("{} ({} types HDR)", hdr_types.join(", "), sc.hdr_types.len())
                                };
                                kv(ui, &pal, w, "HDR", &hdr);
                                kv(ui, &pal, w, "Luminosité maximale", &sc.max_luminance.map(|l| format!("{} nits", fr_num(l, 0))).unwrap_or_default());
                                kv(ui, &pal, w, "Coins arrondis", &sc.corner_radius.map(|r| format!("Rayon de {r} px")).unwrap_or_default());
                                let cutout = match sc.cutout_top {
                                    Some(t) => format!("Découpe en haut ({t} px)"),
                                    None => "Aucune".to_string(),
                                };
                                kv(ui, &pal, w, "Encoche", &cutout);
                                let modes = sc.color_modes.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(", ");
                                kv(ui, &pal, w, "Modes de couleur", &modes);
                                let bright = sc.brightness.map(|b| format!("{b} / 255 (≈ {} %)", ((b as f32 / 255.0) * 100.0).round() as u32)).unwrap_or_default();
                                kv(ui, &pal, w, "Luminosité actuelle", &bright);
                                kv(ui, &pal, w, "Extinction de l'écran", &sc.timeout_ms.map(fmt_timeout).unwrap_or_default());
                            });
                            ui.add_space(12.0);

                            // Batterie -----------------------------------
                            spec_card(ui, &pal, col_w, ic::BATTERY_FULL, "Batterie", |ui| {
                                let w = col_w - 36.0;
                                let b = &sp.battery;
                                kv(ui, &pal, w, "Niveau", &b.level.map(|l| format!("{l} %")).unwrap_or_default());
                                kv(ui, &pal, w, "Statut", b.status_label());
                                kv(ui, &pal, w, "Alimentation", &b.power_source());
                                kv(ui, &pal, w, "Santé", b.health_label());
                                kv(ui, &pal, w, "Présente", if b.present { "Oui" } else { "Non" });
                                kv(ui, &pal, w, "Température", &b.temperature_c.map(|t| format!("{} °C", fr_num(t, 1))).unwrap_or_default());
                                kv(ui, &pal, w, "Tension", &b.voltage_mv.map(|v| format!("{} V ({} mV)", fr_num(v as f32 / 1000.0, 2), v)).unwrap_or_default());
                                kv(ui, &pal, w, "Technologie", &b.technology);
                                kv(ui, &pal, w, "Capacité de conception", &b.design_capacity_uah.map(|v| format!("{} mAh", v / 1000)).unwrap_or_default());
                                let maxcap = b.max_capacity_uah.map(|v| {
                                    let mut s = format!("{} mAh", v / 1000);
                                    if let Some(d) = b.design_capacity_uah {
                                        if d > 0 {
                                            s.push_str(&format!(" ({} % de la conception)", (v * 100 / d).min(999)));
                                        }
                                    }
                                    s
                                }).unwrap_or_default();
                                kv(ui, &pal, w, "Capacité max actuelle", &maxcap);
                                kv(ui, &pal, w, "Compteur de charge", &b.charge_counter_uah.map(|v| format!("{} mAh", v / 1000)).unwrap_or_default());
                                kv(ui, &pal, w, "Courant max de charge", &b.max_charging_current_ua.map(|v| format!("{} mA", v / 1000)).unwrap_or_default());
                                kv(ui, &pal, w, "Tension max de charge", &b.max_charging_voltage_uv.map(|v| format!("{} V", fr_num(v as f32 / 1_000_000.0, 2))).unwrap_or_default());
                            });
                        });

                        ui.add_space(gap - 8.0);

                        ui.vertical(|ui| {
                            ui.set_width(col_w);

                            // Processeur, GPU & mémoire ------------------
                            spec_card(ui, &pal, col_w, ic::MEMORY, "Processeur, GPU & mémoire", |ui| {
                                let w = col_w - 36.0;
                                let soc = format!("{} {}", sp.prop("ro.soc.manufacturer"), sp.prop("ro.soc.model")).trim().to_string();
                                kv(ui, &pal, w, "SoC", &soc);
                                kv(ui, &pal, w, "Cœurs", &if sp.cpu_cores > 0 { format!("{} cœurs", sp.cpu_cores) } else { String::new() });
                                if let Some(max) = sp.cpu_max_khz.last() {
                                    kv(ui, &pal, w, "Fréquence maximale", &format!("{} GHz", fr_num(*max as f32 / 1_000_000.0, 2)));
                                }
                                let paliers = sp.cpu_max_khz.iter().map(|k| fr_num(*k as f32 / 1_000_000.0, 2)).collect::<Vec<_>>().join(" / ");
                                kv(ui, &pal, w, "Paliers CPU", &if paliers.is_empty() { String::new() } else { format!("{paliers} GHz") });
                                let abi = sp.prop("ro.product.cpu.abi");
                                let arch = if abi.is_empty() { String::new() } else if abi.contains("64") { format!("64 bits · {abi}") } else { format!("32 bits · {abi}") };
                                kv(ui, &pal, w, "Architecture", &arch);
                                kv(ui, &pal, w, "ABIs prises en charge", &sp.prop("ro.product.cpu.abilist").replace(',', ", "));
                                let gpu = format!("{} {}", sp.gpu_vendor, sp.gpu_renderer).trim().to_string();
                                kv(ui, &pal, w, "GPU", &gpu);
                                let (gles, driver) = split_gles(&sp.gles_version);
                                kv(ui, &pal, w, "OpenGL ES", &gles);
                                kv(ui, &pal, w, "Pilote graphique", &driver);
                                kv(ui, &pal, w, "RAM totale", &fmt_ram(sp.mem_total_kb));
                                kv(ui, &pal, w, "RAM disponible", &fmt_ram(sp.mem_avail_kb));
                            });
                            ui.add_space(12.0);

                            // Stockage -----------------------------------
                            if let Some(st) = &sp.storage {
                                spec_card(ui, &pal, col_w, ic::STORAGE, "Stockage interne", |ui| {
                                    let w = col_w - 36.0;
                                    kv(ui, &pal, w, "Espace total", &format_size(st.total_kb * 1024));
                                    let pct = if st.total_kb > 0 { st.used_kb * 100 / st.total_kb } else { 0 };
                                    kv(ui, &pal, w, "Utilisé", &format!("{} ({} %)", format_size(st.used_kb * 1024), pct));
                                    kv(ui, &pal, w, "Disponible", &format_size(st.avail_kb * 1024));
                                });
                                ui.add_space(12.0);
                            }

                            // Caméras ------------------------------------
                            spec_card(ui, &pal, col_w, ic::PHOTO_CAMERA, &format!("Caméras ({})", sp.cameras.len()), |ui| {
                                let w = col_w - 36.0;
                                for c in &sp.cameras {
                                    let side = if c.front { "Avant" } else { "Arrière" };
                                    let label = format!("{side} (id {})", c.ids.join(", "));
                                    let mut parts: Vec<String> = Vec::new();
                                    parts.push(format!("{} Mpx", fr_num(c.megapixels, 1)));
                                    parts.push(format!("capteur {} × {} px", c.pixels.0, c.pixels.1));
                                    if let Some(a) = c.aperture {
                                        parts.push(format!("f/{}", fr_num(a, 2)));
                                    }
                                    if let Some(f) = c.focal_mm {
                                        parts.push(format!("{} mm", fr_num(f, 2)));
                                    }
                                    if let Some((pw, ph)) = c.physical_mm {
                                        parts.push(format!("format {} × {} mm", fr_num(pw, 1), fr_num(ph, 1)));
                                    }
                                    parts.push(if c.flash { "Flash" } else { "Sans flash" }.to_string());
                                    if let Some(l) = c.level {
                                        parts.push(format!("niveau API {l} ({})", cam_level_label(l)));
                                    }
                                    kv(ui, &pal, w, &label, &parts.join(" · "));
                                }
                                if sp.cameras.is_empty() {
                                    tr_label(ui, tr_rich("Aucune caméra détectée.").font(theme::regular(12.5)).color(pal.on_surface_variant));
                                }
                            });
                            ui.add_space(12.0);

                            // Capteurs -----------------------------------
                            spec_card(ui, &pal, col_w, ic::SENSORS, &format!("Capteurs ({})", sp.sensors.len()), |ui| {
                                let w = col_w - 36.0;
                                for s in &sp.sensors {
                                    let mut val = s.name.clone();
                                    if !s.vendor.is_empty() {
                                        if !val.is_empty() {
                                            val.push_str(" · ");
                                        }
                                        val.push_str(&s.vendor);
                                    }
                                    kv(ui, &pal, w, &s.kind, &val);
                                }
                                if sp.sensors.is_empty() {
                                    tr_label(ui, tr_rich("Aucun capteur détecté.").font(theme::regular(12.5)).color(pal.on_surface_variant));
                                }
                            });
                            ui.add_space(12.0);

                            // Connectivité & réseaux ---------------------
                            spec_card(ui, &pal, col_w, ic::WIFI, "Connectivité & réseaux", |ui| {
                                let w = col_w - 36.0;
                                let n = &sp.net;
                                let wifi_ip: Vec<String> = n.addrs.iter().filter(|(i, _)| i.starts_with("wlan") || i.starts_with("p2p")).map(|(_, ip)| ip.clone()).collect();
                                let wifi = if n.wifi_on {
                                    if wifi_ip.is_empty() { "Activé".to_string() } else { format!("Activé ({})", wifi_ip.join(", ")) }
                                } else {
                                    "Éteint".to_string()
                                };
                                kv(ui, &pal, w, "Wi-Fi", &wifi);
                                let mob_ip: Vec<String> = n.addrs.iter().filter(|(i, _)| i.starts_with("rmnet") || i.starts_with("ccmni") || i.starts_with("wwan")).map(|(i, ip)| format!("{i} · {ip}")).collect();
                                let op = phoneinfo::first_token(&n.operator);
                                let sop = phoneinfo::first_token(&n.sim_operator);
                                let op_label = if !op.is_empty() { op } else { sop.clone() };
                                let mut mobile = String::new();
                                if !op_label.is_empty() {
                                    mobile.push_str(&op_label);
                                    mobile.push_str(" · ");
                                }
                                mobile.push_str(&phoneinfo::network_type_label(&n.network_type));
                                if !mob_ip.is_empty() {
                                    mobile.push_str(&format!(" ({})", mob_ip.join(", ")));
                                }
                                kv(ui, &pal, w, "Données mobiles", &mobile);
                                kv(ui, &pal, w, "Opérateur SIM", &sop);
                                kv(ui, &pal, w, "État de la SIM", &sim_state_label(&n.sim_state));
                                kv(ui, &pal, w, "Bluetooth", if n.bluetooth_on { "Activé" } else { "Désactivé" });
                                kv(ui, &pal, w, "Mode avion", if n.airplane_on { "Oui" } else { "Non" });
                                kv(ui, &pal, w, "NFC", if sp.has_feature("android.hardware.nfc") { "Présent" } else { "Absent" });
                                kv(ui, &pal, w, "GPS", if sp.has_feature("android.hardware.location.gps") { "Présent" } else { "Absent" });
                                kv(ui, &pal, w, "Wi-Fi Direct", if sp.has_feature("android.hardware.wifi.direct") { "Présent" } else { "Absent" });
                                kv(ui, &pal, w, "Wi-Fi Aware", if sp.has_feature("android.hardware.wifi.aware") { "Présent" } else { "Absent" });
                                kv(ui, &pal, w, "Wi-Fi RTT", if sp.has_feature("android.hardware.wifi.rtt") { "Présent" } else { "Absent" });
                                kv(ui, &pal, w, "USB hôte (OTG)", if sp.has_feature("android.hardware.usb.host") { "Présent" } else { "Absent" });
                                kv(ui, &pal, w, "Infrarouge", if sp.has_feature("android.hardware.consumerir") { "Présent" } else { "Absent" });
                            });
                        });
                    });

                    // Fonctionnalités déclarées (pleine largeur) ----
                    ui.add_space(12.0);
                    spec_card(
                        ui,
                        &pal,
                        full_w,
                        ic::DEVELOPER_BOARD,
                        &format!("Fonctionnalités déclarées ({})", sp.features.len()),
                        |ui| {
                            let hw: Vec<&String> = sp
                                .features
                                .iter()
                                .filter(|f| f.starts_with("android.hardware."))
                                .collect();
                            let sw: Vec<&String> = sp
                                .features
                                .iter()
                                .filter(|f| f.starts_with("android.software."))
                                .collect();
                            let other: Vec<&String> = sp
                                .features
                                .iter()
                                .filter(|f| {
                                    !f.starts_with("android.hardware.")
                                        && !f.starts_with("android.software.")
                                })
                                .collect();
                            tr_label(ui, 
                                tr_rich(format!("MATÉRIEL ({})", hw.len()))
                                    .font(theme::medium(11.5))
                                    .color(pal.on_surface_variant),
                            );
                            ui.add_space(2.0);
                            ui.horizontal_wrapped(|ui| {
                                for f in &hw {
                                    widgets::badge(
                                        ui,
                                        pal.surface_container_highest,
                                        pal.on_surface,
                                        &phoneinfo::feature_label(f),
                                    );
                                }
                            });
                            if !sw.is_empty() || !other.is_empty() {
                                ui.add_space(6.0);
                                tr_label(ui, 
                                    tr_rich(format!("LOGICIEL ({})", sw.len() + other.len()))
                                        .font(theme::medium(11.5))
                                        .color(pal.on_surface_variant),
                                );
                                ui.add_space(2.0);
                                let mut parts: Vec<&str> = Vec::new();
                                for f in &sw {
                                    parts.push(f.strip_prefix("android.software.").unwrap_or(f));
                                }
                                for f in &other {
                                    parts.push(f.as_str());
                                }
                                let text = parts.join(" · ");
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(text)
                                            .font(theme::regular(12.0))
                                            .color(pal.on_surface_variant),
                                    )
                                    .wrap(),
                                );
                            }
                        },
                    );

                    // Toutes les propriétés système -----------------
                    ui.add_space(12.0);
                    egui::Frame::new()
                        .fill(pal.surface_container_low)
                        .corner_radius(28.0)
                        .inner_margin(Margin::symmetric(18, 12))
                        .show(ui, |ui| {
                            let w = (full_w - 36.0).max(120.0);
                            ui.set_width(w);
                            let chev = if self.spec_props_open {
                                ic::EXPAND_LESS
                            } else {
                                ic::EXPAND_MORE
                            };
                            let sub = format!(
                                "{} propriétés getprop · {}",
                                sp.props.len(),
                                if self.spec_props_open {
                                    "cliquez pour réduire"
                                } else {
                                    "cliquez pour tout afficher"
                                }
                            );
                            if widgets::list_row(
                                ui,
                                &pal,
                                w,
                                52.0,
                                ic::DATA_OBJECT,
                                "Toutes les propriétés système",
                                &sub,
                                Some((chev, pal.on_surface_variant)),
                                false,
                            )
                            .clicked()
                            {
                                self.spec_props_open = !self.spec_props_open;
                            }
                            if self.spec_props_open {
                                ui.add_space(6.0);
                                egui::Frame::new()
                                    .fill(pal.surface_container_highest)
                                    .corner_radius(16.0)
                                    .inner_margin(Margin::symmetric(12, 3))
                                    .show(ui, |ui| {
                                        ui.set_width((w - 24.0).max(80.0));
                                        ui.horizontal(|ui| {
                                            tr_label(ui, 
                                                tr_rich(ic::SEARCH)
                                                    .font(theme::icons(18.0))
                                                    .color(pal.on_surface_variant),
                                            );
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.spec_prop_query)
                                                    .font(theme::regular(13.0))
                                                    .frame(egui::Frame::NONE)
                                                    .desired_width((ui.available_width() - 8.0).max(80.0))
                                                    .hint_text(
                                                        tr_rich("Filtrer les propriétés…")
                                                            .font(theme::regular(13.0))
                                                            .color(theme::with_alpha(pal.on_surface_variant, 170)),
                                                    )
                                                    .text_color(pal.on_surface)
                                                    .margin(Margin::symmetric(4, 7)),
                                            );
                                        });
                                    });
                                ui.add_space(6.0);
                                let q = self.spec_prop_query.trim().to_lowercase();
                                let filtered: Vec<&(String, String)> = sp
                                    .props
                                    .iter()
                                    .filter(|(k, v)| {
                                        q.is_empty()
                                            || k.to_lowercase().contains(&q)
                                            || v.to_lowercase().contains(&q)
                                    })
                                    .collect();
                                tr_label(ui, 
                                    tr_rich(format!(
                                        "{} propriété(s) affichée(s) sur {}",
                                        filtered.len(),
                                        sp.props.len()
                                    ))
                                    .font(theme::regular(11.5))
                                    .color(pal.on_surface_variant),
                                );
                                ScrollArea::vertical()
                                    .id_salt("specs_props")
                                    .max_height(430.0)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.set_width((w - 10.0).max(80.0));
                                        for (k, v) in filtered {
                                            let line = if v.is_empty() {
                                                k.clone()
                                            } else {
                                                format!("{k} = {v}")
                                            };
                                            ui.add(
                                                tr_egui_label(
                                                    tr_rich(line)
                                                        .font(mono(11.5))
                                                        .color(pal.on_surface_variant),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    });
                            }
                        });
                }
            });

        if refresh {
            self.maybe_fetch_spec(ctx, true);
        }
    }

    // --------------------------------------------------------------- mirror UI

    fn ui_mirror(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        let avail_w = ui.available_width();
        let avail_h = ui.available_height();
        let online = self.selected_device().map(|d| d.online()).unwrap_or(false);
        let offline_msg = match self.selected_device() {
            Some(d) if d.is_fastboot() => {
                "Téléphone en mode Bootloader (Fastboot) : le miroir nécessite Android."
            }
            Some(d) if d.adb_available() => {
                "Téléphone en mode Recovery (ADB actif) : le miroir nécessite Android."
            }
            Some(d) if d.is_heimdall() => {
                "Téléphone en mode Download (Heimdall) : le miroir nécessite Android."
            }
            _ => "Aucun téléphone connecté : branchez un appareil pour lancer le miroir.",
        };
        let device_label = match self.selected_device() {
            Some(d) if d.online() => format!("{} ({})", d.display_name(), d.serial),
            Some(d) => format!("{} · {}", d.display_name(), d.state_label()),
            None => "Aucun téléphone connecté".to_string(),
        };
        let running = self.scrcpy_child.is_some();
        let installed = self.scrcpy_version.is_some();
        let gap = 18.0;
        let left_w = ((avail_w - gap) * 0.56).max(380.0);
        let right_w = (avail_w - gap - left_w).max(320.0);

        let mut start = false;
        let mut stop = false;
        let mut recheck = false;

        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(left_w);
                    let inner_w = left_w - 36.0;

                    // Main card ---------------------------------------------
                    egui::Frame::new()
                        .fill(pal.primary_container)
                        .corner_radius(32.0)
                        .inner_margin(Margin::symmetric(22, 20))
                        .show(ui, |ui| {
                            ui.set_width((inner_w - 8.0).max(120.0));
                            ui.horizontal(|ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                                ui.painter().circle_filled(
                                    r.center(),
                                    32.0,
                                    theme::with_alpha(pal.on_primary_container, 28),
                                );
                                ui.painter().text(
                                    r.center(),
                                    Align2::CENTER_CENTER,
                                    ic::CAST_CONNECTED,
                                    theme::icons(32.0),
                                    pal.on_primary_container,
                                );
                                ui.add_space(6.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    tr_label(ui, 
                                        tr_rich("Miroir d'écran scrcpy")
                                            .font(theme::bold(21.0))
                                            .color(pal.on_primary_container),
                                    );
                                    ui.add(
                                        tr_egui_label(
                                            tr_rich(
                                                "Affichez l'écran du téléphone dans une fenêtre sur le PC et contrôlez-le à la souris et au clavier.",
                                            )
                                            .font(theme::regular(13.0))
                                            .color(theme::with_alpha(
                                                pal.on_primary_container,
                                                215,
                                            )),
                                        )
                                        .wrap(),
                                    );
                                });
                            });
                            ui.add_space(14.0);
                            ui.horizontal(|ui| {
                                widgets::badge(
                                    ui,
                                    theme::with_alpha(pal.on_primary_container, 26),
                                    pal.on_primary_container,
                                    &device_label,
                                );
                                match &self.scrcpy_version {
                                    Some(v) => widgets::badge(
                                        ui,
                                        theme::with_alpha(pal.on_primary_container, 26),
                                        pal.on_primary_container,
                                        v,
                                    ),
                                    None => widgets::badge(
                                        ui,
                                        pal.error_container,
                                        pal.on_error_container,
                                        "scrcpy introuvable",
                                    ),
                                }
                                if widgets::icon_button(
                                    ui,
                                    &pal,
                                    ic::REFRESH,
                                    30.0,
                                    theme::with_alpha(pal.on_primary_container, 22),
                                    pal.on_primary_container,
                                    theme::with_alpha(pal.on_primary_container, 40),
                                    "Vérifier à nouveau scrcpy",
                                )
                                .clicked()
                                {
                                    recheck = true;
                                }
                            });
                            ui.add_space(14.0);

                            if running {
                                if widgets::pill_button(
                                    ui,
                                    &pal,
                                    Vec2::new((inner_w - 8.0).max(120.0), 54.0),
                                    Some(ic::STOP_CIRCLE),
                                    "Arrêter le miroir",
                                    pal.error,
                                    pal.on_error,
                                    true,
                                )
                                .clicked()
                                {
                                    stop = true;
                                }
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    widgets::loading_dots(ui, pal.on_primary_container, 22.0);
                                    tr_label(ui, 
                                        tr_rich("Miroir en cours dans une fenêtre séparée…")
                                            .font(theme::regular(13.0))
                                            .color(pal.on_primary_container),
                                    );
                                });
                            } else {
                                let enabled = installed && online;
                                if widgets::pill_button(
                                    ui,
                                    &pal,
                                    Vec2::new((inner_w - 8.0).max(120.0), 54.0),
                                    Some(ic::PLAY_ARROW),
                                    "Lancer le miroir",
                                    pal.primary,
                                    pal.on_primary,
                                    enabled,
                                )
                                .clicked()
                                {
                                    start = true;
                                }
                            }

                            if !installed {
                                ui.add_space(10.0);
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(
                                            "scrcpy n'est pas installé sur ce PC. Installez le paquet « scrcpy » de votre distribution (ex. sudo pacman -S scrcpy, sudo apt install scrcpy, sudo dnf install scrcpy), puis cliquez sur vérifier.",
                                        )
                                        .font(theme::regular(12.5))
                                        .color(pal.on_primary_container),
                                    )
                                    .wrap(),
                                );
                            } else if !online && !running {
                                ui.add_space(10.0);
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(
                                            offline_msg,
                                        )
                                        .font(theme::medium(12.5))
                                        .color(pal.error),
                                    )
                                    .wrap(),
                                );
                            }
                        });

                    ui.add_space(12.0);
                    // Tips card -----------------------------------------------
                    egui::Frame::new()
                        .fill(pal.surface_container_low)
                        .corner_radius(28.0)
                        .inner_margin(Margin::symmetric(18, 16))
                        .show(ui, |ui| {
                            ui.set_width(inner_w);
                            tr_label(ui, 
                                tr_rich("Commandes et astuces")
                                    .font(theme::medium(17.0))
                                    .color(pal.on_surface),
                            );
                            ui.add_space(4.0);
                            for line in [
                                "Souris : cliquez et faites glisser directement dans la fenêtre du miroir.",
                                "Clavier : tapez directement ; Alt+← et Alt+→ pour Retour et Accueil.",
                                "Ctrl+Shift+V : coller le texte du PC dans le téléphone.",
                                "Fermer la fenêtre du miroir arrête scrcpy.",
                            ] {
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(format!("•  {line}"))
                                            .font(theme::regular(12.5))
                                            .color(pal.on_surface_variant),
                                    )
                                    .wrap(),
                                );
                            }
                        });

                    if !self.scrcpy_log.is_empty() {
                        ui.add_space(12.0);
                        egui::Frame::new()
                            .fill(pal.surface_container_low)
                            .corner_radius(28.0)
                            .inner_margin(Margin::symmetric(18, 16))
                            .show(ui, |ui| {
                                ui.set_width(inner_w);
                                tr_label(ui, 
                                    tr_rich("Journal scrcpy")
                                        .font(theme::medium(17.0))
                                        .color(pal.on_surface),
                                );
                                ui.add_space(4.0);
                                ScrollArea::vertical()
                                    .id_salt("scrcpy_log")
                                    .max_height(180.0)
                                    .auto_shrink([false, false])
                                    .stick_to_bottom(true)
                                    .show(ui, |ui| {
                                        ui.set_width(inner_w - 10.0);
                                        let text = self.scrcpy_log.join("\n");
                                        ui.add(
                                            tr_egui_label(
                                                tr_rich(text)
                                                    .font(mono(11.5))
                                                    .color(pal.on_surface_variant),
                                            )
                                            .wrap(),
                                        );
                                    });
                            });
                    }
                },
            );

            ui.add_space(gap - 8.0);

            // Options column -----------------------------------------------
            ui.allocate_ui_with_layout(
                Vec2::new(right_w, avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(right_w);
                    ScrollArea::vertical()
                        .id_salt("mirror_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let panel_w = right_w - 6.0;
                            ui.set_width(panel_w);
                            let inner_w = panel_w - 36.0;
                            egui::Frame::new()
                                .fill(pal.surface_container_low)
                                .corner_radius(28.0)
                                .inner_margin(Margin::symmetric(18, 16))
                                .show(ui, |ui| {
                                    ui.set_width(inner_w);
                                    tr_label(ui, 
                                        tr_rich("Options du miroir")
                                            .font(theme::medium(18.0))
                                            .color(pal.on_surface),
                                    );
                                    ui.add_space(4.0);
                                    widgets::switch_row(
                                        ui,
                                        &pal,
                                        inner_w,
                                        "Écran du téléphone éteint",
                                        "Le téléphone reste allumé, mais son écran s'éteint",
                                        &mut self.scrcpy_turn_off,
                                    );
                                    widgets::switch_row(
                                        ui,
                                        &pal,
                                        inner_w,
                                        "Toujours au-dessus",
                                        "La fenêtre du miroir reste devant les autres fenêtres",
                                        &mut self.scrcpy_on_top,
                                    );
                                    widgets::switch_row(
                                        ui,
                                        &pal,
                                        inner_w,
                                        "Sans son",
                                        "N'envoie pas le son du téléphone vers le PC",
                                        &mut self.scrcpy_no_audio,
                                    );
                                    ui.add_space(6.0);
                                    tr_label(ui, 
                                        tr_rich("RÉSOLUTION MAXIMALE")
                                            .font(theme::medium(11.0))
                                            .color(pal.on_surface_variant),
                                    );
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| {
                                        for (val, label) in [
                                            (0u32, "Natif"),
                                            (1080, "1080p"),
                                            (720, "720p"),
                                            (480, "480p"),
                                        ] {
                                            let active = self.scrcpy_max_size == val;
                                            let (bg, fg) = if active {
                                                (pal.primary, pal.on_primary)
                                            } else {
                                                (pal.surface_container_highest, pal.on_surface)
                                            };
                                            if widgets::chip(ui, bg, fg, label, false).clicked() {
                                                self.scrcpy_max_size = val;
                                            }
                                        }
                                    });
                                    ui.add_space(8.0);
                                    ui.add(
                                        tr_egui_label(
                                            tr_rich(
                                                "La résolution est limitée pour réduire la latence. Les options sont appliquées au prochain lancement du miroir.",
                                            )
                                            .font(theme::regular(12.0))
                                            .color(pal.on_surface_variant),
                                        )
                                        .wrap(),
                                    );
                                });
                        });
                },
            );
        });

        if recheck {
            self.scrcpy_version = adb::scrcpy_version();
            if self.scrcpy_version.is_some() {
                self.toast("scrcpy détecté.");
            } else {
                self.toast_error("scrcpy est toujours introuvable.");
            }
        }
        if stop {
            self.stop_scrcpy();
        } else if start {
            self.start_scrcpy(ctx);
        }
    }

    // ---------------------------------------------------------------- apps UI

    fn ui_apps(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        self.maybe_fetch_apps(ctx);
        let pal = self.pal.clone();
        let online = self.selected_device().map(|d| d.online()).unwrap_or(false);
        let not_online_list = match self.selected_device() {
            Some(d) if d.is_fastboot() => {
                "Téléphone en mode Bootloader (Fastboot) : les applications ne sont accessibles qu'une fois Android démarré."
            }
            Some(d) if d.adb_available() => {
                "Téléphone en mode Recovery (ADB actif) : les applications ne sont accessibles qu'une fois Android démarré."
            }
            Some(d) if d.is_heimdall() => {
                "Téléphone en mode Download (Heimdall) : les applications ne sont accessibles qu'une fois Android démarré."
            }
            _ => "Aucun appareil connecté. Branchez un téléphone pour gérer ses applications.",
        };
        let not_online_actions = match self.selected_device() {
            Some(d) if d.is_fastboot() => "Téléphone en mode Bootloader : actions indisponibles.",
            Some(d) if d.adb_available() => {
                "Téléphone en mode Recovery : actions indisponibles tant qu'Android n'est pas démarré."
            }
            Some(d) if d.is_heimdall() => {
                "Téléphone en mode Download (Heimdall) : actions indisponibles tant qu'Android n'est pas démarré."
            }
            _ => "Aucun appareil connecté : actions indisponibles.",
        };
        let avail_w = ui.available_width();
        let avail_h = ui.available_height();
        let gap = 18.0;
        let left_w = ((avail_w - gap) * 0.54).max(380.0);
        let right_w = (avail_w - gap - left_w).max(320.0);

        let mut query = self.app_query.clone();
        let mut filter = self.app_filter;
        let mut refresh = false;
        let mut select_pkg: Option<String> = None;
        let mut trigger: Option<AppAction> = None;
        let mut ask_confirm: Option<(AppAction, String)> = None;
        let mut meta_reqs: Vec<(String, String)> = Vec::new();

        ui.horizontal_top(|ui| {
            // ---------------------------------------------------- left column
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    let inner_w = left_w - 36.0;
                    egui::Frame::new()
                        .fill(pal.surface_container_low)
                        .corner_radius(28.0)
                        .inner_margin(Margin::symmetric(18, 16))
                        .show(ui, |ui| {
                            ui.set_width(inner_w);
                            ui.set_min_height((avail_h - 32.0).max(120.0));
                            let list_h = (avail_h - 143.0).max(170.0);
                            let q_now = query.trim().to_lowercase();
                            let matches_q = |a: &AppInfo, q: &str| -> bool {
                                if q.is_empty() {
                                    return true;
                                }
                                if a.package.to_lowercase().contains(q) {
                                    return true;
                                }
                                self.app_meta
                                    .get(&a.package)
                                    .map(|m| m.label.to_lowercase().contains(q))
                                    .unwrap_or(false)
                            };
                            let count_for = |f: AppFilter| -> usize {
                                self.apps
                                    .iter()
                                    .filter(|a| {
                                        let ok_f = match f {
                                            AppFilter::User => !a.system,
                                            AppFilter::System => a.system,
                                            AppFilter::All => true,
                                        };
                                        ok_f && matches_q(a, &q_now)
                                    })
                                    .count()
                            };

                            ui.horizontal(|ui| {
                                tr_label(ui, 
                                    tr_rich("Applications")
                                        .font(theme::medium(18.0))
                                        .color(pal.on_surface),
                                );
                                ui.add_space(2.0);
                                widgets::badge(
                                    ui,
                                    pal.surface_container_highest,
                                    pal.on_surface_variant,
                                    &count_for(filter).to_string(),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if widgets::icon_button(
                                        ui,
                                        &pal,
                                        ic::REFRESH,
                                        34.0,
                                        Color32::TRANSPARENT,
                                        pal.on_surface_variant,
                                        pal.surface_container_high,
                                        "Actualiser la liste des applications",
                                    )
                                    .clicked()
                                    {
                                        refresh = true;
                                    }
                                });
                            });
                            ui.add_space(2.0);

                            // Search field
                            let row_w = ui.available_width();
                            egui::Frame::new()
                                .fill(pal.surface_container_highest)
                                .corner_radius(24.0)
                                .inner_margin(Margin {
                                    left: 16,
                                    right: 8,
                                    top: 4,
                                    bottom: 4,
                                })
                                .show(ui, |ui| {
                                    ui.set_width((row_w - 24.0).max(80.0));
                                    ui.horizontal(|ui| {
                                        tr_label(ui, 
                                            tr_rich(ic::SEARCH)
                                                .font(theme::icons(19.0))
                                                .color(pal.on_surface_variant),
                                        );
                                        let field_w = (ui.available_width() - 40.0).max(60.0);
                                        ui.add(
                                            egui::TextEdit::singleline(&mut query)
                                                .font(theme::regular(14.0))
                                                .frame(egui::Frame::NONE)
                                                .desired_width(field_w)
                                                .hint_text(
                                                    tr_rich("Rechercher une application…")
                                                        .font(theme::regular(14.0))
                                                        .color(theme::with_alpha(
                                                            pal.on_surface_variant,
                                                            170,
                                                        )),
                                                )
                                                .text_color(pal.on_surface)
                                                .margin(Margin::symmetric(4, 8)),
                                        );
                                        if !query.is_empty()
                                            && widgets::icon_button(
                                                ui,
                                                &pal,
                                                ic::CLOSE,
                                                28.0,
                                                Color32::TRANSPARENT,
                                                pal.on_surface_variant,
                                                pal.surface_container_high,
                                                "Effacer la recherche",
                                            )
                                            .clicked()
                                        {
                                            query.clear();
                                        }
                                    });
                                });

                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                for (f, label) in [
                                    (
                                        AppFilter::User,
                                        format!("Utilisateur ({})", count_for(AppFilter::User)),
                                    ),
                                    (
                                        AppFilter::System,
                                        format!("Système ({})", count_for(AppFilter::System)),
                                    ),
                                    (
                                        AppFilter::All,
                                        format!("Tout ({})", count_for(AppFilter::All)),
                                    ),
                                ] {
                                    let active = filter == f;
                                    let (bg, fg) = if active {
                                        (pal.primary, pal.on_primary)
                                    } else {
                                        (pal.surface_container_highest, pal.on_surface)
                                    };
                                    if widgets::chip(ui, bg, fg, &label, false).clicked() {
                                        filter = f;
                                    }
                                }
                            });
                            ui.add_space(4.0);

                            // List
                            let q = query.trim().to_lowercase();
                            let visible: Vec<usize> = self
                                .apps
                                .iter()
                                .enumerate()
                                .filter(|(_, a)| {
                                    let ok_f = match filter {
                                        AppFilter::User => !a.system,
                                        AppFilter::System => a.system,
                                        AppFilter::All => true,
                                    };
                                    ok_f && matches_q(a, &q)
                                })
                                .map(|(i, _)| i)
                                .collect();

                            if let Some(err) = &self.apps_error {
                                egui::Frame::new()
                                    .fill(pal.error_container)
                                    .corner_radius(18.0)
                                    .inner_margin(Margin::symmetric(14, 12))
                                    .show(ui, |ui| {
                                        ui.set_width((inner_w - 28.0).max(80.0));
                                        tr_label(ui, 
                                            tr_rich("Impossible de lire les applications")
                                                .font(theme::medium(13.0))
                                                .color(pal.on_error_container),
                                        );
                                        ui.add_space(2.0);
                                        ui.add(
                                            tr_egui_label(
                                                tr_rich(err)
                                                    .font(theme::regular(11.5))
                                                    .color(pal.on_error_container),
                                            )
                                            .wrap(),
                                        );
                                    });
                            } else if !online {
                                ui.add_space(4.0);
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(
                                            not_online_list,
                                        )
                                        .font(theme::regular(13.0))
                                        .color(pal.on_surface_variant),
                                    )
                                    .wrap(),
                                );
                            } else if self.apps_loading && self.apps.is_empty() {
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    widgets::loading_dots(ui, pal.primary, 22.0);
                                    tr_label(ui, 
                                        tr_rich("Lecture des applications…")
                                            .font(theme::regular(13.0))
                                            .color(pal.on_surface_variant),
                                    );
                                });
                            } else if visible.is_empty() {
                                ui.add_space(6.0);
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(if self.apps.is_empty() {
                                            "Aucune application trouvée."
                                        } else {
                                            "Aucune application ne correspond à la recherche."
                                        })
                                        .font(theme::regular(13.0))
                                        .color(pal.on_surface_variant),
                                    )
                                    .wrap(),
                                );
                            } else {
                                ScrollArea::vertical()
                                    .id_salt("apps_list")
                                    .max_height(list_h)
                                    .auto_shrink([false, false])
                                    .show_rows(ui, 54.0, visible.len(), |ui, range| {
                                        for i in range {
                                            let app = &self.apps[visible[i]];
                                            let selected = self.selected_app.as_deref()
                                                == Some(app.package.as_str());
                                            let meta = self.app_meta.get(&app.package);
                                            if meta.is_none() {
                                                meta_reqs.push((
                                                    app.package.clone(),
                                                    app.apk_path.clone(),
                                                ));
                                            }
                                            let title = meta
                                                .map(|m| m.label.clone())
                                                .unwrap_or_else(|| app.package.clone());
                                            let subtitle = if meta.is_some() {
                                                app.package.clone()
                                            } else if app.system {
                                                "Application système".to_string()
                                            } else {
                                                "Application utilisateur".to_string()
                                            };
                                            let fallback = if app.system {
                                                ic::SETTINGS_BACKUP_RESTORE
                                            } else {
                                                ic::ANDROID
                                            };
                                            if widgets::app_row(
                                                ui,
                                                &pal,
                                                inner_w - 10.0,
                                                50.0,
                                                &title,
                                                &subtitle,
                                                meta.and_then(|m| m.icon.as_ref()),
                                                fallback,
                                                selected,
                                            )
                                            .clicked()
                                            {
                                                select_pkg = Some(app.package.clone());
                                            }
                                            ui.add_space(4.0);
                                        }
                                    });
                            }
                        });
                },
            );

            ui.add_space(gap - 8.0);

            // --------------------------------------------------- right column
            ui.allocate_ui_with_layout(
                Vec2::new(right_w, avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(right_w);
                    ScrollArea::vertical()
                        .id_salt("app_detail_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let panel_w = right_w - 6.0;
                            ui.set_width(panel_w);
                            let inner_w = panel_w - 36.0;
                            let selected = self
                                .selected_app
                                .as_ref()
                                .and_then(|p| self.apps.iter().find(|a| &a.package == p))
                                .cloned();

                            // Application card
                            egui::Frame::new()
                                .fill(pal.surface_container_low)
                                .corner_radius(28.0)
                                .inner_margin(Margin::symmetric(18, 16))
                                .show(ui, |ui| {
                                    ui.set_width(inner_w);
                                    match &selected {
                                        Some(app) => {
                                            let meta = self.app_meta.get(&app.package);
                                            let display_name = meta
                                                .map(|m| m.label.clone())
                                                .unwrap_or_else(|| app.package.clone());
                                            ui.horizontal(|ui| {
                                                let (r, _) = ui.allocate_exact_size(
                                                    Vec2::splat(56.0),
                                                    Sense::hover(),
                                                );
                                                if let Some(tex) =
                                                    meta.and_then(|m| m.icon.as_ref())
                                                {
                                                    let img_rect = egui::Rect::from_center_size(
                                                        r.center(),
                                                        Vec2::splat(52.0),
                                                    );
                                                    let uv = egui::Rect::from_min_max(
                                                        egui::Pos2::new(0.0, 0.0),
                                                        egui::Pos2::new(1.0, 1.0),
                                                    );
                                                    ui.painter().image(
                                                        tex.id(),
                                                        img_rect,
                                                        uv,
                                                        Color32::WHITE,
                                                    );
                                                } else {
                                                    ui.painter().circle_filled(
                                                        r.center(),
                                                        28.0,
                                                        pal.primary_container,
                                                    );
                                                    ui.painter().text(
                                                        r.center(),
                                                        Align2::CENTER_CENTER,
                                                        if app.system {
                                                            ic::SETTINGS_BACKUP_RESTORE
                                                        } else {
                                                            ic::ANDROID
                                                        },
                                                        theme::icons(27.0),
                                                        pal.on_primary_container,
                                                    );
                                                }
                                                ui.add_space(4.0);
                                                ui.vertical(|ui| {
                                                    ui.spacing_mut().item_spacing.y = 2.0;
                                                    ui.add(
                                                        tr_egui_label(
                                                            tr_rich(&display_name)
                                                                .font(theme::bold(19.0))
                                                                .color(pal.on_surface),
                                                        )
                                                        .truncate(),
                                                    );
                                                    if meta.is_some() {
                                                        ui.add(
                                                            tr_egui_label(
                                                                tr_rich(&app.package)
                                                                    .font(theme::regular(12.0))
                                                                    .color(pal.on_surface_variant),
                                                            )
                                                            .truncate(),
                                                        );
                                                    }
                                                    if app.system {
                                                        widgets::badge(
                                                            ui,
                                                            pal.tertiary_container,
                                                            pal.on_tertiary_container,
                                                            "Application système",
                                                        );
                                                    } else {
                                                        widgets::badge(
                                                            ui,
                                                            pal.secondary_container,
                                                            pal.on_secondary_container,
                                                            "Application utilisateur",
                                                        );
                                                    }
                                                });
                                            });
                                            ui.add_space(12.0);
                                            tr_label(ui, 
                                                tr_rich("FICHIER APK")
                                                    .font(theme::medium(11.0))
                                                    .color(pal.on_surface_variant),
                                            );
                                            ui.add_space(2.0);
                                            ui.add(
                                                tr_egui_label(
                                                    tr_rich(if app.apk_path.is_empty() {
                                                        "—"
                                                    } else {
                                                        app.apk_path.as_str()
                                                    })
                                                    .font(mono(11.5))
                                                    .color(pal.on_surface_variant),
                                                )
                                                .wrap(),
                                            );
                                        }
                                        None => {
                                            tr_label(ui, 
                                                tr_rich("Aucune application sélectionnée")
                                                    .font(theme::medium(18.0))
                                                    .color(pal.on_surface),
                                            );
                                            ui.add_space(4.0);
                                            ui.add(
                                                tr_egui_label(
                                                    tr_rich(
                                                        "Choisissez une application dans la liste de gauche pour voir ses informations et la gérer.",
                                                    )
                                                    .font(theme::regular(13.0))
                                                    .color(pal.on_surface_variant),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    }
                                });

                            // Actions card
                            if let Some(app) = &selected {
                                ui.add_space(10.0);
                                let can = online && !self.app_action_running;
                                egui::Frame::new()
                                    .fill(pal.surface_container_low)
                                    .corner_radius(28.0)
                                    .inner_margin(Margin::symmetric(18, 16))
                                    .show(ui, |ui| {
                                        ui.set_width(inner_w);
                                        ui.horizontal(|ui| {
                                            tr_label(ui, 
                                                tr_rich("Actions")
                                                    .font(theme::medium(18.0))
                                                    .color(pal.on_surface),
                                            );
                                            if self.app_action_running {
                                                ui.add_space(4.0);
                                                widgets::loading_dots(ui, pal.primary, 20.0);
                                                tr_label(ui, 
                                                    tr_rich("En cours…")
                                                        .font(theme::regular(12.5))
                                                        .color(pal.on_surface_variant),
                                                );
                                            }
                                        });
                                        ui.add_space(6.0);

                                        if widgets::pill_button(
                                            ui,
                                            &pal,
                                            Vec2::new(inner_w, 48.0),
                                            Some(ic::CLEANING_SERVICES),
                                            "Vider le cache",
                                            pal.secondary_container,
                                            pal.on_secondary_container,
                                            can,
                                        )
                                        .clicked()
                                        {
                                            trigger = Some(AppAction::ClearCache);
                                        }
                                        ui.add_space(2.0);
                                        if widgets::pill_button(
                                            ui,
                                            &pal,
                                            Vec2::new(inner_w, 48.0),
                                            Some(ic::POWER_SETTINGS_NEW),
                                            "Forcer l'arrêt",
                                            pal.secondary_container,
                                            pal.on_secondary_container,
                                            can,
                                        )
                                        .clicked()
                                        {
                                            trigger = Some(AppAction::ForceStop);
                                        }
                                        ui.add_space(2.0);
                                        if widgets::pill_button(
                                            ui,
                                            &pal,
                                            Vec2::new(inner_w, 48.0),
                                            Some(ic::DELETE_SWEEP),
                                            "Vider le stockage",
                                            pal.error_container,
                                            pal.on_error_container,
                                            can,
                                        )
                                        .clicked()
                                        {
                                            ask_confirm =
                                                Some((AppAction::ClearData, app.package.clone()));
                                        }
                                        ui.add_space(2.0);
                                        let can_uninstall = can && !app.system;
                                        if widgets::pill_button(
                                            ui,
                                            &pal,
                                            Vec2::new(inner_w, 48.0),
                                            Some(ic::DELETE),
                                            "Désinstaller",
                                            pal.error,
                                            pal.on_error,
                                            can_uninstall,
                                        )
                                        .clicked()
                                        {
                                            ask_confirm =
                                                Some((AppAction::Uninstall, app.package.clone()));
                                        }
                                        if app.system {
                                            ui.add_space(6.0);
                                            ui.add(
                                                tr_egui_label(
                                                    tr_rich(
                                                        "Application système : la désinstallation n'est pas proposée.",
                                                    )
                                                    .font(theme::regular(12.0))
                                                    .color(pal.on_surface_variant),
                                                )
                                                .wrap(),
                                            );
                                        }
                                        if !online {
                                            ui.add_space(6.0);
                                            tr_label(ui, 
                                                tr_rich(not_online_actions)
                                                .font(theme::regular(12.0))
                                                .color(pal.warning),
                                            );
                                        }
                                    });

                                ui.add_space(10.0);
                                egui::Frame::new()
                                    .fill(pal.surface_container_low)
                                    .corner_radius(28.0)
                                    .inner_margin(Margin::symmetric(18, 16))
                                    .show(ui, |ui| {
                                        ui.set_width(inner_w);
                                        tr_label(ui, 
                                            tr_rich("À savoir")
                                                .font(theme::medium(16.0))
                                                .color(pal.on_surface),
                                        );
                                        ui.add_space(4.0);
                                        ui.add(
                                            tr_egui_label(
                                                tr_rich(
                                                    "Vider le cache supprime les fichiers temporaires (root requis sur Android récent). Vider le stockage efface toutes les données de l'application : c'est irréversible. Forcer l'arrêt ferme l'application immédiatement.",
                                                )
                                                .font(theme::regular(12.5))
                                                .color(pal.on_surface_variant),
                                            )
                                            .wrap(),
                                        );
                                    });
                            }
                        });
                },
            );
        });

        self.app_query = query;
        self.app_filter = filter;
        if refresh && !self.apps_loading {
            self.apps_for = None;
            self.apps_error = None;
            self.apps.clear();
            self.selected_app = None;
            self.app_meta_requested
                .retain(|p| self.app_meta.contains_key(p));
            self.maybe_fetch_apps(ctx);
        }
        if let Some(p) = select_pkg {
            self.selected_app = Some(p);
        }
        if let Some(sel) = &self.selected_app {
            if !self.app_meta.contains_key(sel) {
                if let Some(a) = self.apps.iter().find(|a| &a.package == sel) {
                    meta_reqs.push((a.package.clone(), a.apk_path.clone()));
                }
            }
        }
        if let Some(serial) = self.apps_for.clone() {
            for (pkg, path) in meta_reqs {
                self.request_app_meta(&serial, &pkg, &path);
            }
        }
        if let Some(c) = ask_confirm {
            self.confirm_app = Some(c);
        } else if let Some(a) = trigger {
            if let Some(p) = self.selected_app.clone() {
                self.run_app_action(ctx, a, p);
            }
        }
    }

    // --------------------------------------------------------------- sideload

    fn ui_sideload(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let avail_w = ui.available_width();
        let avail_h = ui.available_height();
        let gap = 18.0;
        let left_w = ((avail_w - gap) * 0.56).max(380.0);
        let right_w = (avail_w - gap - left_w).max(320.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    self.ui_file_browser(ui, left_w, avail_h);
                },
            );
            ui.add_space(gap - 8.0);
            ui.allocate_ui_with_layout(
                Vec2::new(right_w, avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(right_w);
                    ScrollArea::vertical()
                        .id_salt("install_panel_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(right_w - 6.0);
                            self.ui_install_panel(ui, ctx, right_w - 6.0);
                        });
                },
            );
        });
    }

    fn ui_file_browser(&mut self, ui: &mut Ui, width: f32, height: f32) {
        let pal = self.pal.clone();
        let inner_w = width - 36.0;
        egui::Frame::new()
            .fill(pal.surface_container_low)
            .corner_radius(28.0)
            .inner_margin(Margin::symmetric(18, 16))
            .show(ui, |ui| {
                ui.set_width(inner_w);

                let mut do_refresh = false;
                ui.horizontal(|ui| {
                    tr_label(ui, 
                        tr_rich("Choisir un APK")
                            .font(theme::medium(18.0))
                            .color(pal.on_surface),
                    );
                    ui.add_space(2.0);
                    widgets::badge(
                        ui,
                        pal.secondary_container,
                        pal.on_secondary_container,
                        &format!("{} sélectionné(s)", self.selected_apks.len()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button(
                            ui,
                            &pal,
                            ic::REFRESH,
                            36.0,
                            Color32::TRANSPARENT,
                            pal.on_surface_variant,
                            pal.surface_container_high,
                            "Actualiser le dossier",
                        )
                        .clicked()
                        {
                            do_refresh = true;
                        }
                    });
                });
                if do_refresh {
                    self.refresh_dir();
                }
                ui.add_space(8.0);

                let mut go_up = false;
                egui::Frame::new()
                    .fill(pal.surface_container_highest)
                    .corner_radius(18.0)
                    .inner_margin(Margin {
                        left: 4,
                        right: 12,
                        top: 4,
                        bottom: 4,
                    })
                    .show(ui, |ui| {
                        ui.set_width(inner_w - 16.0);
                        ui.horizontal(|ui| {
                            if widgets::icon_button(
                                ui,
                                &pal,
                                ic::ARROW_UPWARD,
                                34.0,
                                Color32::TRANSPARENT,
                                pal.on_surface_variant,
                                pal.surface_container_high,
                                "Dossier parent",
                            )
                            .clicked()
                            {
                                go_up = true;
                            }
                            tr_label(ui, 
                                tr_rich(ic::FOLDER_OPEN)
                                    .font(theme::icons(18.0))
                                    .color(pal.primary),
                            );
                            ui.add(
                                tr_egui_label(
                                    tr_rich(display_path(&self.browse_dir))
                                        .font(theme::regular(12.5))
                                        .color(pal.on_surface),
                                )
                                .truncate(),
                            );
                        });
                    });
                if go_up {
                    self.go_up();
                }
                ui.add_space(8.0);

                let home = std::env::var("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|_| PathBuf::from("/"));
                let downloads = home.join("Downloads");
                let mut jump: Option<PathBuf> = None;
                ui.horizontal(|ui| {
                    if widgets::chip(
                        ui,
                        pal.surface_container_highest,
                        pal.on_surface,
                        "Téléchargements",
                        false,
                    )
                    .clicked()
                    {
                        jump = Some(downloads.clone());
                    }
                    if widgets::chip(
                        ui,
                        pal.surface_container_highest,
                        pal.on_surface,
                        "Accueil",
                        false,
                    )
                    .clicked()
                    {
                        jump = Some(home.clone());
                    }
                });
                if let Some(p) = jump {
                    self.set_dir(p);
                }
                ui.add_space(8.0);

                let list_h = (height - 192.0).max(170.0);
                let mut navigate: Option<PathBuf> = None;
                let mut toggle: Option<PathBuf> = None;
                ScrollArea::vertical()
                    .id_salt("apk_files")
                    .max_height(list_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(inner_w - 12.0);
                        if let Some(err) = &self.browse_error {
                            ui.add(
                                tr_egui_label(
                                    tr_rich(err)
                                        .font(theme::regular(13.0))
                                        .color(pal.error),
                                )
                                .wrap(),
                            );
                        } else if self.entries.is_empty() {
                            ui.add_space(14.0);
                            tr_label(ui, 
                                tr_rich("Aucun dossier ni fichier .apk dans ce dossier.")
                                    .font(theme::regular(13.0))
                                    .color(pal.on_surface_variant),
                            );
                        }
                        let row_w = ui.available_width();
                        for item in &self.entries {
                            let selected = !item.is_dir && self.selected_apks.contains(&item.path);
                            let (icon, subtitle, trailing) = if item.is_dir {
                                (
                                    ic::FOLDER,
                                    "Dossier".to_string(),
                                    (ic::CHEVRON_RIGHT, pal.on_surface_variant),
                                )
                            } else {
                                let trail = if selected {
                                    (ic::CHECK_CIRCLE, pal.on_secondary_container)
                                } else {
                                    (ic::RADIO_UNCHECKED, pal.outline)
                                };
                                (ic::ANDROID, format_size(item.size), trail)
                            };
                            let resp = widgets::list_row(
                                ui,
                                &pal,
                                row_w,
                                46.0,
                                icon,
                                &item.name,
                                &subtitle,
                                Some(trailing),
                                selected,
                            );
                            if resp.clicked() {
                                if item.is_dir {
                                    navigate = Some(item.path.clone());
                                } else {
                                    toggle = Some(item.path.clone());
                                }
                            }
                            ui.add_space(2.0);
                        }
                    });
                if let Some(p) = navigate {
                    self.set_dir(p);
                }
                if let Some(p) = toggle {
                    self.toggle_apk(p);
                }
            });
    }

    fn ui_install_panel(&mut self, ui: &mut Ui, ctx: &egui::Context, width: f32) {
        let pal = self.pal.clone();
        let inner_w = width - 36.0;
        let online = self.selected_device().map(|d| d.online()).unwrap_or(false);
        let offline_msg = match self.selected_device() {
            Some(d) if d.is_fastboot() => {
                "Téléphone en mode Bootloader (Fastboot) : l'installation nécessite Android."
            }
            Some(d) if d.adb_available() => {
                "Téléphone en mode Recovery (ADB actif) : l'installation nécessite Android."
            }
            Some(d) if d.is_heimdall() => {
                "Téléphone en mode Download (Heimdall) : l'installation nécessite Android."
            }
            _ => "Aucun appareil connecté : branchez un téléphone pour installer.",
        };

        // Options -----------------------------------------------------------
        egui::Frame::new()
            .fill(pal.surface_container_low)
            .corner_radius(28.0)
            .inner_margin(Margin::symmetric(18, 16))
            .show(ui, |ui| {
                ui.set_width(inner_w);
                tr_label(ui, 
                    tr_rich("Options d'installation")
                        .font(theme::medium(18.0))
                        .color(pal.on_surface),
                );
                ui.add_space(4.0);
                widgets::switch_row(
                    ui,
                    &pal,
                    inner_w,
                    "Remplacer l'application",
                    "Option -r : met à jour sans perdre les données",
                    &mut self.replace,
                );
                widgets::switch_row(
                    ui,
                    &pal,
                    inner_w,
                    "Autoriser la rétrogradation",
                    "Option -d : accepte une version plus ancienne",
                    &mut self.downgrade,
                );
            });
        ui.add_space(10.0);

        // Queue -------------------------------------------------------------
        let mut start = false;
        let mut remove: Option<usize> = None;
        egui::Frame::new()
            .fill(pal.surface_container_low)
            .corner_radius(28.0)
            .inner_margin(Margin::symmetric(18, 16))
            .show(ui, |ui| {
                ui.set_width(inner_w);
                ui.horizontal(|ui| {
                    tr_label(ui, 
                        tr_rich("File d'installation")
                            .font(theme::medium(18.0))
                            .color(pal.on_surface),
                    );
                    ui.add_space(2.0);
                    let empty = self.selected_apks.is_empty();
                    widgets::badge(
                        ui,
                        if empty {
                            pal.surface_container_highest
                        } else {
                            pal.primary
                        },
                        if empty {
                            pal.on_surface_variant
                        } else {
                            pal.on_primary
                        },
                        &self.selected_apks.len().to_string(),
                    );
                });
                ui.add_space(6.0);

                if self.selected_apks.is_empty() && !self.install_running {
                    ui.add(
                        tr_egui_label(
                            tr_rich(
                                "Sélectionnez un ou plusieurs fichiers .apk dans la liste de gauche.",
                            )
                            .font(theme::regular(13.0))
                            .color(pal.on_surface_variant),
                        )
                        .wrap(),
                    );
                } else if !self.selected_apks.is_empty() {
                    ScrollArea::vertical()
                        .id_salt("apk_queue")
                        .max_height(144.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(inner_w - 10.0);
                            for (i, p) in self.selected_apks.iter().enumerate() {
                                let name = p
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_default();
                                let size = std::fs::metadata(p)
                                    .map(|m| format_size(m.len()))
                                    .unwrap_or_default();
                                ui.horizontal(|ui| {
                                    tr_label(ui, 
                                        tr_rich(ic::ANDROID)
                                            .font(theme::icons(18.0))
                                            .color(pal.primary),
                                    );
                                    let text_w = (inner_w - 10.0 - 70.0).max(60.0);
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(text_w, 34.0),
                                        Layout::top_down(Align::Min),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.y = 0.0;
                                            ui.add(
                                                tr_egui_label(
                                                    tr_rich(&name)
                                                        .font(theme::medium(13.0))
                                                        .color(pal.on_surface),
                                                )
                                                .truncate(),
                                            );
                                            tr_label(ui, 
                                                tr_rich(&size)
                                                    .font(theme::regular(11.0))
                                                    .color(pal.on_surface_variant),
                                            );
                                        },
                                    );
                                    if widgets::icon_button(
                                        ui,
                                        &pal,
                                        ic::CLOSE,
                                        28.0,
                                        Color32::TRANSPARENT,
                                        pal.on_surface_variant,
                                        pal.surface_container_high,
                                        "Retirer de la file",
                                    )
                                    .clicked()
                                    {
                                        remove = Some(i);
                                    }
                                });
                                ui.add_space(2.0);
                            }
                        });
                }

                if self.install_running {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        widgets::loading_dots(ui, pal.primary, 22.0);
                        tr_label(ui, 
                            tr_rich("Installation en cours…")
                                .font(theme::regular(13.0))
                                .color(pal.on_surface_variant),
                        );
                    });
                }
                ui.add_space(10.0);

                let n = self.selected_apks.len();
                let label = if self.install_running {
                    "Installation…".to_string()
                } else if n > 1 {
                    format!("Installer ({n})")
                } else {
                    "Installer".to_string()
                };
                let enabled = online && !self.install_running && n > 0;
                if widgets::pill_button(
                    ui,
                    &pal,
                    Vec2::new(inner_w, 54.0),
                    Some(ic::INSTALL_MOBILE),
                    &label,
                    pal.primary,
                    pal.on_primary,
                    enabled,
                )
                .clicked()
                {
                    start = true;
                }
                if !online && n > 0 && !self.install_running {
                    ui.add_space(6.0);
                    ui.add(
                        tr_egui_label(
                            tr_rich(
                                offline_msg,
                            )
                            .font(theme::regular(12.0))
                            .color(pal.warning),
                        )
                        .wrap(),
                    );
                }
            });
        if let Some(i) = remove {
            self.selected_apks.remove(i);
        }
        if start {
            self.start_install(ctx);
        }
        ui.add_space(10.0);

        // Results -----------------------------------------------------------
        if !self.install_results.is_empty() {
            egui::Frame::new()
                .fill(pal.surface_container_low)
                .corner_radius(28.0)
                .inner_margin(Margin::symmetric(18, 16))
                .show(ui, |ui| {
                    ui.set_width(inner_w);
                    tr_label(ui, 
                        tr_rich("Résultats")
                            .font(theme::medium(18.0))
                            .color(pal.on_surface),
                    );
                    ui.add_space(6.0);
                    ScrollArea::vertical()
                        .id_salt("install_results")
                        .max_height(200.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(inner_w - 10.0);
                            for r in &self.install_results {
                                ui.horizontal_top(|ui| {
                                    let (icon, col) = if r.success {
                                        (ic::CHECK_CIRCLE, pal.online)
                                    } else {
                                        (ic::ERROR, pal.error)
                                    };
                                    tr_label(ui, tr_rich(icon).font(theme::icons(20.0)).color(col));
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 1.0;
                                        ui.add(
                                            tr_egui_label(
                                                tr_rich(&r.name)
                                                    .font(theme::medium(13.0))
                                                    .color(pal.on_surface),
                                            )
                                            .wrap(),
                                        );
                                        let msg = if r.message.is_empty() {
                                            if r.success {
                                                "Success".to_string()
                                            } else {
                                                "Échec".to_string()
                                            }
                                        } else {
                                            r.message
                                                .lines()
                                                .take(3)
                                                .collect::<Vec<_>>()
                                                .join(" ")
                                        };
                                        ui.add(
                                            tr_egui_label(
                                                tr_rich(msg)
                                                    .font(theme::regular(11.5))
                                                    .color(pal.on_surface_variant),
                                            )
                                            .wrap(),
                                        );
                                    });
                                });
                                ui.add_space(6.0);
                            }
                        });
                });
        }
    }

    // ---------------------------------------------------------------- flash

    fn maybe_fetch_flash_diag(&mut self, ctx: &egui::Context, force: bool) {
        if self.flash_diag_loading {
            return;
        }
        let Some(serial) = self
            .devices
            .iter()
            .find(|d| Some(&d.serial) == self.selected.as_ref() && d.online())
            .map(|d| d.serial.clone())
        else {
            return;
        };
        if self.flash_diag_for.as_deref() == Some(serial.as_str()) && !force {
            return;
        }
        self.flash_diag_for = Some(serial.clone());
        self.flash_diag_loading = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let diag = flash::load_diag(&serial);
            let _ = tx.send(Msg::FlashDiag { serial, diag });
            ctx.request_repaint();
        });
    }

    fn maybe_fetch_fastboot_support(&mut self, ctx: &egui::Context, force: bool) {
        if self.flash_fb_support_loading {
            return;
        }
        let Some(dev) = self.selected_device().cloned() else {
            return;
        };
        let target = if dev.state == "recovery" || dev.is_fastboot() {
            Some((dev.serial.clone(), dev.state.clone()))
        } else {
            None
        };
        let Some((serial, state)) = target else {
            if self.flash_fb_support_for.is_some() {
                self.flash_fb_support_for = None;
                self.flash_fb_support = None;
            }
            return;
        };
        let key = format!("{serial}|{state}");
        if self.flash_fb_support_for.as_deref() == Some(key.as_str()) && !force {
            return;
        }
        self.flash_fb_support_for = Some(key.clone());
        self.flash_fb_support = None;
        self.flash_fb_support_loading = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = flash::fastboot_support(&serial, &state);
            let _ = tx.send(Msg::FastbootSupport { key, result });
            ctx.request_repaint();
        });
    }

    fn flash_refresh_dir(&mut self) {
        let mut items = Vec::new();
        match std::fs::read_dir(&self.flash_img_dir) {
            Ok(rd) => {
                self.flash_img_error = None;
                for ent in rd.flatten() {
                    let name = ent.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') {
                        continue;
                    }
                    let path = ent.path();
                    let Ok(meta) = std::fs::metadata(&path) else {
                        continue;
                    };
                    if meta.is_dir() {
                        items.push(FileItem {
                            path,
                            name,
                            is_dir: true,
                            size: 0,
                        });
                    } else if name.to_lowercase().ends_with(".img")
                        || (self.screen == Screen::Heimdall
                            && name.to_lowercase().ends_with(".pit"))
                        || (self.screen == Screen::Odin && odin_file_supported(&name))
                    {
                        items.push(FileItem {
                            path,
                            name,
                            is_dir: false,
                            size: meta.len(),
                        });
                    }
                }
                items.sort_by(|a, b| {
                    a.is_dir
                        .cmp(&b.is_dir)
                        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                });
            }
            Err(e) => {
                self.flash_img_error = Some(format!("Impossible de lire ce dossier : {e}"));
            }
        }
        self.flash_img_entries = items;
    }

    fn flash_set_dir(&mut self, path: PathBuf) {
        if std::fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false) {
            self.flash_img_dir = path;
            self.flash_refresh_dir();
        }
    }

    fn flash_go_up(&mut self) {
        if let Some(parent) = self.flash_img_dir.parent().map(|p| p.to_path_buf()) {
            self.flash_set_dir(parent);
        }
    }

    fn analyze_flash_image(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.flash_seq = self.flash_seq.wrapping_add(1);
        let gen = self.flash_seq;
        self.flash_img = None;
        self.flash_img_error = None;
        self.flash_img_loading = true;
        self.flash_img_pending = Some(path.clone());
        self.flash_done = None;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = flash::analyze_image(&path);
            let _ = tx.send(Msg::FlashImage { gen, result });
            ctx.request_repaint();
        });
    }

    fn flash_checks(&self) -> Vec<FlashCheck> {
        let mut out: Vec<FlashCheck> = Vec::new();
        let selected_dev = self.selected_device();
        let adb_online = selected_dev.map(|d| d.online()).unwrap_or(false);
        let adb_connected = selected_dev.map(|d| d.adb_available()).unwrap_or(false);
        let selected_fastboot = selected_dev.map(|d| d.is_fastboot()).unwrap_or(false);
        let selected_heimdall = selected_dev.map(|d| d.is_heimdall()).unwrap_or(false);
        let is_recovery = selected_dev
            .map(|d| d.state == "recovery")
            .unwrap_or(false);
        let serial = if adb_connected || selected_fastboot || selected_heimdall {
            self.selected.clone()
        } else {
            self.flash_fastboot.first().cloned()
        };
        let in_fastboot = serial
            .as_ref()
            .map(|s| self.flash_fastboot.iter().any(|f| f == s))
            .unwrap_or(false)
            || selected_fastboot;
        let diag = self
            .flash_diag
            .as_ref()
            .filter(|d| adb_online && serial.as_deref() == Some(d.serial.as_str()));
        let img = self.flash_img.as_ref();
        let mode = self.flash_mode;
        let slot_hint = diag
            .map(|d| d.slot.clone())
            .unwrap_or_else(|| self.flash_slot.clone());
        let partition = if selected_heimdall {
            flash::effective_heimdall_partition(&self.flash_partition)
        } else {
            flash::effective_partition(&self.flash_partition, &slot_hint)
        };

        // 1. Appareil
        if serial.is_none() {
            push_check(
                &mut out,
                CheckLevel::Block,
                "Aucun téléphone sélectionné",
                "Branchez un téléphone en USB avec le débogage USB activé, puis choisissez-le dans la liste à gauche.",
            );
        } else if adb_online {
            let label = self
                .selected_device()
                .map(|d| format!("{} ({})", d.display_name(), d.serial))
                .unwrap_or_default();
            push_check(&mut out, CheckLevel::Ok, "Téléphone connecté en ADB", label);
        } else if in_fastboot {
            push_check(
                &mut out,
                CheckLevel::Ok,
                "Téléphone en mode bootloader (fastboot)",
                serial.clone().unwrap_or_default(),
            );
        } else if let Some(dev) = selected_dev.filter(|d| d.is_heimdall()) {
            push_check(
                &mut out,
                CheckLevel::Ok,
                "Téléphone en mode Download (Heimdall)",
                format!("{} · Heimdall détecte le téléphone en mode Download.", dev.serial),
            );
        } else if let Some(dev) = selected_dev.filter(|d| d.adb_available()) {
            push_check(
                &mut out,
                CheckLevel::Ok,
                format!("Téléphone détecté en mode {}", dev.state_label()),
                format!("{} · ADB est actif dans ce mode.", dev.serial),
            );
        } else if let Some(dev) = selected_dev {
            push_check(
                &mut out,
                CheckLevel::Block,
                format!("Téléphone indisponible ({})", dev.state_label()),
                "Acceptez la demande « Autoriser le débogage USB » sur le téléphone ou rebranchez le câble.",
            );
        } else {
            push_check(
                &mut out,
                CheckLevel::Block,
                "Téléphone non connecté",
                "Branchez-le en USB avec le débogage USB activé, ou démarrez-le en mode bootloader.",
            );
        }

        // 1a. Support fastboot
        if let Some(dev) = selected_dev {
            if dev.state == "recovery" || dev.is_fastboot() {
                let key = format!("{}|{}", dev.serial, dev.state);
                if self.flash_fb_support_for.as_deref() != Some(key.as_str()) {
                    push_check(
                        &mut out,
                        CheckLevel::Warn,
                        "Vérification du support fastboot en cours",
                        "Contrôle de la compatibilité fastboot de l'appareil.",
                    );
                } else {
                    match &self.flash_fb_support {
                        Some(Ok(msg)) => push_check(
                            &mut out,
                            CheckLevel::Ok,
                            "Fastboot supporté par l'appareil",
                            msg.clone(),
                        ),
                        Some(Err(e)) => push_check(
                            &mut out,
                            CheckLevel::Block,
                            "Flashage fastboot non supporté",
                            e.clone(),
                        ),
                        None => push_check(
                            &mut out,
                            CheckLevel::Warn,
                            "Vérification du support fastboot en cours",
                            "Contrôle de la compatibilité fastboot de l'appareil.",
                        ),
                    }
                }
            }
        }

        // 1b. Restriction : jamais dans Android
        if adb_online {
            push_check(
                &mut out,
                CheckLevel::Block,
                if mode == FlashMode::Boot {
                    "Boot temporaire indisponible dans Android"
                } else {
                    "Flashage indisponible dans Android"
                },
                "Pour éviter les problèmes, redémarrez le téléphone en mode Recovery (ADB actif) ou en mode Bootloader/Fastboot avant de continuer.",
            );
        }

        // 2. Diagnostic
        if adb_online {
            match diag {
                Some(d) => {
                    if let Some(e) = &d.error {
                        push_check(&mut out, CheckLevel::Block, "Diagnostic impossible", e.clone());
                    }
                }
                None => push_check(
                    &mut out,
                    CheckLevel::Block,
                    "Diagnostic du téléphone en cours",
                    "Lecture de l'état du téléphone. Patientez quelques secondes.",
                ),
            }
        } else if let Some(dev) = selected_dev.filter(|d| d.adb_available()) {
            if dev.state == "recovery" {
                push_check(
                    &mut out,
                    CheckLevel::Warn,
                    "Diagnostic limité en mode Recovery",
                    "La batterie et la version Android ne sont pas lisibles en Recovery. Le bootloader sera contrôlé dans fastboot avant l'écriture. La sauvegarde nécessite Android ou doit être désactivée.",
                );
            } else {
                push_check(
                    &mut out,
                    CheckLevel::Block,
                    format!("Flashage indisponible en mode {}", dev.state_label()),
                    "ADB est actif dans ce mode, mais l'écriture nécessite le mode Recovery ou Bootloader/Fastboot.",
                );
            }
        } else if selected_heimdall {
            push_check(
                &mut out,
                CheckLevel::Warn,
                "Diagnostic limité avec Heimdall",
                "Le mode Download ne permet pas de lire la version d'Android ni la batterie.",
            );
        }

        // 3. Image
        match img {
            Some(i) => push_check(
                &mut out,
                CheckLevel::Ok,
                "Image valide",
                format!(
                    "{} · {} · {}",
                    i.name,
                    format_size(i.size),
                    if i.kind.is_empty() { "image" } else { i.kind.as_str() }
                ),
            ),
            None if self.flash_img_loading => push_check(
                &mut out,
                CheckLevel::Warn,
                "Analyse de l'image en cours",
                "Lecture de l'en-tête et calcul de l'empreinte SHA-256.",
            ),
            None => match &self.flash_img_error {
                Some(e) => push_check(&mut out, CheckLevel::Block, "Image invalide", e.clone()),
                None => push_check(
                    &mut out,
                    CheckLevel::Block,
                    "Aucune image sélectionnée",
                    "Choisissez un fichier .img dans la liste de gauche.",
                ),
            },
        }

        // 3b. Action et partition
        if mode == FlashMode::Boot {
            if selected_heimdall {
                push_check(
                    &mut out,
                    CheckLevel::Block,
                    "Boot temporaire indisponible avec Heimdall",
                    "Heimdall peut seulement écrire une partition. Choisissez l'action Flasher.",
                );
            } else if let Some(i) = img {
                if i.bootable {
                    push_check(
                        &mut out,
                        CheckLevel::Ok,
                        "Boot temporaire prêt",
                        "Le téléphone démarrera sur l'image sans écrire aucune partition.",
                    );
                } else {
                    push_check(
                        &mut out,
                        CheckLevel::Block,
                        "Image non démarrable en boot temporaire",
                        format!(
                            "Cette image est de type « {} ». Le boot temporaire attend une image boot Android (boot.img ou recovery.img, magic ANDROID!).",
                            if i.kind.is_empty() { "inconnu" } else { i.kind.as_str() }
                        ),
                    );
                }
            }
        } else if partition.is_empty() {
            push_check(
                &mut out,
                CheckLevel::Block,
                "Partition manquante",
                "Choisissez une partition à écrire (ex. boot, recovery, vendor).",
            );
        } else if !partition
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            push_check(
                &mut out,
                CheckLevel::Block,
                "Nom de partition invalide",
                format!(
                    "« {partition} » contient des caractères interdits. Utilisez seulement des lettres, des chiffres et _."
                ),
            );
        } else if flash::partition_blocked(&partition) {
            push_check(
                &mut out,
                CheckLevel::Block,
                "Partition critique bloquée",
                format!(
                    "L'écriture sur {partition} est bloquée par sécurité (risque de brick ou de perte de données). Choisissez boot, recovery, vendor, etc."
                ),
            );
        } else if let Some(i) = img {
            let base = flash::partition_base(&partition).to_lowercase();
            if matches!(base.as_str(), "boot" | "init_boot" | "recovery") && !i.bootable {
                push_check(
                    &mut out,
                    CheckLevel::Block,
                    "Image incompatible avec la partition",
                    format!(
                        "La partition {partition} attend une image boot Android (magic ANDROID!). L'image sélectionnée est de type « {} ».",
                        if i.kind.is_empty() { "inconnu" } else { i.kind.as_str() }
                    ),
                );
            } else if base == "vendor_boot" && !i.vendor_boot {
                push_check(
                    &mut out,
                    CheckLevel::Block,
                    "Image incompatible avec vendor_boot",
                    "La partition vendor_boot attend une image avec l'en-tête VNDRBOOT.",
                );
            } else if !matches!(
                base.as_str(),
                "boot" | "init_boot" | "recovery" | "vendor_boot"
            ) && i.bootable
            {
                push_check(
                    &mut out,
                    CheckLevel::Block,
                    "Image boot pour une autre partition",
                    format!(
                        "L'image sélectionnée est une image boot Android. Elle doit être écrite sur boot, init_boot ou recovery, pas sur {partition}."
                    ),
                );
            } else if flash::PARTITION_PRESETS.iter().any(|p| *p == base) {
                push_check(
                    &mut out,
                    CheckLevel::Ok,
                    "Partition cible",
                    format!("{partition} · image compatible"),
                );
            } else {
                push_check(
                    &mut out,
                    CheckLevel::Warn,
                    "Partition personnalisée",
                    format!(
                        "Vérifiez que « {partition} » est le nom exact d'une partition de ce téléphone."
                    ),
                );
            }
        }

        // 3c. Options Heimdall
        if selected_heimdall {
            let pit_path = self.heimdall_pit_path.trim();
            if !pit_path.is_empty() && !std::path::Path::new(pit_path).is_file() {
                push_check(
                    &mut out,
                    CheckLevel::Block,
                    "Fichier PIT introuvable",
                    format!(
                        "« {pit_path} » n'existe pas. Choisissez un fichier .pit valide ou videz le champ."
                    ),
                );
            }
            if self.heimdall_repartition {
                if pit_path.is_empty() {
                    push_check(
                        &mut out,
                        CheckLevel::Block,
                        "Fichier PIT requis pour repartitionner",
                        "Choisissez un fichier .pit avant d'activer --repartition.",
                    );
                } else if std::path::Path::new(pit_path).is_file() {
                    push_check(
                        &mut out,
                        CheckLevel::Warn,
                        "Repartitionnement activé (--repartition)",
                        "Le tableau de partitions du téléphone sera réécrit. Risque élevé de brick si le PIT ne correspond pas au modèle.",
                    );
                }
            }
            if self.heimdall_tflash {
                push_check(
                    &mut out,
                    CheckLevel::Warn,
                    "Carte SD ciblée (--tflash)",
                    "L'image sera écrite sur la carte SD insérée, pas sur la mémoire interne.",
                );
            }
            if self.heimdall_resume {
                push_check(
                    &mut out,
                    CheckLevel::Warn,
                    "Reprise après --no-reboot (--resume)",
                    "À utiliser seulement si une action précédente a laissé le téléphone en mode Download avec --no-reboot.",
                );
            }
        }

        // 4. Bootloader
        match diag {
            Some(d) => {
                if d.bootloader_unlocked() {
                    let state = verified_boot_label(&d.cmdline_vb);
                    let detail = if d.props_spoofed() {
                        format!(
                            "État réel au démarrage : {state}. Les propriétés système sont masquées par un module (ro.boot.verifiedbootstate = {}, ro.boot.flash.locked = {}).",
                            d.prop_vb, d.prop_locked
                        )
                    } else {
                        format!("État au démarrage : {state}.")
                    };
                    push_check(&mut out, CheckLevel::Ok, "Bootloader déverrouillé", detail);
                } else if d.cmdline_vb.is_empty() {
                    push_check(
                        &mut out,
                        CheckLevel::Block,
                        "État du bootloader inconnu",
                        "Impossible de lire androidboot.verifiedbootstate dans /proc/cmdline.",
                    );
                } else {
                    push_check(
                        &mut out,
                        CheckLevel::Block,
                        "Bootloader verrouillé",
                        format!(
                            "État au démarrage : {}. Déverrouillez le bootloader avant de flasher (le déverrouillage efface toutes les données).",
                            verified_boot_label(&d.cmdline_vb)
                        ),
                    );
                }
            }
            None if in_fastboot || is_recovery => push_check(
                &mut out,
                CheckLevel::Warn,
                "Bootloader à confirmer",
                "L'état sera vérifié dans fastboot (unlocked: yes) avant l'écriture.",
            ),
            None if selected_heimdall => push_check(
                &mut out,
                CheckLevel::Warn,
                "Bootloader non vérifié",
                "Heimdall ne lit pas l'état du bootloader. Assurez-vous que le bootloader Samsung est déverrouillé.",
            ),
            None => {}
        }

        // 5. Version et taille de l'image
        if let Some(i) = img {
            if let Some(d) = diag {
                if i.bootable {
                    let dev_major = d.release.trim().to_string();
                    let img_major = i.os_major.trim().to_string();
                    if !dev_major.is_empty() && !img_major.is_empty() && dev_major != img_major {
                        push_check(
                            &mut out,
                            CheckLevel::Block,
                            "Image d'une autre version d'Android",
                            format!(
                                "Image : Android {img_major} · Téléphone : Android {dev_major}. Le téléphone ne démarrerait probablement pas."
                            ),
                        );
                    } else if !i.os_patch.is_empty()
                        && !d.patch_month().is_empty()
                        && i.os_patch != d.patch_month()
                    {
                        push_check(
                            &mut out,
                            CheckLevel::Warn,
                            "Image d'une autre version du système",
                            format!(
                                "Image : correctif {} · Téléphone : correctif {}. Cette image ne correspond pas à la version installée : le téléphone peut ne plus démarrer.",
                                i.os_patch,
                                d.patch_month()
                            ),
                        );
                    } else if i.os_patch.is_empty() || d.patch_month().is_empty() {
                        push_check(
                            &mut out,
                            CheckLevel::Warn,
                            "Version de l'image non vérifiable",
                            "Le correctif de sécurité de l'image ou du téléphone est illisible.",
                        );
                    } else {
                        push_check(
                            &mut out,
                            CheckLevel::Ok,
                            "Version compatible",
                            format!("Correctif {} · Android {}", i.os_patch, dev_major),
                        );
                    }
                }
                if mode == FlashMode::Flash && !flash::partition_blocked(&partition) {
                    if partition == d.partition {
                        if let Some(psize) = d.partition_size {
                            if i.size > psize {
                                push_check(
                                    &mut out,
                                    CheckLevel::Block,
                                    "Image trop grande pour la partition",
                                    format!(
                                        "Image {} · partition {} {}.",
                                        format_size(i.size),
                                        d.partition,
                                        format_size(psize)
                                    ),
                                );
                            } else if i.size != psize {
                                push_check(
                                    &mut out,
                                    CheckLevel::Warn,
                                    "Taille de l'image différente de la partition",
                                    format!(
                                        "Image {} · partition {} {}. L'image est écrite telle quelle.",
                                        format_size(i.size),
                                        d.partition,
                                        format_size(psize)
                                    ),
                                );
                            } else {
                                push_check(
                                    &mut out,
                                    CheckLevel::Ok,
                                    "Taille compatible avec la partition",
                                    format!(
                                        "{} = taille exacte de {}.",
                                        format_size(i.size),
                                        d.partition
                                    ),
                                );
                            }
                        }
                    } else {
                        push_check(
                            &mut out,
                            CheckLevel::Warn,
                            "Taille de la partition non vérifiée",
                            format!(
                                "La taille de {partition} n'a pas été lue. Vérifiez que l'image ({}) n'est pas plus grande que cette partition.",
                                format_size(i.size)
                            ),
                        );
                    }
                }
            }
        }

        // 6. Sauvegarde
        if mode == FlashMode::Boot {
            push_check(
                &mut out,
                CheckLevel::Ok,
                "Sauvegarde inutile",
                "Le boot temporaire n'écrit rien dans la mémoire du téléphone.",
            );
        } else if self.flash_backup {
            match diag {
                Some(d) if d.rooted => push_check(
                    &mut out,
                    CheckLevel::Ok,
                    "Sauvegarde automatique activée",
                    format!(
                        "La partition {partition} actuelle sera copiée dans {} avant le flashage.",
                        flash::backup_dir().display()
                    ),
                ),
                Some(_) => push_check(
                    &mut out,
                    CheckLevel::Block,
                    "Sauvegarde impossible : root absent",
                    "Le téléphone n'est pas rooté, donc la partition ne peut pas être copiée. Désactivez la sauvegarde automatique pour flasher sans copie de secours.",
                ),
                None => {
                    let mode_label = if in_fastboot {
                        "bootloader"
                    } else if is_recovery {
                        "Recovery"
                    } else if selected_heimdall {
                        "Download (Heimdall)"
                    } else {
                        ""
                    };
                    if !mode_label.is_empty() {
                        push_check(
                            &mut out,
                            CheckLevel::Block,
                            format!("Sauvegarde impossible en mode {mode_label}"),
                            "Désactivez la sauvegarde automatique pour flasher sans copie de secours, ou démarrez dans Android pour sauvegarder la partition.",
                        );
                    }
                }
            }
        } else {
            push_check(
                &mut out,
                CheckLevel::Warn,
                "Sauvegarde désactivée",
                "En cas d'échec, aucune copie de la partition ne sera disponible pour restaurer le téléphone.",
            );
        }
        out
    }

    fn run_heimdall_action(&mut self, ctx: &egui::Context, action: HeimdallAction) {
        if self.heimdall_running || self.flash_running || action == HeimdallAction::Flash {
            return;
        }
        let title = action.label().to_string();
        let pit_opt = {
            let p = self.heimdall_pit_path.trim();
            if p.is_empty() {
                None
            } else {
                Some(PathBuf::from(p))
            }
        };
        if action == HeimdallAction::PrintPit {
            if let Some(p) = &pit_opt {
                if !p.is_file() {
                    self.heimdall_output_title = title;
                    self.heimdall_output_ok = Some(false);
                    self.heimdall_output =
                        format!("Fichier PIT introuvable : {}", p.display());
                    return;
                }
            }
        }
        let dest = flash::default_pit_path();
        let no_reboot = self.heimdall_no_reboot;
        self.heimdall_running = true;
        self.heimdall_output_title = title.clone();
        self.heimdall_output.clear();
        self.heimdall_output_ok = None;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let (ok, output) = match action {
                HeimdallAction::PrintPit => {
                    let out = flash::heimdall_print_pit(pit_opt.as_deref());
                    let low = out.text.to_lowercase();
                    let ok = out.code == 0
                        && !out.timed_out
                        && !low.contains("error")
                        && !low.contains("failed");
                    let text = if out.text.trim().is_empty() {
                        format!("Code de sortie : {}", out.code)
                    } else {
                        out.text
                    };
                    (ok, text)
                }
                HeimdallAction::DownloadPit => {
                    let out = flash::heimdall_download_pit(&dest);
                    let low = out.text.to_lowercase();
                    let ok = out.code == 0
                        && !out.timed_out
                        && !low.contains("error")
                        && !low.contains("failed");
                    let mut text = out.text;
                    if ok {
                        text.push_str(&format!(
                            "\nPIT enregistré : {}",
                            dest.display()
                        ));
                    } else if text.trim().is_empty() {
                        text = format!("Code de sortie : {}", out.code);
                    }
                    (ok, text)
                }
                HeimdallAction::Detect => {
                    let out = flash::heimdall_detect_output();
                    let low = out.text.to_lowercase();
                    let ok = out.code == 0
                        && !out.timed_out
                        && !low.contains("error")
                        && !low.contains("failed")
                        && !low.contains("failed to detect");
                    let mut text = out.text;
                    if text.trim().is_empty() {
                        text = if ok {
                            "Device detected".to_string()
                        } else {
                            format!("Code de sortie : {}", out.code)
                        };
                    }
                    (ok, text)
                }
                HeimdallAction::CloseScreen => {
                    let out = flash::heimdall_close_pc_screen(no_reboot);
                    let low = out.text.to_lowercase();
                    let ok = out.code == 0
                        && !out.timed_out
                        && !low.contains("error")
                        && !low.contains("failed");
                    let mut text = out.text;
                    if text.trim().is_empty() && ok {
                        text = "Écran PC fermé.".to_string();
                    } else if text.trim().is_empty() {
                        text = format!("Code de sortie : {}", out.code);
                    }
                    (ok, text)
                }
                HeimdallAction::Info => {
                    let out = flash::heimdall_info();
                    let mut text = out.text;
                    if text.trim().is_empty() {
                        text = format!("Code de sortie : {}", out.code);
                    }
                    (out.code == 0 && !out.timed_out, text)
                }
                HeimdallAction::Flash => unreachable!(),
            };
            let _ = tx.send(Msg::HeimdallDone { title, ok, output });
            ctx.request_repaint();
        });
    }

    fn start_flash(&mut self, ctx: &egui::Context) {
        let Some(img) = self.flash_img.clone() else {
            return;
        };
        let Some(serial) = self
            .selected
            .clone()
            .or_else(|| self.flash_fastboot.first().cloned())
        else {
            return;
        };
        let mode = self.flash_mode;
        let backend = if self
            .selected_device()
            .map(|d| d.is_heimdall())
            .unwrap_or(false)
        {
            FlashBackend::Heimdall
        } else {
            FlashBackend::Fastboot
        };
        let slot = self
            .flash_diag
            .as_ref()
            .filter(|d| d.serial == serial)
            .map(|d| d.slot.clone())
            .unwrap_or_default();
        let partition = if backend == FlashBackend::Heimdall {
            flash::effective_heimdall_partition(&self.flash_partition)
        } else {
            flash::effective_partition(&self.flash_partition, &slot)
        };
        let partition_size = self
            .flash_diag
            .as_ref()
            .filter(|d| d.serial == serial && partition == d.partition)
            .and_then(|d| d.partition_size);
        let backup_path = flash::default_backup_path(&serial, &partition);
        let heimdall_pit = if backend == FlashBackend::Heimdall {
            let p = self.heimdall_pit_path.trim();
            if p.is_empty() {
                None
            } else {
                Some(PathBuf::from(p))
            }
        } else {
            None
        };
        let hf_no_reboot = self.heimdall_no_reboot;
        let hf_resume = self.heimdall_resume;
        let hf_skip_size_check = self.heimdall_skip_size_check;
        let hf_tflash = self.heimdall_tflash;
        let hf_repartition = self.heimdall_repartition;
        self.flash_running = true;
        self.flash_done = None;
        self.flash_log.clear();
        self.flash_confirm = false;
        self.flash_agree = false;
        self.flash_slot = slot.clone();
        self.flash_run_mode = mode;
        self.flash_run_backend = backend;
        let backup_on = self.flash_backup
            && mode == FlashMode::Flash
            && backend == FlashBackend::Fastboot;
        self.flash_steps = (0..flash::step_titles(mode, backend).len())
            .map(|_| FlashStepItem {
                state: None,
                detail: String::new(),
            })
            .collect();
        let req = FlashRequest {
            mode,
            backend,
            serial,
            slot,
            partition,
            partition_size,
            image: img.path.clone(),
            image_name: img.name.clone(),
            do_backup: backup_on,
            backup_path,
            heimdall_pit,
            heimdall_no_reboot: hf_no_reboot,
            heimdall_resume: hf_resume,
            heimdall_skip_size_check: hf_skip_size_check,
            heimdall_tflash: hf_tflash,
            heimdall_repartition: hf_repartition,
        };
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut emit = |ev: FlashEvent| {
                let _ = tx.send(Msg::FlashEvent(ev));
                ctx.request_repaint();
            };
            flash::run_flash(&req, &mut emit);
        });
    }

    fn ui_flash(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        self.ui_flash_workspace(ui, ctx, false);
    }

    fn ui_heimdall(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        let hf = self.devices.iter().find(|d| d.is_heimdall()).cloned();
        if let Some(dev) = hf {
            if self.selected.as_deref() != Some(dev.serial.as_str()) {
                self.selected = Some(dev.serial.clone());
                self.info = None;
                self.info_for = None;
                self.flash_diag = None;
                self.flash_diag_for = None;
                self.flash_diag_loading = false;
            }
            self.ui_flash_workspace(ui, ctx, true);
            return;
        }

        let mut refresh = false;
        let w = ui.available_width().min(760.0);
        let inner = (w - 52.0).max(200.0);
        ScrollArea::vertical()
            .id_salt("heimdall_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(w);
                egui::Frame::new()
                    .fill(pal.surface_container_low)
                    .corner_radius(32.0)
                    .inner_margin(Margin::symmetric(26, 22))
                    .show(ui, |ui| {
                        ui.set_width(inner);
                        ui.horizontal(|ui| {
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                            ui.painter()
                                .circle_filled(r.center(), 32.0, pal.tertiary_container);
                            ui.painter().text(
                                r.center(),
                                Align2::CENTER_CENTER,
                                ic::DOWNLOAD,
                                theme::icons(30.0),
                                pal.on_tertiary_container,
                            );
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                tr_label(ui, 
                                    tr_rich("Heimdall indisponible")
                                        .font(theme::bold(21.0))
                                        .color(pal.on_surface),
                                );
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(
                                            "Cette catégorie fonctionne seulement quand un téléphone Samsung est en mode Download et que Heimdall le détecte.",
                                        )
                                        .font(theme::regular(13.0))
                                        .color(pal.on_surface_variant),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                        ui.add_space(14.0);
                        widgets::divider(ui, pal.outline_variant, inner);
                        ui.add_space(12.0);
                        tr_label(ui, 
                            tr_rich("Comment passer en mode Download")
                                .font(theme::medium(15.5))
                                .color(pal.on_surface),
                        );
                        ui.add_space(4.0);
                        for line in [
                            "1. Éteignez complètement le téléphone.",
                            "2. Maintenez Volume Bas + Marche/Arrêt, puis confirmez avec Volume Haut (ou branchez le câble USB en maintenant Volume Bas).",
                            "3. Branchez le câble USB au PC et attendez la détection.",
                        ] {
                            ui.add(
                                tr_egui_label(
                                    tr_rich(line)
                                        .font(theme::regular(13.0))
                                        .color(pal.on_surface_variant),
                                )
                                .wrap(),
                            );
                            ui.add_space(2.0);
                        }
                        ui.add_space(12.0);
                        egui::Frame::new()
                            .fill(pal.error_container)
                            .corner_radius(20.0)
                            .inner_margin(Margin::symmetric(16, 12))
                            .show(ui, |ui| {
                                ui.set_width((inner - 32.0).max(160.0));
                                tr_label(ui, 
                                    tr_rich("Support Heimdall : non détecté")
                                        .font(theme::medium(13.5))
                                        .color(pal.on_error_container),
                                );
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(
                                            "Aucun appareil n'est détecté en mode Download par Heimdall. Si le téléphone est déjà en mode Download et reste absent après actualisation, il n'est pas supporté par Heimdall (ou les droits USB Samsung manquent).",
                                        )
                                        .font(theme::regular(12.5))
                                        .color(pal.on_error_container),
                                    )
                                    .wrap(),
                                );
                            });
                        ui.add_space(12.0);
                        ui.add(
                            tr_egui_label(
                                tr_rich(
                                    "Le flashage d'une partition PIT, le boot temporaire et la sauvegarde ne sont disponibles que pour un téléphone détecté par Heimdall.",
                                )
                                .font(theme::regular(12.0))
                                .color(pal.on_surface_variant),
                            )
                            .wrap(),
                        );
                        ui.add_space(10.0);
                        if widgets::pill_button(
                            ui,
                            &pal,
                            Vec2::new(200.0, 44.0),
                            Some(ic::REFRESH),
                            "Actualiser la détection",
                            pal.primary,
                            pal.on_primary,
                            true,
                        )
                        .clicked()
                        {
                            refresh = true;
                        }
                    });
            });
        if refresh {
            spawn_refresh(self.tx.clone(), ctx.clone());
        }
    }

    // ------------------------------------------------------------------ odin

    fn odin_sync_tar(&mut self) {
        let slots: Vec<(String, String)> = self
            .odin_slots
            .iter()
            .filter(|s| !s.path.trim().is_empty())
            .map(|s| (s.label.to_string(), s.path.trim().to_string()))
            .collect();
        let sig = slots
            .iter()
            .map(|(a, b)| format!("{a}:{b}"))
            .collect::<Vec<_>>()
            .join("|");
        if sig != self.odin_tar_sig {
            self.odin_tar_sig = sig;
            self.odin_tar_members = odin::tar_member_list(&slots);
        }
    }

    fn odin_start_job(&mut self, job: OdinJob, ctx: &egui::Context, title: &str) {
        if self.odin_busy {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.odin_busy = true;
        self.odin_cancel = Some(cancel.clone());
        self.odin_last_ok = None;
        self.odin_stopped = false;
        self.odin_result_text = "Démarrage…".to_string();
        self.odin_progress_part.clear();
        self.odin_progress_done = 0;
        self.odin_progress_total = 0;
        if self.odin_log.len() >= 400 {
            self.odin_log.remove(0);
        }
        self.odin_log.push(format!("=== {title} ==="));
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut emit = |ev: OdinEvent| {
                let _ = tx.send(Msg::OdinEvent(ev));
                ctx.request_repaint();
            };
            odin::run_job(job, cancel, &mut emit);
        });
    }

    fn odin_dump_pit(&mut self, ctx: &egui::Context) {
        let Some(port) = self.odin_port.clone() else {
            self.toast_error("Aucun port Odin sélectionné.");
            return;
        };
        let mut save = self.odin_pit_dump_path.trim().to_string();
        if save.is_empty() {
            save = odin::default_pit_save_path().to_string_lossy().to_string();
            self.odin_pit_dump_path = save.clone();
        }
        let job = OdinJob::DumpPit {
            port,
            save_path: PathBuf::from(save),
        };
        self.odin_start_job(job, ctx, "Dump PIT");
    }

    fn odin_flash_pit(&mut self, ctx: &egui::Context) {
        let Some(port) = self.odin_port.clone() else {
            self.toast_error("Aucun port Odin sélectionné.");
            return;
        };
        let path = self.odin_pit_path.trim().to_string();
        if !self.odin_pit_enabled || path.is_empty() {
            self.toast_error("Cochez PIT et choisissez un fichier .pit.");
            return;
        }
        let job = OdinJob::FlashPit {
            port,
            pit_path: PathBuf::from(path),
            reboot: self.odin_reboot,
        };
        self.odin_start_job(job, ctx, "Flash PIT");
    }

    fn odin_start_flash(&mut self, ctx: &egui::Context) {
        let Some(port) = self.odin_port.clone() else {
            self.toast_error("Aucun port Odin sélectionné.");
            return;
        };
        let mut items: Vec<odin::FlashItem> = Vec::new();
        for slot in &self.odin_slots {
            if !slot.enabled {
                continue;
            }
            let raw = slot.path.trim();
            if raw.is_empty() {
                self.toast_error(format!("Choisissez un fichier pour {}.", slot.label));
                return;
            }
            let p = PathBuf::from(raw);
            if !p.exists() {
                self.toast_error(format!("Fichier introuvable : {raw}"));
                return;
            }
            let mut selected_members = Vec::new();
            if odin::is_tar_like(&p) {
                let slot_path = raw.to_string();
                for m in &self.odin_tar_members {
                    if m.0 == slot.label
                        && m.1 == slot_path
                        && !self.odin_tar_unchecked.contains(&odin_member_key(m))
                    {
                        selected_members.push(m.2.clone());
                    }
                }
                if selected_members.is_empty() {
                    self.toast_error(format!("Aucun membre TAR sélectionné pour {}.", slot.label));
                    return;
                }
            }
            items.push(odin::FlashItem {
                file_path: p,
                selected_members,
                partition_name: None,
            });
        }
        if items.is_empty() {
            self.toast_error("Ajoutez au moins un fichier BL, AP, CP, CSC ou USERDATA.");
            return;
        }
        if self.odin_pit_enabled && !self.odin_pit_path.trim().is_empty() {
            if self.odin_log.len() >= 400 {
                self.odin_log.remove(0);
            }
            self.odin_log.push(
                "Note : case PIT cochée — utilisez Flash PIT avant Start si un repartitionnement est nécessaire."
                    .to_string(),
            );
        }
        let options = odin::FlashOptions {
            reboot: self.odin_reboot,
            efs_clear: self.odin_efs_clear,
            ..Default::default()
        };
        let job = OdinJob::FlashImages {
            port,
            items,
            options,
            reboot_recovery: self.odin_recovery,
        };
        self.odin_start_job(job, ctx, "Flash images");
    }

    fn odin_reset(&mut self) {
        for s in &mut self.odin_slots {
            s.enabled = false;
            s.path.clear();
        }
        self.odin_pit_enabled = false;
        self.odin_pit_path.clear();
        self.odin_parts.clear();
        self.odin_tar_members.clear();
        self.odin_tar_unchecked.clear();
        self.odin_tar_sig.clear();
        self.odin_progress_part.clear();
        self.odin_progress_done = 0;
        self.odin_progress_total = 0;
        self.odin_last_ok = None;
        self.odin_stopped = false;
        self.odin_result_text.clear();
        if self.odin_log.len() >= 400 {
            self.odin_log.remove(0);
        }
        self.odin_log.push("Formulaire réinitialisé.".to_string());
    }

    fn ui_odin(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        if self.odin_ports.is_empty() {
            self.ui_odin_unavailable(ui, ctx);
            return;
        }
        let selected_ok = self
            .odin_port
            .as_deref()
            .map(|p| self.odin_ports.iter().any(|d| d.port == p))
            .unwrap_or(false);
        if !selected_ok {
            self.odin_port = self.odin_ports.first().map(|d| d.port.clone());
        }
        self.odin_sync_tar();
        let avail_w = ui.available_width();
        let avail_h = ui.available_height();
        let gap = 18.0;
        let left_w = ((avail_w - gap) * 0.42).clamp(320.0, 440.0);
        let right_w = (avail_w - gap - left_w).max(360.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    self.ui_flash_browser(ui, left_w, avail_h);
                },
            );
            ui.add_space(gap - 8.0);
            ui.allocate_ui_with_layout(
                Vec2::new(right_w, avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(right_w);
                    ScrollArea::vertical()
                        .id_salt("odin_panel_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(right_w - 6.0);
                            self.ui_odin_panel(ui, ctx, right_w - 6.0);
                        });
                },
            );
        });
    }

    fn ui_odin_unavailable(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        let mut refresh = false;
        let w = ui.available_width().min(760.0);
        let inner = (w - 52.0).max(200.0);
        ScrollArea::vertical()
            .id_salt("odin_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(w);
                egui::Frame::new()
                    .fill(pal.surface_container_low)
                    .corner_radius(32.0)
                    .inner_margin(Margin::symmetric(26, 22))
                    .show(ui, |ui| {
                        ui.set_width(inner);
                        ui.horizontal(|ui| {
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                            ui.painter()
                                .circle_filled(r.center(), 32.0, pal.tertiary_container);
                            ui.painter().text(
                                r.center(),
                                Align2::CENTER_CENTER,
                                ic::USB,
                                theme::icons(30.0),
                                pal.on_tertiary_container,
                            );
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                tr_label(ui, 
                                    tr_rich("Odin indisponible")
                                        .font(theme::bold(21.0))
                                        .color(pal.on_surface),
                                );
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(
                                            "Cette catégorie fonctionne seulement quand un téléphone Samsung est en mode Download et qu'un port série Odin est détecté sur le PC.",
                                        )
                                        .font(theme::regular(13.0))
                                        .color(pal.on_surface_variant),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                        ui.add_space(14.0);
                        widgets::divider(ui, pal.outline_variant, inner);
                        ui.add_space(12.0);
                        tr_label(ui, 
                            tr_rich("Comment passer en mode Download")
                                .font(theme::medium(15.5))
                                .color(pal.on_surface),
                        );
                        ui.add_space(4.0);
                        for line in [
                            "1. Éteignez complètement le téléphone.",
                            "2. Maintenez Volume Bas + Marche/Arrêt, puis confirmez avec Volume Haut (ou branchez le câble USB en maintenant Volume Bas).",
                            "3. Branchez le câble USB au PC et attendez la détection du port série (/dev/ttyACM*).",
                        ] {
                            ui.add(
                                tr_egui_label(
                                    tr_rich(line)
                                        .font(theme::regular(13.0))
                                        .color(pal.on_surface_variant),
                                )
                                .wrap(),
                            );
                            ui.add_space(2.0);
                        }
                        ui.add_space(12.0);
                        egui::Frame::new()
                            .fill(pal.error_container)
                            .corner_radius(20.0)
                            .inner_margin(Margin::symmetric(16, 12))
                            .show(ui, |ui| {
                                ui.set_width((inner - 32.0).max(160.0));
                                tr_label(ui, 
                                    tr_rich("Port série Odin : non détecté")
                                        .font(theme::medium(13.5))
                                        .color(pal.on_error_container),
                                );
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(
                                            "Aucun port /dev/ttyACM* ou /dev/ttyUSB* n'est présent. Si le téléphone est en mode Download et reste absent après actualisation, vérifiez le pilote cdc_acm et les droits d'accès au port série.",
                                        )
                                        .font(theme::regular(12.5))
                                        .color(pal.on_error_container),
                                    )
                                    .wrap(),
                                );
                            });
                        ui.add_space(10.0);
                        if widgets::pill_button(
                            ui,
                            &pal,
                            Vec2::new(200.0, 44.0),
                            Some(ic::REFRESH),
                            "Actualiser la détection",
                            pal.primary,
                            pal.on_primary,
                            true,
                        )
                        .clicked()
                        {
                            refresh = true;
                        }
                    });
            });
        if refresh {
            spawn_refresh(self.tx.clone(), ctx.clone());
        }
    }

    fn ui_odin_panel(&mut self, ui: &mut Ui, ctx: &egui::Context, width: f32) {
        let pal = self.pal.clone();
        let inner_w = (width - 36.0).max(220.0);
        let busy = self.odin_busy;
        let ports = self.odin_ports.clone();
        let selected_port = self.odin_port.clone().unwrap_or_default();
        let mut select_port: Option<String> = None;
        let mut refresh_ports = false;
        let mut slots = self.odin_slots.clone();
        let mut pit_enabled = self.odin_pit_enabled;
        let mut pit_path = self.odin_pit_path.clone();
        let mut browse_target = self.odin_browse_target;
        let mut dump_path = self.odin_pit_dump_path.clone();
        let mut reboot = self.odin_reboot;
        let mut recovery = self.odin_recovery;
        let mut efs_clear = self.odin_efs_clear;
        let tar_members = self.odin_tar_members.clone();
        let mut tar_unchecked = self.odin_tar_unchecked.clone();
        let parts = self.odin_parts.clone();
        let log = self.odin_log.clone();
        let progress_part = self.odin_progress_part.clone();
        let progress_done = self.odin_progress_done;
        let progress_total = self.odin_progress_total;
        let last_ok = self.odin_last_ok;
        let stopped = self.odin_stopped;
        let result_text = self.odin_result_text.clone();
        let mut do_start = false;
        let mut do_stop = false;
        let mut do_reset = false;
        let mut do_dump_pit = false;
        let mut do_flash_pit = false;

        spec_card(ui, &pal, width, ic::USB, "Port Odin", |ui| {
            ui.horizontal_wrapped(|ui| {
                for d in &ports {
                    let sel = selected_port == d.port;
                    let (bg, fg) = if sel {
                        (pal.primary, pal.on_primary)
                    } else {
                        (pal.surface_container_highest, pal.on_surface)
                    };
                    if widgets::chip(ui, bg, fg, &d.port, true)
                        .on_hover_text(&d.description)
                        .clicked()
                    {
                        select_port = Some(d.port.clone());
                    }
                }
            });
            if let Some(dev) = ports.iter().find(|d| d.port == selected_port) {
                ui.add_space(4.0);
                kv(ui, &pal, inner_w, "Appareil", &dev.description);
                kv(
                    ui,
                    &pal,
                    inner_w,
                    "USB",
                    format!(
                        "{:04x}:{:04x}{}",
                        dev.vendor_id,
                        dev.product_id,
                        if dev.manufacturer.is_empty() {
                            String::new()
                        } else {
                            format!(" · {}", dev.manufacturer)
                        }
                    ),
                );
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let (status, dot) = if busy {
                    ("Travail en cours…", pal.warning)
                } else if stopped {
                    ("Arrêté", pal.error)
                } else if last_ok == Some(true) {
                    ("Terminé", pal.online)
                } else if last_ok == Some(false) {
                    ("Erreur", pal.error)
                } else if !selected_port.is_empty() {
                    ("Port prêt", pal.online)
                } else {
                    ("Aucun port", pal.error)
                };
                widgets::status_chip(
                    ui,
                    pal.surface_container_highest,
                    pal.on_surface,
                    dot,
                    status,
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::pill_button(
                        ui,
                        &pal,
                        Vec2::new(124.0, 36.0),
                        Some(ic::REFRESH),
                        "Actualiser",
                        pal.surface_container_highest,
                        pal.on_surface,
                        !busy,
                    )
                    .clicked()
                    {
                        refresh_ports = true;
                    }
                });
            });
        });

        ui.add_space(10.0);
        spec_card(ui, &pal, width, ic::SYSTEM_UPDATE, "Firmware", |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                for i in 0..slots.len() {
                    egui::Frame::new()
                        .fill(pal.surface_container_lowest)
                        .corner_radius(16.0)
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_width((inner_w - 20.0).max(120.0));
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut slots[i].enabled, "")
                                    .on_hover_text(i18n::tr("Inclure ce slot dans le flash"));
                                ui.add_sized(
                                    [58.0, 28.0],
                                    tr_egui_label(
                                        tr_rich(slots[i].label)
                                            .font(theme::bold(12.5))
                                            .color(pal.on_surface),
                                    ),
                                );
                                let slot_on = slots[i].enabled;
                                ui.add_enabled_ui(slot_on, |ui| {
                                    let field_w = (ui.available_width() - 92.0).max(80.0);
                                    egui::Frame::new()
                                        .fill(pal.surface_container_highest)
                                        .corner_radius(12.0)
                                        .inner_margin(Margin::symmetric(8, 2))
                                        .show(ui, |ui| {
                                            ui.set_width((field_w - 16.0).max(60.0));
                                            ui.add(
                                                egui::TextEdit::singleline(&mut slots[i].path)
                                                    .font(mono(11.5))
                                                    .frame(egui::Frame::NONE)
                                                    .desired_width(field_w - 16.0)
                                                    .hint_text(
                                                        tr_rich("Firmware .tar.md5 / .img / .lz4…")
                                                            .font(theme::regular(11.5))
                                                            .color(theme::with_alpha(
                                                                pal.on_surface_variant,
                                                                160,
                                                            )),
                                                    )
                                                    .text_color(pal.on_surface)
                                                    .margin(Margin::symmetric(2, 7)),
                                            );
                                        });
                                    if widgets::pill_button(
                                        ui,
                                        &pal,
                                        Vec2::new(82.0, 34.0),
                                        None,
                                        "Parcourir",
                                        pal.surface_container_highest,
                                        pal.on_surface,
                                        slot_on && !busy,
                                    )
                                    .clicked()
                                    {
                                        browse_target = OdinBrowseTarget::Slot(i);
                                    }
                                });
                            });
                        });
                    ui.add_space(4.0);
                }
                egui::Frame::new()
                    .fill(pal.surface_container_lowest)
                    .corner_radius(16.0)
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width((inner_w - 20.0).max(120.0));
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut pit_enabled, "")
                                .on_hover_text(i18n::tr("Inclure le fichier PIT"));
                            ui.add_sized(
                                [58.0, 28.0],
                                tr_egui_label(
                                    tr_rich("PIT")
                                        .font(theme::bold(12.5))
                                        .color(pal.on_surface),
                                ),
                            );
                            ui.add_enabled_ui(pit_enabled, |ui| {
                                let field_w = (ui.available_width() - 92.0).max(80.0);
                                egui::Frame::new()
                                    .fill(pal.surface_container_highest)
                                    .corner_radius(12.0)
                                    .inner_margin(Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        ui.set_width((field_w - 16.0).max(60.0));
                                        ui.add(
                                            egui::TextEdit::singleline(&mut pit_path)
                                                .font(mono(11.5))
                                                .frame(egui::Frame::NONE)
                                                .desired_width(field_w - 16.0)
                                                .hint_text(
                                                    tr_rich("Fichier .pit…")
                                                        .font(theme::regular(11.5))
                                                        .color(theme::with_alpha(
                                                            pal.on_surface_variant,
                                                            160,
                                                        )),
                                                )
                                                .text_color(pal.on_surface)
                                                .margin(Margin::symmetric(2, 7)),
                                        );
                                    });
                                if widgets::pill_button(
                                    ui,
                                    &pal,
                                    Vec2::new(82.0, 34.0),
                                    None,
                                    "Parcourir",
                                    pal.surface_container_highest,
                                    pal.on_surface,
                                    pit_enabled && !busy,
                                )
                                .clicked()
                                {
                                    browse_target = OdinBrowseTarget::Pit;
                                }
                            });
                        });
                    });
                ui.add_space(8.0);
                tr_label(ui, 
                    tr_rich("Sortie Dump PIT")
                        .font(theme::medium(12.0))
                        .color(pal.on_surface_variant),
                );
                ui.add_space(2.0);
                pit_path_field(ui, &pal, inner_w, &mut dump_path, "Destination du fichier .pit");
            });
        });

        ui.add_space(10.0);
        spec_card(ui, &pal, width, ic::SECURITY, "Options", |ui| {
            widgets::switch_row(
                ui,
                &pal,
                inner_w,
                "Auto reboot",
                "Redémarrer le téléphone après le flash",
                &mut reboot,
            );
            widgets::switch_row(
                ui,
                &pal,
                inner_w,
                "Reboot to recovery",
                "Redémarrer en mode Recovery à la fin",
                &mut recovery,
            );
            widgets::switch_row(
                ui,
                &pal,
                inner_w,
                "EFS clear",
                "Effacer EFS pendant le flash (risque élevé)",
                &mut efs_clear,
            );
        });

        ui.add_space(10.0);
        spec_card(ui, &pal, width, ic::FLASH_ON, "Actions", |ui| {
            let pct = if progress_total > 0 {
                (progress_done as f32 / progress_total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let prog_label = if busy && progress_total > 0 {
                format!(
                    "{} — {} / {} ({} %)",
                    if progress_part.is_empty() {
                        "Traitement"
                    } else {
                        progress_part.as_str()
                    },
                    odin::file_size_text(progress_done),
                    odin::file_size_text(progress_total),
                    (pct * 100.0).round() as u32
                )
            } else if !result_text.is_empty() {
                result_text.clone()
            } else {
                "Prêt".to_string()
            };
            ui.add(
                tr_egui_label(
                    tr_rich(prog_label)
                        .font(theme::medium(12.5))
                        .color(pal.on_surface_variant),
                )
                .wrap(),
            );
            ui.add_space(6.0);
            let bar_w = (inner_w - 4.0).max(100.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 10.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, 5.0, pal.surface_container_highest);
            if pct > 0.0 {
                let fill = egui::Rect::from_min_size(
                    rect.min,
                    Vec2::new(bar_w * pct, 10.0),
                );
                ui.painter().rect_filled(fill, 5.0, pal.primary);
            }
            ui.add_space(10.0);
            let has_port = !selected_port.is_empty();
            let has_slot = slots
                .iter()
                .any(|s| s.enabled && !s.path.trim().is_empty());
            let pit_ready = pit_enabled && !pit_path.trim().is_empty();
            ui.horizontal_wrapped(|ui| {
                if widgets::pill_button(
                    ui,
                    &pal,
                    Vec2::new(124.0, 42.0),
                    Some(ic::DOWNLOAD),
                    "Dump PIT",
                    pal.primary_container,
                    pal.on_primary_container,
                    !busy && has_port,
                )
                .clicked()
                {
                    do_dump_pit = true;
                }
                if widgets::pill_button(
                    ui,
                    &pal,
                    Vec2::new(128.0, 42.0),
                    Some(ic::SYSTEM_UPDATE),
                    "Flash PIT",
                    pal.secondary_container,
                    pal.on_secondary_container,
                    !busy && has_port && pit_ready,
                )
                .clicked()
                {
                    do_flash_pit = true;
                }
                if widgets::pill_button(
                    ui,
                    &pal,
                    Vec2::new(140.0, 42.0),
                    Some(ic::FLASH_ON),
                    "Start Flash",
                    pal.primary,
                    pal.on_primary,
                    !busy && has_port && (has_slot || pit_ready),
                )
                .clicked()
                {
                    do_start = true;
                }
                if widgets::pill_button(
                    ui,
                    &pal,
                    Vec2::new(112.0, 42.0),
                    Some(ic::STOP),
                    "Stop",
                    pal.error,
                    pal.on_error,
                    busy,
                )
                .clicked()
                {
                    do_stop = true;
                }
                if widgets::pill_button(
                    ui,
                    &pal,
                    Vec2::new(108.0, 42.0),
                    Some(ic::DELETE_SWEEP),
                    "Reset",
                    pal.surface_container_highest,
                    pal.on_surface,
                    !busy,
                )
                .clicked()
                {
                    do_reset = true;
                }
            });
        });

        ui.add_space(10.0);
        spec_card(ui, &pal, width, ic::DATA_OBJECT, "Membres TAR", |ui| {
            if tar_members.is_empty() {
                ui.add(
                    tr_egui_label(
                        tr_rich(
                            "Aucun archive TAR sélectionnée. Cocher un slot BL/AP/CP/CSC/USERDATA avec un fichier .tar, .tar.md5 ou .md5 pour choisir les membres à écrire.",
                        )
                        .font(theme::regular(12.5))
                        .color(pal.on_surface_variant),
                    )
                    .wrap(),
                );
            } else {
                let mut all_checked = tar_members
                    .iter()
                    .all(|m| !tar_unchecked.contains(&odin_member_key(m)));
                if ui
                    .add_enabled(
                        !busy,
                        egui::Checkbox::new(&mut all_checked, i18n::tr("Tout sélectionner")),
                    )
                    .changed()
                {
                    if all_checked {
                        tar_unchecked.clear();
                    } else {
                        for m in &tar_members {
                            tar_unchecked.insert(odin_member_key(m));
                        }
                    }
                }
                ui.add_space(2.0);
                ScrollArea::vertical()
                    .id_salt("odin_tar_members")
                    .max_height(170.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for m in &tar_members {
                            let key = odin_member_key(m);
                            let mut checked = !tar_unchecked.contains(&key);
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(!busy, egui::Checkbox::new(&mut checked, ""))
                                    .changed()
                                {
                                    if checked {
                                        tar_unchecked.remove(&key);
                                    } else {
                                        tar_unchecked.insert(key.clone());
                                    }
                                }
                                let text_w = (ui.available_width() - 64.0).max(80.0);
                                ui.add_sized(
                                    [text_w, 20.0],
                                    tr_egui_label(
                                        tr_rich(format!("{} · {}", m.0, m.2))
                                            .font(mono(11.0))
                                            .color(pal.on_surface),
                                    )
                                    .truncate(),
                                );
                                tr_label(ui, 
                                    tr_rich(odin::file_size_text(m.3))
                                        .font(theme::regular(11.0))
                                        .color(pal.on_surface_variant),
                                );
                            });
                        }
                    });
            }
        });

        ui.add_space(10.0);
        spec_card(ui, &pal, width, ic::MEMORY, "Partitions", |ui| {
            if parts.is_empty() {
                ui.add(
                    tr_egui_label(
                        tr_rich(
                            "Aucune table de partitions. Dump PIT pour l'afficher, ou Start Flash pour la lire depuis le téléphone.",
                        )
                        .font(theme::regular(12.5))
                        .color(pal.on_surface_variant),
                    )
                    .wrap(),
                );
            } else {
                let cols: [(&str, f32); 5] = [
                    ("ID", 26.0),
                    ("Nom", 88.0),
                    ("Fichier", 112.0),
                    ("Start", 42.0),
                    ("Blocs", 54.0),
                ];
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (label, w) in cols {
                        ui.add_sized(
                            [w, 18.0],
                            tr_egui_label(
                                tr_rich(label)
                                    .font(theme::bold(10.5))
                                    .color(pal.on_surface_variant),
                            )
                            .truncate(),
                        );
                    }
                });
                ui.add_space(2.0);
                ScrollArea::vertical()
                    .id_salt("odin_partitions")
                    .max_height(190.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for p in &parts {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let vals = [
                                    p.id.to_string(),
                                    p.name.clone(),
                                    p.file_name.clone(),
                                    p.block_size.to_string(),
                                    p.block_count.to_string(),
                                ];
                                for ((_, w), v) in cols.iter().zip(vals.iter()) {
                                    ui.add_sized(
                                        [*w, 18.0],
                                        tr_egui_label(
                                            tr_rich(v)
                                                .font(mono(10.5))
                                                .color(pal.on_surface),
                                        )
                                        .truncate(),
                                    );
                                }
                            });
                        }
                    });
            }
        });

        ui.add_space(10.0);
        spec_card(ui, &pal, width, ic::TERMINAL, "Activité", |ui| {
            egui::Frame::new()
                .fill(pal.surface_container_lowest)
                .corner_radius(16.0)
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width((inner_w - 24.0).max(100.0));
                    ScrollArea::vertical()
                        .id_salt("odin_log")
                        .max_height(200.0)
                        .auto_shrink([false, false])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            if log.is_empty() {
                                tr_label(ui, 
                                    tr_rich("Aucune activité pour le moment.")
                                        .font(mono(11.0))
                                        .color(pal.on_surface_variant),
                                );
                            }
                            for line in &log {
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(line)
                                            .font(mono(11.0))
                                            .color(pal.on_surface_variant),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                });
        });

        if let Some(p) = select_port {
            self.odin_port = Some(p);
        }
        if refresh_ports {
            let list = odin::list_ports();
            let ports: Vec<String> = list.iter().map(|d| d.port.clone()).collect();
            self.odin_ports = list;
            let still = self
                .odin_port
                .as_deref()
                .map(|p| ports.iter().any(|x| x == p))
                .unwrap_or(false);
            if !still {
                self.odin_port = ports.first().cloned();
            }
        }
        if slots != self.odin_slots {
            let changed = slots
                .iter()
                .zip(self.odin_slots.iter())
                .any(|(a, b)| a.enabled != b.enabled || a.path.trim() != b.path.trim());
            self.odin_slots = slots;
            if changed {
                self.odin_sync_tar();
            }
        }
        self.odin_pit_enabled = pit_enabled;
        self.odin_pit_path = pit_path;
        self.odin_browse_target = browse_target;
        self.odin_pit_dump_path = dump_path;
        self.odin_reboot = reboot;
        self.odin_recovery = recovery;
        self.odin_efs_clear = efs_clear;
        self.odin_tar_unchecked = tar_unchecked;
        if do_stop {
            if let Some(flag) = &self.odin_cancel {
                flag.store(true, Ordering::SeqCst);
            }
            if self.odin_log.len() >= 400 {
                self.odin_log.remove(0);
            }
            self.odin_log.push("Arrêt demandé…".to_string());
        }
        if do_reset {
            self.odin_reset();
        }
        if do_dump_pit {
            self.odin_dump_pit(ctx);
        }
        if do_flash_pit {
            self.odin_confirm = Some(OdinConfirm::FlashPit);
        }
        if do_start {
            let has_slot = self
                .odin_slots
                .iter()
                .any(|s| s.enabled && !s.path.trim().is_empty());
            if !has_slot && self.odin_pit_enabled && !self.odin_pit_path.trim().is_empty() {
                self.odin_confirm = Some(OdinConfirm::FlashPit);
            } else {
                self.odin_confirm = Some(OdinConfirm::Flash);
            }
        }
    }

    fn ui_flash_workspace(&mut self, ui: &mut Ui, ctx: &egui::Context, heimdall_only: bool) {
        if !self.flash_running {
            self.maybe_fetch_flash_diag(ctx, false);
            self.maybe_fetch_fastboot_support(ctx, false);
        }
        let avail_w = ui.available_width();
        let avail_h = ui.available_height();
        let gap = 18.0;
        let left_w = ((avail_w - gap) * 0.42).clamp(320.0, 440.0);
        let right_w = (avail_w - gap - left_w).max(360.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    self.ui_flash_browser(ui, left_w, avail_h);
                },
            );
            ui.add_space(gap - 8.0);
            ui.allocate_ui_with_layout(
                Vec2::new(right_w, avail_h),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(right_w);
                    ScrollArea::vertical()
                        .id_salt("flash_panel_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(right_w - 6.0);
                            self.ui_flash_panel(ui, ctx, right_w - 6.0, heimdall_only);
                        });
                },
            );
        });
    }

    fn ui_flash_browser(&mut self, ui: &mut Ui, width: f32, height: f32) {
        let pal = self.pal.clone();
        let inner_w = (width - 36.0).max(120.0);
        let mut refresh = false;
        let mut go_up = false;
        let mut jump: Option<PathBuf> = None;
        let mut navigate: Option<PathBuf> = None;
        let mut pick: Option<PathBuf> = None;
        let selected_path: Option<PathBuf> = self
            .flash_img
            .as_ref()
            .map(|i| i.path.clone())
            .or_else(|| self.flash_img_pending.clone());
        let pit_selected = if self.heimdall_pit_path.trim().is_empty() {
            None
        } else {
            Some(self.heimdall_pit_path.trim().to_string())
        };
        let mut pit_pick: Option<PathBuf> = None;
        let mut odin_pick: Option<PathBuf> = None;
        let odin_target_selected: Option<String> = if self.screen == Screen::Odin {
            let p = match self.odin_browse_target {
                OdinBrowseTarget::Slot(i) => self
                    .odin_slots
                    .get(i)
                    .map(|s| s.path.trim().to_string())
                    .unwrap_or_default(),
                OdinBrowseTarget::Pit => self.odin_pit_path.trim().to_string(),
            };
            if p.is_empty() {
                None
            } else {
                Some(p)
            }
        } else {
            None
        };
        let odin_target_label = match self.odin_browse_target {
            OdinBrowseTarget::Slot(i) => self
                .odin_slots
                .get(i)
                .map(|s| s.label)
                .unwrap_or("BL"),
            OdinBrowseTarget::Pit => "PIT",
        };
        egui::Frame::new()
            .fill(pal.surface_container_low)
            .corner_radius(28.0)
            .inner_margin(Margin::symmetric(18, 16))
            .show(ui, |ui| {
                ui.set_width(inner_w);
                ui.horizontal(|ui| {
                    tr_label(ui, 
                        tr_rich(if self.screen == Screen::Odin {
                            "Choisir un fichier Odin"
                        } else {
                            "Choisir une image"
                        })
                            .font(theme::medium(18.0))
                            .color(pal.on_surface),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button(
                            ui,
                            &pal,
                            ic::REFRESH,
                            36.0,
                            Color32::TRANSPARENT,
                            pal.on_surface_variant,
                            pal.surface_container_high,
                            "Actualiser le dossier",
                        )
                        .clicked()
                        {
                            refresh = true;
                        }
                    });
                });
                ui.add_space(8.0);

                egui::Frame::new()
                    .fill(pal.surface_container_highest)
                    .corner_radius(18.0)
                    .inner_margin(Margin {
                        left: 4,
                        right: 12,
                        top: 4,
                        bottom: 4,
                    })
                    .show(ui, |ui| {
                        ui.set_width(inner_w - 16.0);
                        ui.horizontal(|ui| {
                            if widgets::icon_button(
                                ui,
                                &pal,
                                ic::ARROW_UPWARD,
                                34.0,
                                Color32::TRANSPARENT,
                                pal.on_surface_variant,
                                pal.surface_container_high,
                                "Dossier parent",
                            )
                            .clicked()
                            {
                                go_up = true;
                            }
                            tr_label(ui, 
                                tr_rich(ic::FOLDER_OPEN)
                                    .font(theme::icons(18.0))
                                    .color(pal.primary),
                            );
                            ui.add(
                                tr_egui_label(
                                    tr_rich(display_path(&self.flash_img_dir))
                                        .font(theme::regular(12.5))
                                        .color(pal.on_surface),
                                )
                                .truncate(),
                            );
                        });
                    });
                ui.add_space(8.0);

                let home = std::env::var("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|_| PathBuf::from("/"));
                let downloads = home.join("Downloads");
                ui.horizontal(|ui| {
                    if widgets::chip(
                        ui,
                        pal.surface_container_highest,
                        pal.on_surface,
                        "Accueil",
                        false,
                    )
                    .clicked()
                    {
                        jump = Some(home.clone());
                    }
                    if widgets::chip(
                        ui,
                        pal.surface_container_highest,
                        pal.on_surface,
                        "Téléchargements",
                        false,
                    )
                    .clicked()
                    {
                        jump = Some(downloads.clone());
                    }
                });
                if self.screen == Screen::Odin {
                    ui.add_space(6.0);
                    egui::Frame::new()
                        .fill(pal.primary_container)
                        .corner_radius(14.0)
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width((inner_w - 24.0).max(100.0));
                            ui.add(
                                tr_egui_label(
                                    tr_rich(format!(
                                        "Sélection pour : {odin_target_label} — cliquez un fichier .tar.md5, .tar, .md5, .img, .bin, .lz4 ou .pit"
                                    ))
                                    .font(theme::medium(12.0))
                                    .color(pal.on_primary_container),
                                )
                                .wrap(),
                            );
                        });
                }
                ui.add_space(8.0);

                let list_h = (height - 196.0).max(170.0);
                ScrollArea::vertical()
                    .id_salt("flash_img_files")
                    .max_height(list_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(inner_w - 12.0);
                        if let Some(err) = &self.flash_img_error {
                            ui.add(
                                tr_egui_label(
                                    tr_rich(err)
                                        .font(theme::regular(13.0))
                                        .color(pal.error),
                                )
                                .wrap(),
                            );
                        } else if self.flash_img_entries.is_empty() {
                            ui.add_space(14.0);
                            let empty_msg = if self.screen == Screen::Heimdall {
                                "Aucun dossier, fichier .img ou .pit dans ce dossier."
                            } else if self.screen == Screen::Odin {
                                "Aucun dossier ni fichier Odin (.tar.md5, .tar, .md5, .img, .bin, .lz4, .pit) dans ce dossier."
                            } else {
                                "Aucun dossier ni fichier .img dans ce dossier."
                            };
                            ui.add(
                                tr_egui_label(
                                    tr_rich(empty_msg)
                                        .font(theme::regular(13.0))
                                        .color(pal.on_surface_variant),
                                )
                                .wrap(),
                            );
                        }
                        let row_w = ui.available_width();
                        for item in &self.flash_img_entries {
                            let is_pit = !item.is_dir
                                && item
                                    .path
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .map(|e| e.eq_ignore_ascii_case("pit"))
                                    .unwrap_or(false);
                            let selected = if self.screen == Screen::Odin {
                                !item.is_dir
                                    && odin_target_selected.as_deref()
                                        == Some(item.path.to_string_lossy().as_ref())
                            } else if is_pit {
                                pit_selected.as_deref()
                                    == Some(item.path.to_string_lossy().as_ref())
                            } else {
                                !item.is_dir
                                    && selected_path.as_deref() == Some(item.path.as_path())
                            };
                            let (icon, subtitle, trailing) = if item.is_dir {
                                (
                                    ic::FOLDER,
                                    "Dossier".to_string(),
                                    (ic::CHEVRON_RIGHT, pal.on_surface_variant),
                                )
                            } else if is_pit {
                                let trail = if selected {
                                    (ic::CHECK_CIRCLE, pal.on_surface)
                                } else {
                                    (ic::RADIO_UNCHECKED, pal.outline)
                                };
                                (
                                    ic::DATA_OBJECT,
                                    format!("Fichier PIT · {}", format_size(item.size)),
                                    trail,
                                )
                            } else {
                                let trail = if selected {
                                    (ic::CHECK_CIRCLE, pal.on_surface)
                                } else {
                                    (ic::RADIO_UNCHECKED, pal.outline)
                                };
                                (ic::MEMORY, format_size(item.size), trail)
                            };
                            let resp = widgets::list_row(
                                ui,
                                &pal,
                                row_w,
                                46.0,
                                icon,
                                &item.name,
                                &subtitle,
                                Some(trailing),
                                selected,
                            );
                            if resp.clicked() {
                                if item.is_dir {
                                    navigate = Some(item.path.clone());
                                } else if self.screen == Screen::Odin {
                                    odin_pick = Some(item.path.clone());
                                } else if is_pit {
                                    pit_pick = Some(item.path.clone());
                                } else {
                                    pick = Some(item.path.clone());
                                }
                            }
                            ui.add_space(2.0);
                        }
                    });
            });
        if refresh {
            self.flash_refresh_dir();
        }
        if go_up {
            self.flash_go_up();
        }
        if let Some(p) = jump {
            self.flash_set_dir(p);
        }
        if let Some(p) = navigate {
            self.flash_set_dir(p);
        }
        if let Some(p) = odin_pick {
            let path = p.to_string_lossy().to_string();
            match self.odin_browse_target {
                OdinBrowseTarget::Slot(i) => {
                    if let Some(slot) = self.odin_slots.get_mut(i) {
                        slot.path = path;
                        slot.enabled = true;
                    }
                }
                OdinBrowseTarget::Pit => {
                    self.odin_pit_path = path;
                    self.odin_pit_enabled = true;
                }
            }
            self.odin_last_ok = None;
            self.odin_sync_tar();
        }
        if let Some(p) = pit_pick {
            self.heimdall_pit_path = p.to_string_lossy().to_string();
            self.heimdall_output.clear();
            self.heimdall_output_ok = None;
        }
        if let Some(p) = pick {
            let ctx = ui.ctx().clone();
            self.analyze_flash_image(&ctx, p);
        }
    }

    fn ui_flash_panel(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        width: f32,
        heimdall_only: bool,
    ) {
        let pal = self.pal.clone();
        let inner_w = (width - 36.0).max(200.0);
        let checks = self.flash_checks();
        let blocked = checks.iter().any(|c| c.level == CheckLevel::Block);
        let selected_dev = self.selected_device().cloned();
        let adb_online = selected_dev.as_ref().map(|d| d.online()).unwrap_or(false);
        let adb_mode = selected_dev
            .as_ref()
            .filter(|d| d.adb_available() && !d.online())
            .map(|d| d.state_label().to_string());
        let diag = self.flash_diag.clone().filter(|d| adb_online && self.selected.as_deref() == Some(d.serial.as_str()));
        let img = self.flash_img.clone();
        let serial_selected = self.selected.clone();
        let target_serial = self
            .selected
            .clone()
            .or_else(|| self.flash_fastboot.first().cloned());
        let in_fastboot = target_serial
            .as_ref()
            .map(|s| self.flash_fastboot.iter().any(|f| f == s))
            .unwrap_or(false)
            || selected_dev.as_ref().map(|d| d.is_fastboot()).unwrap_or(false);
        let is_heimdall = selected_dev
            .as_ref()
            .map(|d| d.is_heimdall())
            .unwrap_or(false);
        let in_recovery = selected_dev
            .as_ref()
            .map(|d| d.state == "recovery")
            .unwrap_or(false);
        if is_heimdall && self.flash_mode == FlashMode::Boot {
            self.flash_mode = FlashMode::Flash;
        }
        let img_loading = self.flash_img_loading;
        let img_error = self.flash_img_error.clone();
        let diag_loading = self.flash_diag_loading;
        let running = self.flash_running;
        let backup_enabled = self.flash_backup;
        let steps = self.flash_steps.clone();
        let log = self.flash_log.clone();
        let done = self.flash_done.clone();
        let mode = self.flash_mode;
        let run_mode = self.flash_run_mode;
        let run_backend = self.flash_run_backend;
        let slot_for_label = diag
            .as_ref()
            .map(|d| d.slot.clone())
            .unwrap_or_else(|| self.flash_slot.clone());
        let partition = if is_heimdall {
            flash::effective_heimdall_partition(&self.flash_partition)
        } else {
            flash::effective_partition(&self.flash_partition, &slot_for_label)
        };
        let mut part_input = self.flash_partition.clone();
        let mut set_mode: Option<FlashMode> = None;
        let mut apply_partition = false;
        let mut refresh_diag = false;
        let mut open_confirm = false;
        let mut hf_action_next = if is_heimdall {
            self.heimdall_action
        } else {
            HeimdallAction::Flash
        };
        let mut hf_pit_input = self.heimdall_pit_path.clone();
        let mut hf_no_reboot = self.heimdall_no_reboot;
        let mut hf_resume = self.heimdall_resume;
        let mut hf_skip_size_check = self.heimdall_skip_size_check;
        let mut hf_tflash = self.heimdall_tflash;
        let mut hf_repartition = self.heimdall_repartition;
        let mut run_hf_action: Option<HeimdallAction> = None;
        let hf_running = self.heimdall_running;

        // Bandeau d'avertissement -------------------------------------------
        let (banner_bg, banner_fg, banner_icon_bg, banner_icon_fg, banner_title, banner_text) =
            if mode == FlashMode::Boot {
                (
                    pal.primary_container,
                    pal.on_primary_container,
                    pal.primary,
                    pal.on_primary,
                    "Boot temporaire",
                    "Le téléphone démarre sur l'image sans modifier la mémoire. Un redémarrage normal restaure le système installé. Ne débranchez pas le câble pendant l'envoi.",
                )
            } else if is_heimdall {
                (
                    pal.error_container,
                    pal.on_error_container,
                    pal.error,
                    pal.on_error,
                    "Flashage Heimdall (mode Download)",
                    "Heimdall écrit une partition PIT d'un téléphone Samsung en mode Download. Vérifiez la partition et l'image : une image inadaptée peut empêcher le téléphone de démarrer. Ne débranchez pas le câble USB pendant l'écriture.",
                )
            } else {
                (
                    pal.error_container,
                    pal.on_error_container,
                    pal.error,
                    pal.on_error,
                    "Opération à risque",
                    "Écrire une image remplace le contenu de la partition choisie. Une image inadaptée ou une coupure USB pendant l'écriture peut empêcher le téléphone de démarrer. Le bootloader doit être déverrouillé.",
                )
            };
        egui::Frame::new()
            .fill(banner_bg)
            .corner_radius(24.0)
            .inner_margin(Margin::symmetric(18, 14))
            .show(ui, |ui| {
                ui.set_width((width - 36.0).max(120.0));
                ui.horizontal_top(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(30.0, 30.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 15.0, banner_icon_bg);
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        ic::WARNING,
                        theme::icons(17.0),
                        banner_icon_fg,
                    );
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        tr_label(ui, 
                            tr_rich(banner_title)
                                .font(theme::bold(15.5))
                                .color(banner_fg),
                        );
                        ui.add(
                            tr_egui_label(
                                tr_rich(banner_text)
                                    .font(theme::regular(12.5))
                                    .color(banner_fg),
                            )
                            .wrap(),
                        );
                    });
                });
            });
        ui.add_space(10.0);

        // Carte téléphone -----------------------------------------------------
        spec_card(ui, &pal, width, ic::SMART_PHONE, "Téléphone", |ui| {
            if let Some(d) = &diag {
                let name = format!("{} {}", d.manufacturer, d.model).trim().to_string();
                kv(
                    ui,
                    &pal,
                    inner_w,
                    "Appareil",
                    format!(
                        "{} · {}",
                        if name.is_empty() { "—".to_string() } else { name },
                        d.device
                    ),
                );
                kv(ui, &pal, inner_w, "Numéro de série", &d.serial);
                kv(
                    ui,
                    &pal,
                    inner_w,
                    "Android",
                    format!("{} (SDK {})", d.release, d.sdk),
                );
                kv(
                    ui,
                    &pal,
                    inner_w,
                    "Correctif de sécurité",
                    fr_iso_date(&d.security_patch),
                );
                kv(ui, &pal, inner_w, "Build", &d.build_id);
                kv(
                    ui,
                    &pal,
                    inner_w,
                    "Slot actif",
                    if d.slot.is_empty() {
                        "Partition unique (non A/B)".to_string()
                    } else {
                        format!("{} · partition {}", d.slot.to_uppercase(), d.partition)
                    },
                );
                kv(
                    ui,
                    &pal,
                    inner_w,
                    "Bootloader",
                    verified_boot_label(&d.cmdline_vb),
                );
                if d.props_spoofed() {
                    ui.add(
                        tr_egui_label(
                            tr_rich(format!(
                                "Propriétés système masquées : ro.boot.verifiedbootstate = {} et ro.boot.flash.locked = {} ne reflètent pas l'état réel (module de masquage actif). L'état réel est lu dans /proc/cmdline.",
                                d.prop_vb, d.prop_locked
                            ))
                            .font(theme::regular(11.5))
                            .color(pal.warning),
                        )
                        .wrap(),
                    );
                }
                let bat = match (d.battery_level, d.battery_charging) {
                    (Some(l), true) => format!("{l} % · en charge"),
                    (Some(l), false) => format!("{l} % · débranché"),
                    (None, _) => "—".to_string(),
                };
                kv(ui, &pal, inner_w, "Batterie", bat);
                kv(
                    ui,
                    &pal,
                    inner_w,
                    "Root",
                    if d.rooted {
                        if d.magisk_version.is_empty() {
                            "Oui".to_string()
                        } else {
                            format!("Oui · Magisk {}", d.magisk_version)
                        }
                    } else {
                        "Non".to_string()
                    },
                );
                if let Some(sz) = d.partition_size {
                    kv(
                        ui,
                        &pal,
                        inner_w,
                        "Partition",
                        format!("{} · {}", d.partition, format_size(sz)),
                    );
                }
                if let Some(e) = &d.error {
                    ui.add(
                        tr_egui_label(
                            tr_rich(e).font(theme::regular(12.0)).color(pal.error),
                        )
                        .wrap(),
                    );
                }
            } else if in_fastboot {
                kv(ui, &pal, inner_w, "Mode", "Bootloader (fastboot)");
                kv(
                    ui,
                    &pal,
                    inner_w,
                    "Numéro de série",
                    target_serial.clone().unwrap_or_default(),
                );
                ui.add(
                    tr_egui_label(
                        tr_rich(
                            "Le téléphone est en mode bootloader : le diagnostic complet n'est pas disponible dans ce mode. Revenez dans Android pour un diagnostic complet.",
                        )
                        .font(theme::regular(12.0))
                        .color(pal.on_surface_variant),
                    )
                    .wrap(),
                );
            } else if let Some(mode) = &adb_mode {
                kv(ui, &pal, inner_w, "Mode", format!("{mode} (ADB actif)"));
                kv(
                    ui,
                    &pal,
                    inner_w,
                    "Numéro de série",
                    serial_selected.clone().unwrap_or_default(),
                );
                let note = if mode == "Recovery" {
                    "Le téléphone est en mode Recovery : il peut être redémarré dans le bootloader pour flasher. La batterie et la version Android ne sont pas vérifiables dans ce mode."
                } else {
                    "ADB est actif dans ce mode, mais l'écriture nécessite le mode Recovery ou Bootloader/Fastboot."
                };
                ui.add(
                    tr_egui_label(
                        tr_rich(note)
                            .font(theme::regular(12.0))
                            .color(pal.on_surface_variant),
                    )
                    .wrap(),
                );
            } else if is_heimdall {
                kv(ui, &pal, inner_w, "Mode", "Download (Heimdall)");
                kv(
                    ui,
                    &pal,
                    inner_w,
                    "Appareil",
                    serial_selected
                        .as_ref()
                        .map(|_| "Téléphone Samsung".to_string())
                        .unwrap_or_default(),
                );
                ui.add(
                    tr_egui_label(
                        tr_rich(
                            "Téléphone Samsung détecté en mode Download par Heimdall. L'écriture se fait directement via USB ; le diagnostic Android et la sauvegarde ne sont pas disponibles dans ce mode.",
                        )
                        .font(theme::regular(12.0))
                        .color(pal.on_surface_variant),
                    )
                    .wrap(),
                );
            } else if diag_loading || (adb_online && serial_selected.is_some()) {
                ui.horizontal(|ui| {
                    widgets::loading_dots(ui, pal.primary, 22.0);
                    tr_label(ui, 
                        tr_rich("Lecture de l'état du téléphone…")
                            .font(theme::regular(13.0))
                            .color(pal.on_surface_variant),
                    );
                });
            } else {
                ui.add(
                    tr_egui_label(
                        tr_rich(
                            "Aucun téléphone connecté. Branchez-le en USB avec le débogage USB activé.",
                        )
                        .font(theme::regular(13.0))
                        .color(pal.on_surface_variant),
                    )
                    .wrap(),
                );
            }
            if !running {
                ui.add_space(4.0);
                if widgets::chip(
                    ui,
                    pal.surface_container_highest,
                    pal.on_surface,
                    "Actualiser le diagnostic",
                    false,
                )
                .clicked()
                {
                    refresh_diag = true;
                }
            }
        });
        ui.add_space(10.0);

        // Carte action et partition -------------------------------------------
        spec_card(
            ui,
            &pal,
            width,
            ic::DEVELOPER_MODE,
            "Action et partition",
            |ui| {
                let btn_w = ((inner_w - 8.0) / 2.0).max(90.0);
                if !heimdall_only {
                ui.horizontal(|ui| {
                    let flash_on = mode == FlashMode::Flash;
                    if widgets::pill_button(
                        ui,
                        &pal,
                        Vec2::new(btn_w, 44.0),
                        Some(ic::FLASH_ON),
                        "Flasher",
                        if flash_on {
                            pal.primary
                        } else {
                            pal.surface_container_highest
                        },
                        if flash_on {
                            pal.on_primary
                        } else {
                            pal.on_surface
                        },
                        !running,
                    )
                    .clicked()
                    {
                        set_mode = Some(FlashMode::Flash);
                    }
                    ui.add_space(6.0);
                    let boot_on = mode == FlashMode::Boot;
                    if widgets::pill_button(
                        ui,
                        &pal,
                        Vec2::new(btn_w, 44.0),
                        Some(ic::PLAY_ARROW),
                        "Boot temporaire",
                        if boot_on {
                            pal.primary
                        } else {
                            pal.surface_container_highest
                        },
                        if boot_on {
                            pal.on_primary
                        } else {
                            pal.on_surface
                        },
                        !running && !is_heimdall,
                    )
                    .clicked()
                    {
                        set_mode = Some(FlashMode::Boot);
                    }
                });
                }
                ui.add_space(6.0);
                if is_heimdall {
                    let note = if heimdall_only {
                        "Heimdall écrit une partition PIT en mode Download. Le boot temporaire et la sauvegarde ne sont pas disponibles dans ce mode."
                    } else {
                        "Heimdall ne prend pas en charge le boot temporaire : seul le flashage d'une partition est possible."
                    };
                    ui.add(
                        tr_egui_label(
                            tr_rich(note)
                                .font(theme::regular(12.0))
                                .color(pal.on_surface_variant),
                        )
                        .wrap(),
                    );
                    ui.add_space(6.0);
                    tr_label(ui, 
                        tr_rich("Fonction Heimdall")
                            .font(theme::medium(13.0))
                            .color(pal.on_surface),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for a in HeimdallAction::ALL {
                            let active = hf_action_next == a;
                            let (bg, fg) = if active {
                                (pal.primary, pal.on_primary)
                            } else {
                                (pal.surface_container_highest, pal.on_surface)
                            };
                            if widgets::chip(ui, bg, fg, a.label(), false).clicked() {
                                hf_action_next = a;
                            }
                        }
                    });
                    ui.add_space(3.0);
                    ui.add(
                        tr_egui_label(
                            tr_rich(hf_action_next.description())
                                .font(theme::regular(11.5))
                                .color(pal.on_surface_variant),
                        )
                        .wrap(),
                    );
                    ui.add_space(4.0);
                }
                if is_heimdall && hf_action_next != HeimdallAction::Flash {
                    match hf_action_next {
                        HeimdallAction::PrintPit => {
                            tr_label(ui, 
                                tr_rich("Fichier PIT (optionnel)")
                                    .font(theme::regular(12.5))
                                    .color(pal.on_surface_variant),
                            );
                            ui.add_space(3.0);
                            pit_path_field(
                                ui,
                                &pal,
                                inner_w,
                                &mut hf_pit_input,
                                "Chemin du fichier .pit (vide = PIT du téléphone)",
                            );
                            ui.add_space(3.0);
                            ui.add(
                                tr_egui_label(
                                    tr_rich(
                                        "Laissez vide pour lire le PIT du téléphone connecté. Vous pouvez aussi choisir un fichier .pit dans la liste à gauche.",
                                    )
                                    .font(theme::regular(11.0))
                                    .color(pal.on_surface_variant),
                                )
                                .wrap(),
                            );
                        }
                        HeimdallAction::DownloadPit => {
                            kv(
                                ui,
                                &pal,
                                inner_w,
                                "Destination",
                                flash::default_pit_path().display().to_string(),
                            );
                            ui.add(
                                tr_egui_label(
                                    tr_rich(
                                        "Le fichier PIT du téléphone sera enregistré dans ce fichier.",
                                    )
                                    .font(theme::regular(11.5))
                                    .color(pal.on_surface_variant),
                                )
                                .wrap(),
                            );
                        }
                        HeimdallAction::CloseScreen => {
                            ui.horizontal_wrapped(|ui| {
                                option_chip(
                                    ui,
                                    &pal,
                                    &mut hf_no_reboot,
                                    "--no-reboot",
                                    "Rester en mode Download après l'action.",
                                );
                            });
                            ui.add(
                                tr_egui_label(
                                    tr_rich(
                                        "Sans --no-reboot, Heimdall redémarre le téléphone après avoir fermé l'écran.",
                                    )
                                    .font(theme::regular(11.5))
                                    .color(pal.on_surface_variant),
                                )
                                .wrap(),
                            );
                        }
                        HeimdallAction::Detect => {
                            ui.add(
                                tr_egui_label(
                                    tr_rich(
                                        "Vérifie que le téléphone est visible en mode Download. Le résultat s'affiche ci-dessous.",
                                    )
                                    .font(theme::regular(12.0))
                                    .color(pal.on_surface_variant),
                                )
                                .wrap(),
                            );
                        }
                        HeimdallAction::Info => {
                            ui.add(
                                tr_egui_label(
                                    tr_rich(
                                        "Affiche la version et les informations de Heimdall. Aucun appareil n'est modifié.",
                                    )
                                    .font(theme::regular(12.0))
                                    .color(pal.on_surface_variant),
                                )
                                .wrap(),
                            );
                        }
                        HeimdallAction::Flash => {}
                    }
                    ui.add_space(8.0);
                    if widgets::pill_button(
                        ui,
                        &pal,
                        Vec2::new(inner_w, 46.0),
                        Some(ic::PLAY_ARROW),
                        hf_action_next.button_label(),
                        pal.primary,
                        pal.on_primary,
                        !running && !hf_running,
                    )
                    .clicked()
                    {
                        run_hf_action = Some(hf_action_next);
                    }
                    if hf_running {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            widgets::loading_dots(ui, pal.primary, 22.0);
                            tr_label(ui, 
                                tr_rich(format!("{} en cours…", hf_action_next.label()))
                                    .font(theme::regular(12.0))
                                    .color(pal.on_surface_variant),
                            );
                        });
                    }
                } else if mode == FlashMode::Boot {
                    ui.add(
                        tr_egui_label(
                            tr_rich(
                                "Le téléphone démarre temporairement sur l'image choisie. Aucune partition n'est écrite : un redémarrage normal restaure le système installé.",
                            )
                            .font(theme::regular(12.0))
                            .color(pal.on_surface_variant),
                        )
                        .wrap(),
                    );
                } else {
                    tr_label(ui, 
                        tr_rich(if heimdall_only {
                            "Choisissez la partition PIT à écrire"
                        } else {
                            "Choisissez la partition à écrire"
                        })
                        .font(theme::regular(12.5))
                        .color(pal.on_surface_variant),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        let base_now = flash::partition_base(&part_input).to_lowercase();
                        for &preset in flash::PARTITION_PRESETS {
                            let active = base_now == preset;
                            let chip_label = if is_heimdall {
                                preset.to_uppercase()
                            } else {
                                preset.to_string()
                            };
                            let (bg, fg) = if active {
                                (pal.primary, pal.on_primary)
                            } else {
                                (pal.surface_container_highest, pal.on_surface)
                            };
                            if widgets::chip(ui, bg, fg, &chip_label, false).clicked() {
                                part_input = chip_label.clone();
                                apply_partition = true;
                            }
                        }
                    });
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(pal.surface_container_highest)
                        .corner_radius(16.0)
                        .inner_margin(Margin {
                            left: 12,
                            right: 8,
                            top: 2,
                            bottom: 2,
                        })
                        .show(ui, |ui| {
                            ui.set_width((inner_w - 24.0).max(80.0));
                            ui.horizontal(|ui| {
                                tr_label(ui, 
                                    tr_rich(ic::MEMORY)
                                        .font(theme::icons(17.0))
                                        .color(pal.on_surface_variant),
                                );
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut part_input)
                                        .font(mono(13.5))
                                        .frame(egui::Frame::NONE)
                                        .desired_width((ui.available_width() - 4.0).max(60.0))
                                        .hint_text(
                                            tr_rich(if is_heimdall {
                                                "Nom PIT exact (ex. BOOT, RECOVERY, VENDOR)"
                                            } else {
                                                "Nom de partition (ex. recovery, vendor, boot_b)"
                                            })
                                            .font(theme::regular(12.5))
                                            .color(theme::with_alpha(pal.on_surface_variant, 170)),
                                        )
                                        .text_color(pal.on_surface)
                                        .margin(Margin::symmetric(4, 8)),
                                );
                                if resp.changed() {
                                    apply_partition = true;
                                }
                            });
                        });
                    ui.add_space(4.0);
                    kv(
                        ui,
                        &pal,
                        inner_w,
                        "Partition ciblée",
                        if partition.is_empty() {
                            "—".to_string()
                        } else {
                            partition.clone()
                        },
                    );
                    ui.add(
                        tr_egui_label(
                            tr_rich(if is_heimdall {
                                "Nom PIT Heimdall : il est mis en majuscules automatiquement. Vérifiez la partition dans le PIT du téléphone."
                            } else {
                                "Le slot actif (_a ou _b) est ajouté automatiquement si la partition le prend en charge. Pour une autre partition, tapez son nom exact (ex. recovery_b)."
                            })
                            .font(theme::regular(11.0))
                            .color(pal.on_surface_variant),
                        )
                        .wrap(),
                    );
                    if is_heimdall {
                        ui.add_space(6.0);
                        tr_label(ui, 
                            tr_rich("Fichier PIT (optionnel)")
                                .font(theme::regular(12.0))
                                .color(pal.on_surface_variant),
                        );
                        ui.add_space(3.0);
                        pit_path_field(
                            ui,
                            &pal,
                            inner_w,
                            &mut hf_pit_input,
                            "Chemin du fichier .pit (optionnel)",
                        );
                        ui.add_space(6.0);
                        tr_label(ui, 
                            tr_rich("Options Heimdall")
                                .font(theme::medium(13.0))
                                .color(pal.on_surface),
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            option_chip(
                                ui,
                                &pal,
                                &mut hf_no_reboot,
                                "--no-reboot",
                                "Rester en mode Download après l'action.",
                            );
                            option_chip(
                                ui,
                                &pal,
                                &mut hf_resume,
                                "--resume",
                                "Reprendre après une action --no-reboot.",
                            );
                            option_chip(
                                ui,
                                &pal,
                                &mut hf_skip_size_check,
                                "--skip-size-check",
                                "Ne pas vérifier la taille de l'image.",
                            );
                            option_chip(
                                ui,
                                &pal,
                                &mut hf_tflash,
                                "--tflash",
                                "Écrire sur la carte SD insérée.",
                            );
                            option_chip(
                                ui,
                                &pal,
                                &mut hf_repartition,
                                "--repartition",
                                "Repartitionner avec le fichier PIT (risque élevé).",
                            );
                        });
                        ui.add_space(3.0);
                        ui.add(
                            tr_egui_label(
                                tr_rich(
                                    "Ces options sont ajoutées à la commande heimdall flash. --repartition exige un fichier PIT.",
                                )
                                .font(theme::regular(11.0))
                                .color(pal.on_surface_variant),
                            )
                            .wrap(),
                        );
                    }
                }
            },
        );
        if let Some(m) = set_mode {
            if self.flash_mode != m {
                self.flash_mode = m;
                self.flash_confirm = false;
                if !self.flash_running {
                    self.flash_done = None;
                    self.flash_steps.clear();
                    self.flash_log.clear();
                }
            }
        }
        if apply_partition {
            let new_part = part_input.trim().to_string();
            if self.flash_partition != new_part {
                self.flash_partition = new_part;
                if !self.flash_running {
                    self.flash_done = None;
                    self.flash_steps.clear();
                    self.flash_log.clear();
                }
            }
        }
        if is_heimdall {
            if self.heimdall_action != hf_action_next {
                self.heimdall_action = hf_action_next;
                self.heimdall_output.clear();
                self.heimdall_output_ok = None;
                self.heimdall_output_title.clear();
            }
            if self.heimdall_pit_path != hf_pit_input {
                self.heimdall_pit_path = hf_pit_input.clone();
            }
            self.heimdall_no_reboot = hf_no_reboot;
            self.heimdall_resume = hf_resume;
            self.heimdall_skip_size_check = hf_skip_size_check;
            self.heimdall_tflash = hf_tflash;
            self.heimdall_repartition = hf_repartition;
            if let Some(a) = run_hf_action {
                self.run_heimdall_action(ctx, a);
            }
        }
        let hf_special = is_heimdall && self.heimdall_action != HeimdallAction::Flash;
        if !hf_special {
        ui.add_space(10.0);

        // Carte image ---------------------------------------------------------
        spec_card(ui, &pal, width, ic::MEMORY, "Image sélectionnée", |ui| {
            if img_loading {
                ui.horizontal(|ui| {
                    widgets::loading_dots(ui, pal.primary, 22.0);
                    tr_label(ui, 
                        tr_rich("Analyse de l'image…")
                            .font(theme::regular(13.0))
                            .color(pal.on_surface_variant),
                    );
                });
            } else if let Some(i) = &img {
                kv(ui, &pal, inner_w, "Fichier", &i.name);
                kv(ui, &pal, inner_w, "Taille", format_size(i.size));
                kv(
                    ui,
                    &pal,
                    inner_w,
                    "Type",
                    if i.kind.is_empty() {
                        "Image boot Android".to_string()
                    } else {
                        i.kind.clone()
                    },
                );
                if i.bootable {
                    kv(
                        ui,
                        &pal,
                        inner_w,
                        "En-tête boot",
                        format!("Version {}", i.header_version),
                    );
                    kv(
                        ui,
                        &pal,
                        inner_w,
                        "Noyau / ramdisk",
                        format!(
                            "{} / {}",
                            format_size(i.kernel_size),
                            format_size(i.ramdisk_size)
                        ),
                    );
                    kv(
                        ui,
                        &pal,
                        inner_w,
                        "Système",
                        if i.os_version.is_empty() {
                            "—".to_string()
                        } else {
                            format!(
                                "Android {} · correctif {}",
                                i.os_major,
                                if i.os_patch.is_empty() {
                                    "inconnu".to_string()
                                } else {
                                    i.os_patch.clone()
                                }
                            )
                        },
                    );
                }
                if !i.sha256.is_empty() {
                    tr_label(ui, 
                        tr_rich("SHA-256")
                            .font(theme::regular(12.5))
                            .color(pal.on_surface_variant),
                    );
                    ui.add(
                        tr_egui_label(
                            tr_rich(&i.sha256)
                                .font(mono(11.0))
                                .color(pal.on_surface),
                        )
                        .wrap(),
                    );
                }
                if !i.cmdline.is_empty() {
                    tr_label(ui, 
                        tr_rich("Ligne de commande du noyau")
                            .font(theme::regular(12.5))
                            .color(pal.on_surface_variant),
                    );
                    ui.add(
                        tr_egui_label(
                            tr_rich(&i.cmdline)
                                .font(mono(11.0))
                                .color(pal.on_surface_variant),
                        )
                        .wrap(),
                    );
                }
            } else if let Some(e) = &img_error {
                ui.add(
                    tr_egui_label(
                        tr_rich(e).font(theme::regular(13.0)).color(pal.error),
                    )
                    .wrap(),
                );
                ui.add(
                    tr_egui_label(
                        tr_rich("Sélectionnez une image .img valide (boot, recovery, vendor, etc.).")
                            .font(theme::regular(12.0))
                            .color(pal.on_surface_variant),
                    )
                    .wrap(),
                );
            } else {
                ui.add(
                    tr_egui_label(
                        tr_rich(
                            "Aucune image sélectionnée. Choisissez un fichier .img dans la liste de gauche.",
                        )
                        .font(theme::regular(13.0))
                        .color(pal.on_surface_variant),
                    )
                    .wrap(),
                );
            }
        });
        ui.add_space(10.0);

        // Contrôles -----------------------------------------------------------
        spec_card(
            ui,
            &pal,
            width,
            ic::SHIELD,
            "Contrôles avant opération",
            |ui| {
                for c in &checks {
                    let (icon, col) = match c.level {
                        CheckLevel::Ok => (ic::CHECK_CIRCLE, pal.online),
                        CheckLevel::Warn => (ic::WARNING, pal.warning),
                        CheckLevel::Block => (ic::ERROR, pal.error),
                    };
                    ui.horizontal_top(|ui| {
                        tr_label(ui, tr_rich(icon).font(theme::icons(19.0)).color(col));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            tr_label(ui, 
                                tr_rich(&c.title)
                                    .font(theme::medium(13.0))
                                    .color(pal.on_surface),
                            );
                            if !c.detail.is_empty() {
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(&c.detail)
                                            .font(theme::regular(11.5))
                                            .color(pal.on_surface_variant),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                    });
                }
            },
        );
        ui.add_space(10.0);

        // Sauvegarde et bouton ------------------------------------------------
        egui::Frame::new()
            .fill(pal.surface_container_low)
            .corner_radius(28.0)
            .inner_margin(Margin::symmetric(18, 16))
            .show(ui, |ui| {
                let iw = inner_w;
                ui.set_width(iw);
                tr_label(ui, 
                    tr_rich(if mode == FlashMode::Boot {
                        "Sauvegarde et boot"
                    } else {
                        "Sauvegarde et flashage"
                    })
                    .font(theme::medium(18.0))
                    .color(pal.on_surface),
                );
                ui.add_space(4.0);
                let mut bk = backup_enabled;
                if mode == FlashMode::Boot {
                    ui.add(
                        tr_egui_label(
                            tr_rich(
                                "Le boot temporaire n'écrit rien dans la mémoire du téléphone : aucune sauvegarde n'est nécessaire.",
                            )
                            .font(theme::regular(12.0))
                            .color(pal.on_surface_variant),
                        )
                        .wrap(),
                    );
                } else if !running {
                    let subtitle = if is_heimdall {
                        "Indisponible avec Heimdall : désactivez la sauvegarde".to_string()
                    } else {
                        format!("Copie {partition} avant le flashage")
                    };
                    widgets::switch_row(
                        ui,
                        &pal,
                        iw,
                        "Sauvegarder la partition actuelle",
                        &subtitle,
                        &mut bk,
                    );
                    self.flash_backup = bk;
                    ui.add(
                        tr_egui_label(
                            tr_rich(format!(
                                "Dossier des sauvegardes : {}",
                                flash::backup_dir().display()
                            ))
                            .font(theme::regular(11.5))
                            .color(pal.on_surface_variant),
                        )
                        .wrap(),
                    );
                    if is_heimdall {
                        ui.add(
                            tr_egui_label(
                                tr_rich(
                                    "Sauvegarde indisponible avec Heimdall : désactivez-la pour flasher.",
                                )
                                .font(theme::regular(11.5))
                                .color(pal.warning),
                            )
                            .wrap(),
                        );
                    }
                } else {
                    kv(
                        ui,
                        &pal,
                        iw,
                        "Sauvegarde",
                        if backup_enabled {
                            "Activée"
                        } else {
                            "Désactivée"
                        },
                    );
                }
                ui.add_space(10.0);
                let can = !running
                    && !blocked
                    && img.is_some()
                    && (in_recovery || in_fastboot || is_heimdall);
                let (label, icon, bg, fg) = if running {
                    if mode == FlashMode::Boot {
                        (
                            "Boot temporaire en cours…".to_string(),
                            ic::PLAY_ARROW,
                            pal.primary,
                            pal.on_primary,
                        )
                    } else if is_heimdall {
                        (
                            "Flashage Heimdall en cours…".to_string(),
                            ic::FLASH_ON,
                            pal.error,
                            pal.on_error,
                        )
                    } else {
                        (
                            "Flashage en cours…".to_string(),
                            ic::FLASH_ON,
                            pal.error,
                            pal.on_error,
                        )
                    }
                } else if mode == FlashMode::Boot {
                    (
                        "Démarrer temporairement".to_string(),
                        ic::PLAY_ARROW,
                        pal.primary,
                        pal.on_primary,
                    )
                } else if is_heimdall {
                    (
                        format!("Flasher {partition} (Heimdall)"),
                        ic::FLASH_ON,
                        pal.error,
                        pal.on_error,
                    )
                } else {
                    (
                        format!("Flasher {partition}"),
                        ic::FLASH_ON,
                        pal.error,
                        pal.on_error,
                    )
                };
                if widgets::pill_button(
                    ui,
                    &pal,
                    Vec2::new(iw, 54.0),
                    Some(icon),
                    &label,
                    bg,
                    fg,
                    can,
                )
                .clicked()
                {
                    open_confirm = true;
                }
                if !running && !can {
                    let reason = checks
                        .iter()
                        .find(|c| c.level == CheckLevel::Block)
                        .map(|c| format!("{} : {}", c.title, c.detail))
                        .unwrap_or_else(|| "Sélectionnez une image valide.".to_string());
                    ui.add_space(6.0);
                    ui.add(
                        tr_egui_label(
                            tr_rich(format!(
                                "{} impossible pour le moment. {reason}",
                                if mode == FlashMode::Boot {
                                    "Boot temporaire"
                                } else {
                                    "Flashage"
                                }
                            ))
                            .font(theme::regular(12.0))
                            .color(pal.error),
                        )
                        .wrap(),
                    );
                }
                ui.add_space(6.0);
                let bottom_note = if is_heimdall {
                    format!(
                        "Heimdall écrit la partition {partition} directement en mode Download. Vérifiez le nom PIT et l'image avant de confirmer. La sauvegarde doit être désactivée dans ce mode."
                    )
                } else if mode == FlashMode::Boot {
                    "Le boot temporaire envoie l'image au bootloader et démarre dessus sans l'écrire. En cas d'échec, le téléphone reste en mode bootloader et redémarre normalement après un redémarrage.".to_string()
                } else {
                    format!(
                        "Restaurer une sauvegarde : sélectionnez le fichier .img de la sauvegarde dans la liste de gauche, écrivez-le sur la même partition. En mode bootloader : fastboot flash {partition} fichier.img"
                    )
                };
                ui.add(
                    tr_egui_label(
                        tr_rich(bottom_note)
                            .font(theme::regular(11.5))
                            .color(pal.on_surface_variant),
                    )
                    .wrap(),
                );
            });

        // Progression ---------------------------------------------------------
        if !steps.is_empty() {
            ui.add_space(10.0);
            let step_titles = flash::step_titles(run_mode, run_backend);
            spec_card(ui, &pal, width, ic::HOURGLASS_TOP, "Progression", |ui| {
                for (i, s) in steps.iter().enumerate() {
                    let (icon, col) = match s.state {
                        None => (ic::RADIO_UNCHECKED, pal.outline),
                        Some(StepState::Running) => (ic::HOURGLASS_TOP, pal.primary),
                        Some(StepState::Ok) => (ic::CHECK_CIRCLE, pal.online),
                        Some(StepState::Failed) => (ic::ERROR, pal.error),
                        Some(StepState::Skipped) => (ic::REMOVE, pal.outline),
                    };
                    ui.horizontal_top(|ui| {
                        tr_label(ui, tr_rich(icon).font(theme::icons(19.0)).color(col));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            tr_label(ui, 
                                tr_rich(format!("{}. {}", i + 1, step_titles[i]))
                                    .font(theme::medium(13.0))
                                    .color(pal.on_surface),
                            );
                            if !s.detail.is_empty() {
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(&s.detail)
                                            .font(theme::regular(11.5))
                                            .color(pal.on_surface_variant),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                    });
                }
                if let Some((ok, msg)) = &done {
                    ui.add_space(8.0);
                    let (bg, fg, icon) = if *ok {
                        (pal.primary_container, pal.on_primary_container, ic::CHECK_CIRCLE)
                    } else {
                        (pal.error_container, pal.on_error_container, ic::ERROR)
                    };
                    egui::Frame::new()
                        .fill(bg)
                        .corner_radius(18.0)
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width((inner_w - 28.0).max(100.0));
                            ui.horizontal_top(|ui| {
                                tr_label(ui, tr_rich(icon).font(theme::icons(20.0)).color(fg));
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(msg)
                                            .font(theme::medium(13.0))
                                            .color(fg),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                }
                if !log.is_empty() {
                    ui.add_space(8.0);
                    tr_label(ui, 
                        tr_rich(if is_heimdall {
                            "Journal Heimdall"
                        } else {
                            "Journal fastboot"
                        })
                        .font(theme::medium(12.5))
                        .color(pal.on_surface_variant),
                    );
                    egui::Frame::new()
                        .fill(pal.surface_container_lowest)
                        .corner_radius(14.0)
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.set_width((inner_w - 24.0).max(100.0));
                            ScrollArea::vertical()
                                .id_salt("flash_log")
                                .max_height(170.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    for line in &log {
                                        ui.add(
                                            tr_egui_label(
                                                tr_rich(line)
                                                    .font(mono(11.0))
                                                    .color(pal.on_surface_variant),
                                            )
                                            .wrap(),
                                        );
                                    }
                                });
                        });
                }
            });
        }
        }

        if is_heimdall && (self.heimdall_running || self.heimdall_output_ok.is_some()) {
            let out_title = self.heimdall_output_title.clone();
            let out_text = self.heimdall_output.clone();
            let out_ok = self.heimdall_output_ok;
            let busy = self.heimdall_running;
            ui.add_space(10.0);
            spec_card(ui, &pal, width, ic::TERMINAL, "Résultat Heimdall", |ui| {
                if busy {
                    ui.horizontal(|ui| {
                        widgets::loading_dots(ui, pal.primary, 22.0);
                        tr_label(ui, 
                            tr_rich(format!(
                                "{} en cours…",
                                if out_title.is_empty() {
                                    "Action Heimdall"
                                } else {
                                    out_title.as_str()
                                }
                            ))
                            .font(theme::regular(13.0))
                            .color(pal.on_surface_variant),
                        );
                    });
                } else {
                    let ok = out_ok.unwrap_or(false);
                    let (bg, fg, icon) = if ok {
                        (pal.primary_container, pal.on_primary_container, ic::CHECK_CIRCLE)
                    } else {
                        (pal.error_container, pal.on_error_container, ic::ERROR)
                    };
                    egui::Frame::new()
                        .fill(bg)
                        .corner_radius(18.0)
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width((inner_w - 28.0).max(100.0));
                            ui.horizontal_top(|ui| {
                                tr_label(ui, tr_rich(icon).font(theme::icons(20.0)).color(fg));
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(format!(
                                            "{} · {}",
                                            out_title,
                                            if ok { "réussi" } else { "échec" }
                                        ))
                                        .font(theme::medium(13.0))
                                        .color(fg),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                    if !out_text.trim().is_empty() {
                        ui.add_space(8.0);
                        egui::Frame::new()
                            .fill(pal.surface_container_lowest)
                            .corner_radius(14.0)
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width((inner_w - 24.0).max(100.0));
                                ScrollArea::vertical()
                                    .id_salt("heimdall_output")
                                    .max_height(240.0)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        for line in out_text.lines() {
                                            ui.add(
                                                tr_egui_label(
                                                    tr_rich(line)
                                                        .font(mono(11.0))
                                                        .color(pal.on_surface_variant),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    });
                            });
                    }
                }
            });
        }

        if refresh_diag {
            self.maybe_fetch_flash_diag(ctx, true);
            self.maybe_fetch_fastboot_support(ctx, true);
        }
        if open_confirm {
            self.flash_agree = false;
            self.flash_confirm = true;
        }
    }

    // ---------------------------------------------------------------- console

    fn ui_console(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        let online = self
            .selected_device()
            .map(|d| d.adb_shell_ok())
            .unwrap_or(false);
        let full_w = ui.available_width();
        let full_h = ui.available_height();
        let target = match self.selected_device() {
            Some(d) if d.online() => format!("adb shell · {}", d.display_name()),
            Some(d) if d.adb_available() => format!(
                "adb shell · {} ({})",
                d.display_name(),
                d.state_label()
            ),
            Some(d) => format!("{} · {}", d.display_name(), d.state_label()),
            None => "Aucun appareil".to_string(),
        };

        let mut run_quick: Option<&'static str> = None;
        let mut submitted: Option<String> = None;
        let mut clear_history = false;

        egui::Frame::new()
            .fill(pal.surface_container_low)
            .corner_radius(28.0)
            .inner_margin(Margin::symmetric(18, 16))
            .show(ui, |ui| {
                let inner_w = (full_w - 36.0).max(200.0);
                ui.set_width(inner_w);
                let inner_h = (full_h - 32.0).max(280.0);
                ui.set_min_height(inner_h);
                ui.set_max_height(inner_h);

                ui.horizontal(|ui| {
                    tr_label(ui, 
                        tr_rich("Console ADB")
                            .font(theme::medium(18.0))
                            .color(pal.on_surface),
                    );
                    ui.add_space(2.0);
                    widgets::badge(ui, pal.surface_container_highest, pal.on_surface_variant, &target);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::pill_button(
                            ui,
                            &pal,
                            Vec2::new(104.0, 38.0),
                            Some(ic::DELETE_SWEEP),
                            "Effacer",
                            pal.surface_container_highest,
                            pal.on_surface,
                            !self.history.is_empty(),
                        )
                        .clicked()
                        {
                            clear_history = true;
                        }
                    });
                });
                ui.add_space(6.0);

                ui.horizontal_wrapped(|ui| {
                    for (label, cmd) in QUICK_COMMANDS {
                        if widgets::chip(
                            ui,
                            pal.surface_container_highest,
                            pal.on_surface,
                            label,
                            false,
                        )
                        .on_hover_text(cmd)
                        .clicked()
                        {
                            run_quick = Some(cmd);
                        }
                    }
                });
                ui.add_space(6.0);

                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    submitted = self.ui_console_input(ui, online);
                    ui.add_space(10.0);

                    let term_h = ui.available_height().max(110.0);
                    egui::Frame::new()
                        .fill(theme::TERM_BG)
                        .corner_radius(20.0)
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let list_h = (term_h - 24.0).max(80.0);
                            ui.set_min_height(list_h);
                            ui.set_max_height(list_h);
                            ScrollArea::vertical()
                                .id_salt("console_scroll")
                                .max_height(list_h)
                                .auto_shrink([false, false])
                                .stick_to_bottom(!self.history.is_empty())
                                .show(ui, |ui| {
                                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                    ui.set_width(ui.available_width());
                                    if self.history.is_empty() {
                                        tr_label(ui, 
                                            tr_rich(
                                                "Exécutez une commande adb shell sur l'appareil sélectionné.\nExemples : getprop ro.product.model, pm list packages -3, df -h /data",
                                            )
                                            .font(mono(13.0))
                                            .color(theme::TERM_DIM),
                                        );
                                    }
                                    for entry in &self.history {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            tr_label(ui, 
                                                tr_rich("$")
                                                    .font(mono(13.0))
                                                    .color(theme::TERM_PROMPT),
                                            );
                                            ui.add(
                                                tr_egui_label(
                                                    tr_rich(&entry.cmd)
                                                        .font(mono(13.0))
                                                        .color(theme::TERM_FG),
                                                )
                                                .wrap(),
                                            );
                                        });
                                        if entry.running {
                                            ui.horizontal(|ui| {
                                                widgets::loading_dots(
                                                    ui,
                                                    theme::TERM_PROMPT,
                                                    18.0,
                                                );
                                                tr_label(ui, 
                                                    tr_rich("Exécution…")
                                                        .font(theme::regular(12.0))
                                                        .color(theme::TERM_DIM),
                                                );
                                            });
                                        } else if entry.output.is_empty() {
                                            tr_label(ui, 
                                                tr_rich("(aucune sortie)")
                                                    .font(mono(12.0))
                                                    .color(theme::TERM_DIM),
                                            );
                                        } else {
                                            let col = if entry.error {
                                                theme::TERM_ERR
                                            } else {
                                                theme::TERM_FG
                                            };
                                            ui.add(
                                                tr_egui_label(
                                                    tr_rich(&entry.output)
                                                        .font(mono(12.5))
                                                        .color(col),
                                                )
                                                .wrap(),
                                            );
                                        }
                                        ui.add_space(10.0);
                                    }
                                    });
                                });
                        });
                });
            });

        if clear_history {
            self.history.clear();
            self.history_cursor = None;
        }
        if let Some(cmd) = run_quick {
            self.run_command(ctx, cmd);
        }
        if let Some(cmd) = submitted {
            self.focus_input = true;
            self.run_command(ctx, &cmd);
        }
    }

    fn ui_console_input(&mut self, ui: &mut Ui, online: bool) -> Option<String> {
        let pal = self.pal.clone();
        let w = ui.available_width();
        let mut submitted: Option<String> = None;
        egui::Frame::new()
            .fill(pal.surface_container_highest)
            .corner_radius(28.0)
            .inner_margin(Margin {
                left: 20,
                right: 8,
                top: 6,
                bottom: 6,
            })
            .show(ui, |ui| {
                ui.set_width((w - 28.0).max(120.0));
                ui.horizontal(|ui| {
                    tr_label(ui, 
                        tr_rich("$")
                            .font(theme::bold(15.0))
                            .color(pal.primary),
                    );
                    let field_w = (ui.available_width() - 112.0).max(120.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.cmd_input)
                            .font(mono(14.0))
                            .frame(egui::Frame::NONE)
                            .desired_width(field_w)
                            .hint_text(
                                tr_rich("Commande adb shell…")
                                    .font(theme::regular(14.0))
                                    .color(theme::with_alpha(pal.on_surface_variant, 170)),
                            )
                            .text_color(pal.on_surface)
                            .margin(Margin::symmetric(6, 9)),
                    );
                    if self.focus_input {
                        resp.request_focus();
                        self.focus_input = false;
                    }
                    if resp.has_focus() && !self.cmd_history.is_empty() {
                        let up = ui.input(|i| i.key_pressed(egui::Key::ArrowUp));
                        let down = ui.input(|i| i.key_pressed(egui::Key::ArrowDown));
                        if up {
                            self.history_prev();
                        } else if down {
                            self.history_next();
                        }
                    }
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if self.cmd_running {
                        if widgets::pill_button(
                            ui,
                            &pal,
                            Vec2::new(104.0, 44.0),
                            Some(ic::STOP),
                            "Arrêter",
                            pal.error,
                            pal.on_error,
                            true,
                        )
                        .clicked()
                        {
                            if let Some(flag) = &self.cmd_cancel {
                                flag.store(true, Ordering::SeqCst);
                            }
                        }
                        if enter {
                            resp.request_focus();
                        }
                    } else {
                        let can_send = online && !self.cmd_input.trim().is_empty();
                        let clicked = widgets::pill_button(
                            ui,
                            &pal,
                            Vec2::new(104.0, 44.0),
                            Some(ic::SEND),
                            "Envoyer",
                            pal.primary,
                            pal.on_primary,
                            can_send,
                        )
                        .clicked();
                        if online && (enter || clicked) {
                            let cmd = self.cmd_input.trim().to_string();
                            if !cmd.is_empty() {
                                self.cmd_input.clear();
                                submitted = Some(cmd);
                            }
                        } else if enter {
                            resp.request_focus();
                        }
                    }
                });
            });
        submitted
    }

    // ---------------------------------------------------------------- dialogs

    fn ui_dialogs(&mut self, ctx: &egui::Context) {
        let pal = self.pal.clone();
        if self.flash_confirm {
            let checks = self.flash_checks();
            let warns: Vec<FlashCheck> = checks
                .iter()
                .filter(|c| c.level != CheckLevel::Ok)
                .cloned()
                .collect();
            let img = self.flash_img.clone();
            let diag = self.flash_diag.clone();
            let mode = self.flash_mode;
            let is_boot = mode == FlashMode::Boot;
            let is_heimdall = self
                .selected_device()
                .map(|d| d.is_heimdall())
                .unwrap_or(false);
            let serial = self
                .selected
                .clone()
                .or_else(|| self.flash_fastboot.first().cloned())
                .unwrap_or_default();
            let dev_label = self
                .selected_device()
                .map(|d| format!("{} ({})", d.display_name(), d.serial))
                .unwrap_or_else(|| serial.clone());
            let slot = diag
                .as_ref()
                .map(|d| d.slot.clone())
                .unwrap_or_else(|| self.flash_slot.clone());
            let partition = if is_heimdall {
                flash::effective_heimdall_partition(&self.flash_partition)
            } else {
                flash::effective_partition(&self.flash_partition, &slot)
            };
            let backup_on = self.flash_backup && !is_boot && !is_heimdall;
            let backup_guess = flash::default_backup_path(&serial, &partition);
            let (title, body, confirm_label, icon, accent_bg, accent_fg, icon_bg, icon_fg) = if is_boot
            {
                (
                    "Démarrer temporairement cette image ?",
                    "Le téléphone va démarrer sur l'image. Aucune partition n'est modifiée : un redémarrage normal restaure le système installé. Ne débranchez pas le câble pendant l'envoi.",
                    "Démarrer",
                    ic::PLAY_ARROW,
                    pal.primary,
                    pal.on_primary,
                    pal.primary_container,
                    pal.on_primary_container,
                )
            } else {
                (
                    "Flasher cette image ?",
                    "Cette opération remplace le contenu de la partition choisie. Si l'image est mauvaise ou si le câble est débranché pendant l'écriture, le téléphone peut ne plus démarrer.",
                    "Flasher",
                    ic::FLASH_ON,
                    pal.error,
                    pal.on_error,
                    pal.error_container,
                    pal.on_error_container,
                )
            };
            let mut agree = self.flash_agree;
            let mut confirm = false;
            let mut cancel = false;
            let resp = egui::Modal::new(egui::Id::unique("confirm_flash"))
                .backdrop_color(Color32::from_black_alpha(140))
                .frame(
                    egui::Frame::new()
                        .fill(pal.surface_container_high)
                        .corner_radius(32.0)
                        .inner_margin(Margin::same(26)),
                )
                .show(ctx, |ui| {
                    ui.set_width(470.0);
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 28.0, icon_bg);
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        icon,
                        theme::icons(28.0),
                        icon_fg,
                    );
                    ui.add_space(12.0);
                    tr_label(ui, 
                        tr_rich(title)
                            .font(theme::bold(22.0))
                            .color(pal.on_surface),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        tr_egui_label(
                            tr_rich(body)
                                .font(theme::regular(14.0))
                                .color(pal.on_surface_variant),
                        )
                        .wrap(),
                    );
                    ui.add_space(10.0);
                    egui::Frame::new()
                        .fill(pal.surface_container_lowest)
                        .corner_radius(18.0)
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width(442.0);
                            ui.spacing_mut().item_spacing.y = 3.0;
                            kv(ui, &pal, 442.0, "Appareil", &dev_label);
                            kv(
                                ui,
                                &pal,
                                442.0,
                                "Action",
                                if is_boot {
                                    "Boot temporaire (sans écriture)"
                                } else if is_heimdall {
                                    "Flashage avec Heimdall"
                                } else {
                                    "Flashage (écriture)"
                                },
                            );
                            if !is_boot {
                                kv(ui, &pal, 442.0, "Partition", &partition);
                            }
                            if is_heimdall {
                                let mut opts: Vec<&str> = Vec::new();
                                if !self.heimdall_pit_path.trim().is_empty() {
                                    opts.push("PIT");
                                }
                                if self.heimdall_no_reboot {
                                    opts.push("no-reboot");
                                }
                                if self.heimdall_resume {
                                    opts.push("resume");
                                }
                                if self.heimdall_skip_size_check {
                                    opts.push("skip-size-check");
                                }
                                if self.heimdall_tflash {
                                    opts.push("tflash");
                                }
                                if self.heimdall_repartition {
                                    opts.push("repartition");
                                }
                                if !opts.is_empty() {
                                    kv(ui, &pal, 442.0, "Options Heimdall", opts.join(" · "));
                                }
                                if self.heimdall_repartition {
                                    ui.add(
                                        tr_egui_label(
                                            tr_rich(
                                                "Repartitionnement activé : le tableau de partitions sera réécrit. Risque élevé de brick si le PIT ne correspond pas au téléphone.",
                                            )
                                            .font(theme::medium(12.0))
                                            .color(pal.error),
                                        )
                                        .wrap(),
                                    );
                                }
                            }
                            if let Some(i) = &img {
                                kv(
                                    ui,
                                    &pal,
                                    442.0,
                                    "Image",
                                    format!("{} ({})", i.name, format_size(i.size)),
                                );
                                kv(
                                    ui,
                                    &pal,
                                    442.0,
                                    "Type",
                                    if i.kind.is_empty() {
                                        "Image boot Android".to_string()
                                    } else {
                                        i.kind.clone()
                                    },
                                );
                                if i.bootable {
                                    kv(
                                        ui,
                                        &pal,
                                        442.0,
                                        "Correctif",
                                        if i.os_patch.is_empty() {
                                            format!("Android {}", i.os_major)
                                        } else {
                                            format!("{} · Android {}", i.os_patch, i.os_major)
                                        },
                                    );
                                }
                                if !i.sha256.is_empty() {
                                    kv(ui, &pal, 442.0, "SHA-256", &i.sha256);
                                }
                            }
                            kv(
                                ui,
                                &pal,
                                442.0,
                                "Sauvegarde",
                                if is_boot {
                                    "Non nécessaire".to_string()
                                } else if is_heimdall {
                                    "Indisponible avec Heimdall".to_string()
                                } else if backup_on {
                                    backup_guess.display().to_string()
                                } else {
                                    "Désactivée".to_string()
                                },
                            );
                            for c in &warns {
                                let col = if c.level == CheckLevel::Block {
                                    pal.error
                                } else {
                                    pal.warning
                                };
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(format!("{} : {}", c.title, c.detail))
                                            .font(theme::medium(12.0))
                                            .color(col),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                    ui.add_space(10.0);
                    widgets::switch_row(
                        ui,
                        &pal,
                        470.0,
                        "Je comprends les risques",
                        if is_boot {
                            "Je veux démarrer temporairement cette image."
                        } else {
                            "Je veux flasher cette image sur ce téléphone."
                        },
                        &mut agree,
                    );
                    ui.add_space(12.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::pill_button(
                            ui,
                            &pal,
                            Vec2::new(150.0, 48.0),
                            Some(icon),
                            confirm_label,
                            accent_bg,
                            accent_fg,
                            agree,
                        )
                        .clicked()
                        {
                            confirm = true;
                        }
                        ui.add_space(8.0);
                        if widgets::pill_button(
                            ui,
                            &pal,
                            Vec2::new(116.0, 48.0),
                            None,
                            "Annuler",
                            pal.surface_container_highest,
                            pal.on_surface,
                            true,
                        )
                        .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            self.flash_agree = agree;
            if resp.should_close() {
                cancel = true;
            }
            if confirm && agree {
                self.flash_confirm = false;
                self.flash_agree = false;
                self.start_flash(ctx);
            } else if cancel || confirm {
                self.flash_confirm = false;
                self.flash_agree = false;
            }
        }

        if let Some(mode) = self.confirm_reboot {
            let mut confirm = false;
            let mut cancel = false;
            let target = self
                .selected_device()
                .map(|d| format!("{} ({})", d.display_name(), d.serial));
            let resp = egui::Modal::new(egui::Id::unique("confirm_reboot"))
                .backdrop_color(Color32::from_black_alpha(120))
                .frame(
                    egui::Frame::new()
                        .fill(pal.surface_container_high)
                        .corner_radius(32.0)
                        .inner_margin(Margin::same(26)),
                )
                .show(ctx, |ui| {
                    ui.set_width(430.0);
                    let (bg, fg) = if mode.danger() {
                        (pal.error_container, pal.on_error_container)
                    } else {
                        (pal.primary_container, pal.on_primary_container)
                    };
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 28.0, bg);
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        reboot_icon(mode),
                        theme::icons(28.0),
                        fg,
                    );
                    ui.add_space(12.0);
                    tr_label(ui, 
                        tr_rich(mode.confirm_title())
                            .font(theme::bold(22.0))
                            .color(pal.on_surface),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        tr_egui_label(
                            tr_rich(mode.confirm_body())
                                .font(theme::regular(14.0))
                                .color(pal.on_surface_variant),
                        )
                        .wrap(),
                    );
                    if let Some(t) = &target {
                        ui.add_space(8.0);
                        tr_label(ui, 
                            tr_rich(format!("Appareil : {t}"))
                                .font(theme::medium(12.5))
                                .color(pal.on_surface_variant),
                        );
                    }
                    ui.add_space(20.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (c_bg, c_fg) = if mode.danger() {
                            (pal.error, pal.on_error)
                        } else {
                            (pal.primary, pal.on_primary)
                        };
                        if widgets::pill_button(
                            ui,
                            &pal,
                            Vec2::new(140.0, 48.0),
                            None,
                            "Confirmer",
                            c_bg,
                            c_fg,
                            true,
                        )
                        .clicked()
                        {
                            confirm = true;
                        }
                        ui.add_space(8.0);
                        if widgets::pill_button(
                            ui,
                            &pal,
                            Vec2::new(116.0, 48.0),
                            None,
                            "Annuler",
                            pal.surface_container_highest,
                            pal.on_surface,
                            true,
                        )
                        .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            if resp.should_close() {
                cancel = true;
            }
            if confirm {
                self.confirm_reboot = None;
                if let Some(dev) = self.selected_device().cloned() {
                    if dev.adb_shell_ok() && !self.reboot_pending {
                        self.reboot_pending = true;
                        let serial = dev.serial.clone();
                        let tx = self.tx.clone();
                        let ctx = ctx.clone();
                        std::thread::spawn(move || {
                            let output = adb::reboot(&serial, mode);
                            let _ = tx.send(Msg::RebootDone { mode, output });
                            ctx.request_repaint();
                        });
                    }
                }
            } else if cancel {
                self.confirm_reboot = None;
            }
        }

        if let Some((action, package)) = self.confirm_app.clone() {
            let mut confirm = false;
            let mut cancel = false;
            let (title, body, confirm_label, icon) = match action {
                AppAction::ClearData => (
                    "Vider le stockage ?",
                    format!(
                        "Toutes les données de « {package} » seront supprimées : comptes, réglages et fichiers internes. Le cache est inclus. Cette action est irréversible."
                    ),
                    "Effacer",
                    ic::DELETE_SWEEP,
                ),
                AppAction::Uninstall => (
                    "Désinstaller l'application ?",
                    format!(
                        "L'application « {package} » et toutes ses données seront supprimées du téléphone."
                    ),
                    "Désinstaller",
                    ic::DELETE,
                ),
                _ => ("Confirmer ?", String::new(), "Confirmer", ic::WARNING),
            };
            let resp = egui::Modal::new(egui::Id::unique("confirm_app"))
                .backdrop_color(Color32::from_black_alpha(120))
                .frame(
                    egui::Frame::new()
                        .fill(pal.surface_container_high)
                        .corner_radius(32.0)
                        .inner_margin(Margin::same(26)),
                )
                .show(ctx, |ui| {
                    ui.set_width(440.0);
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                    ui.painter()
                        .circle_filled(r.center(), 28.0, pal.error_container);
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        icon,
                        theme::icons(28.0),
                        pal.on_error_container,
                    );
                    ui.add_space(12.0);
                    tr_label(ui, 
                        tr_rich(title)
                            .font(theme::bold(22.0))
                            .color(pal.on_surface),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        tr_egui_label(
                            tr_rich(body)
                                .font(theme::regular(14.0))
                                .color(pal.on_surface_variant),
                        )
                        .wrap(),
                    );
                    if let Some(dev) = self.selected_device() {
                        ui.add_space(8.0);
                        tr_label(ui, 
                            tr_rich(format!(
                                "Appareil : {} ({})",
                                dev.display_name(),
                                dev.serial
                            ))
                            .font(theme::medium(12.5))
                            .color(pal.on_surface_variant),
                        );
                    }
                    ui.add_space(20.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::pill_button(
                            ui,
                            &pal,
                            Vec2::new(156.0, 48.0),
                            None,
                            confirm_label,
                            pal.error,
                            pal.on_error,
                            true,
                        )
                        .clicked()
                        {
                            confirm = true;
                        }
                        ui.add_space(8.0);
                        if widgets::pill_button(
                            ui,
                            &pal,
                            Vec2::new(116.0, 48.0),
                            None,
                            "Annuler",
                            pal.surface_container_highest,
                            pal.on_surface,
                            true,
                        )
                        .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            if resp.should_close() {
                cancel = true;
            }
            if confirm {
                self.confirm_app = None;
                self.run_app_action(ctx, action, package);
            } else if cancel {
                self.confirm_app = None;
            }
        }

        if let Some(kind) = self.odin_confirm {
            let is_pit = kind == OdinConfirm::FlashPit;
            let port = self.odin_port.clone().unwrap_or_default();
            let mut confirm = false;
            let mut cancel = false;
            let resp = egui::Modal::new(egui::Id::unique("confirm_odin"))
                .backdrop_color(Color32::from_black_alpha(140))
                .frame(
                    egui::Frame::new()
                        .fill(pal.surface_container_high)
                        .corner_radius(32.0)
                        .inner_margin(Margin::same(26)),
                )
                .show(ctx, |ui| {
                    ui.set_width(470.0);
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                    ui.painter()
                        .circle_filled(r.center(), 28.0, pal.error_container);
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        ic::FLASH_ON,
                        theme::icons(28.0),
                        pal.on_error_container,
                    );
                    ui.add_space(12.0);
                    tr_label(ui, 
                        tr_rich(if is_pit {
                            "Flasher ce fichier PIT ?"
                        } else {
                            "Lancer le flash Odin ?"
                        })
                        .font(theme::bold(22.0))
                        .color(pal.on_surface),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        tr_egui_label(
                            tr_rich(if is_pit {
                                "Le tableau de partitions du téléphone va être réécrit. Un PIT qui ne correspond pas au modèle peut rendre le téléphone inutilisable. Ne débranchez pas le câble."
                            } else {
                                "Les partitions sélectionnées du téléphone vont être remplacées (BL, AP, CP, CSC, USERDATA). Si le firmware ne correspond pas au modèle ou si le câble est débranché pendant l'écriture, le téléphone peut ne plus démarrer."
                            })
                            .font(theme::regular(14.0))
                            .color(pal.on_surface_variant),
                        )
                        .wrap(),
                    );
                    ui.add_space(10.0);
                    egui::Frame::new()
                        .fill(pal.surface_container_lowest)
                        .corner_radius(18.0)
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width(442.0);
                            ui.spacing_mut().item_spacing.y = 3.0;
                            kv(ui, &pal, 442.0, "Port", &port);
                            if is_pit {
                                let name = Path::new(self.odin_pit_path.trim())
                                    .file_name()
                                    .map(|s| s.to_string_lossy().to_string())
                                    .unwrap_or_else(|| self.odin_pit_path.clone());
                                kv(ui, &pal, 442.0, "PIT", &name);
                            } else {
                                for s in &self.odin_slots {
                                    if s.enabled && !s.path.trim().is_empty() {
                                        let name = Path::new(s.path.trim())
                                            .file_name()
                                            .map(|s| s.to_string_lossy().to_string())
                                            .unwrap_or_else(|| s.path.clone());
                                        kv(ui, &pal, 442.0, s.label, &name);
                                    }
                                }
                            }
                            let mut opts: Vec<&str> = Vec::new();
                            if self.odin_reboot {
                                opts.push("Auto reboot");
                            }
                            if self.odin_recovery {
                                opts.push("Reboot to recovery");
                            }
                            if self.odin_efs_clear {
                                opts.push("EFS clear");
                            }
                            if !opts.is_empty() {
                                kv(ui, &pal, 442.0, "Options", opts.join(" · "));
                            }
                            if self.odin_efs_clear {
                                ui.add(
                                    tr_egui_label(
                                        tr_rich(
                                            "EFS clear activé : les données EFS seront effacées. Risque élevé de perte IMEI / réseau.",
                                        )
                                        .font(theme::medium(12.0))
                                        .color(pal.error),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::pill_button(
                            ui,
                            &pal,
                            Vec2::new(156.0, 48.0),
                            Some(ic::FLASH_ON),
                            if is_pit { "Flasher PIT" } else { "Flasher" },
                            pal.error,
                            pal.on_error,
                            true,
                        )
                        .clicked()
                        {
                            confirm = true;
                        }
                        ui.add_space(8.0);
                        if widgets::pill_button(
                            ui,
                            &pal,
                            Vec2::new(116.0, 48.0),
                            None,
                            "Annuler",
                            pal.surface_container_highest,
                            pal.on_surface,
                            true,
                        )
                        .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            if resp.should_close() {
                cancel = true;
            }
            if confirm {
                self.odin_confirm = None;
                if is_pit {
                    self.odin_flash_pit(ctx);
                } else {
                    self.odin_start_flash(ctx);
                }
            } else if cancel {
                self.odin_confirm = None;
            }
        }
    }

    fn ui_lang_modal(&mut self, ctx: &egui::Context) {
        if !self.lang_open {
            return;
        }
        let pal = self.pal.clone();
        let current = i18n::lang();
        let mut pick: Option<i18n::Lang> = None;
        let resp = egui::Modal::new(egui::Id::unique("lang_modal"))
            .backdrop_color(Color32::from_black_alpha(120))
            .frame(
                egui::Frame::new()
                    .fill(pal.surface_container_high)
                    .corner_radius(32.0)
                    .inner_margin(Margin::same(26)),
            )
            .show(ctx, |ui| {
                ui.set_width(360.0);
                tr_label(
                    ui,
                    tr_rich("Langue")
                        .font(theme::bold(22.0))
                        .color(pal.on_surface),
                );
                ui.add_space(4.0);
                tr_label(
                    ui,
                    tr_rich("Choisissez la langue d'affichage de l'application.")
                        .font(theme::regular(13.0))
                        .color(pal.on_surface_variant),
                );
                ui.add_space(12.0);
                for l in i18n::Lang::ALL {
                    let selected = l == current;
                    let icon = if selected { ic::CHECK_CIRCLE } else { ic::LANGUAGE };
                    if widgets::list_row(
                        ui,
                        &pal,
                        360.0,
                        54.0,
                        icon,
                        l.name(),
                        l.code(),
                        selected.then_some((ic::CHECK_CIRCLE, pal.primary)),
                        selected,
                    )
                    .clicked()
                    {
                        pick = Some(l);
                    }
                    ui.add_space(6.0);
                }
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::pill_button(
                        ui,
                        &pal,
                        Vec2::new(112.0, 44.0),
                        None,
                        "Fermer",
                        pal.surface_container_highest,
                        pal.on_surface,
                        true,
                    )
                    .clicked()
                    {
                        self.lang_open = false;
                    }
                });
            });
        if resp.should_close() {
            self.lang_open = false;
        }
        if let Some(l) = pick {
            i18n::set_lang(l);
            self.lang_open = false;
            ctx.request_repaint();
        }
    }

    fn ui_snackbar(&mut self, ctx: &egui::Context) {
        let Some(s) = &self.snack else { return };
        let age = s.at.elapsed().as_secs_f32();
        if age > 4.0 {
            self.snack = None;
            return;
        }
        let pal = self.pal.clone();
        let (bg, fg) = if s.error {
            (pal.error_container, pal.on_error_container)
        } else {
            (pal.inverse_surface, pal.inverse_on_surface)
        };
        egui::Area::new(egui::Id::unique("snackbar"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, [0.0, -22.0])
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(bg)
                    .corner_radius(18.0)
                    .inner_margin(Margin::symmetric(20, 13))
                    .show(ui, |ui| {
                        tr_label(ui, 
                            tr_rich(&s.text)
                                .font(theme::medium(13.5))
                                .color(fg),
                        );
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

impl eframe::App for MultiToolApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_messages(&ctx);
        self.poll_scrcpy(&ctx);

        self.ui_sidebar(ui);
        self.ui_content(ui);

        self.ui_dialogs(&ctx);
        self.ui_lang_modal(&ctx);
        self.ui_snackbar(&ctx);
    }
}

// ------------------------------------------------------------------ helpers

fn collect_devices() -> (Result<Vec<Device>, String>, Vec<String>) {
    let fastboot = flash::fastboot_devices();
    let heimdall = flash::heimdall_detect();
    let mut res = adb::list_devices();
    let download_dev = || Device {
        serial: "samsung-download".to_string(),
        state: "download".to_string(),
        model: "Téléphone Samsung".to_string(),
        product: "Heimdall".to_string(),
        device: String::new(),
    };
    if let Ok(devs) = &mut res {
        for serial in &fastboot {
            if !devs.iter().any(|d| &d.serial == serial) {
                devs.push(Device {
                    serial: serial.clone(),
                    state: "fastboot".to_string(),
                    model: String::new(),
                    product: String::new(),
                    device: String::new(),
                });
            }
        }
        if heimdall && !devs.iter().any(|d| d.is_heimdall()) {
            devs.push(download_dev());
        }
    } else if heimdall {
        res = Ok(vec![download_dev()]);
    }
    (res, fastboot)
}

fn device_dot(dev: &Device, pal: &Palette) -> Color32 {
    if dev.online() {
        pal.online
    } else if dev.adb_available()
        || dev.is_fastboot()
        || dev.is_heimdall()
        || dev.state == "unauthorized"
    {
        pal.warning
    } else {
        pal.error
    }
}

fn adb_not_ready_toast(dev: &Device) -> &'static str {
    if dev.is_fastboot() {
        "Le téléphone est en mode Bootloader (Fastboot)."
    } else if dev.is_heimdall() {
        "Le téléphone est en mode Download (Heimdall) : ADB n'est pas disponible."
    } else if dev.adb_available() {
        "ADB est actif dans ce mode, mais cette fonction nécessite Android démarré."
    } else {
        "L'appareil n'est pas prêt (débogage USB non autorisé ?)."
    }
}

fn spawn_poller(tx: Sender<Msg>, ctx: egui::Context) {
    std::thread::spawn(move || loop {
        let (res, fb) = collect_devices();
        if tx.send(Msg::Devices(res)).is_err() {
            break;
        }
        let _ = tx.send(Msg::Fastboot(fb));
        let _ = tx.send(Msg::OdinDevices(odin::list_ports()));
        ctx.request_repaint();
        std::thread::sleep(Duration::from_millis(2000));
    });
}

fn spawn_refresh(tx: Sender<Msg>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let (res, fb) = collect_devices();
        let _ = tx.send(Msg::Devices(res));
        let _ = tx.send(Msg::Fastboot(fb));
        let _ = tx.send(Msg::OdinDevices(odin::list_ports()));
        ctx.request_repaint();
    });
}

/// Single background worker that reads app labels and icons one by one.
fn spawn_meta_worker(rx: Receiver<MetaRequest>, tx: Sender<Msg>, ctx: egui::Context) {
    std::thread::spawn(move || {
        while let Ok(req) = rx.recv() {
            let meta = crate::apkmeta::load_meta(&req.serial, &req.package, &req.apk_path);
            let _ = tx.send(Msg::AppMeta {
                serial: req.serial,
                package: req.package,
                label: meta.label,
                icon: meta.icon,
                ok: meta.ok,
            });
            ctx.request_repaint();
        }
    });
}

fn reboot_colors(mode: RebootMode, pal: &Palette) -> (Color32, Color32) {
    match mode {
        RebootMode::System => (pal.primary_container, pal.on_primary_container),
        RebootMode::Recovery => (pal.secondary_container, pal.on_secondary_container),
        RebootMode::Bootloader => (pal.tertiary_container, pal.on_tertiary_container),
        RebootMode::Fastboot => (pal.primary_container, pal.on_primary_container),
        RebootMode::Edl => (pal.secondary_container, pal.on_secondary_container),
        RebootMode::Download => (pal.tertiary_container, pal.on_tertiary_container),
        RebootMode::PowerOff => (pal.error_container, pal.on_error_container),
    }
}

fn reboot_icon(mode: RebootMode) -> &'static str {
    match mode {
        RebootMode::System => ic::RESTART_ALT,
        RebootMode::Recovery => ic::SETTINGS_BACKUP_RESTORE,
        RebootMode::Bootloader => ic::BUILD,
        RebootMode::Fastboot => ic::DEVELOPER_MODE,
        RebootMode::Edl => ic::USB,
        RebootMode::Download => ic::DOWNLOAD,
        RebootMode::PowerOff => ic::POWER_SETTINGS_NEW,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CheckLevel {
    Ok,
    Warn,
    Block,
}

#[derive(Clone)]
struct FlashCheck {
    level: CheckLevel,
    title: String,
    detail: String,
}

fn push_check(
    out: &mut Vec<FlashCheck>,
    level: CheckLevel,
    title: impl Into<String>,
    detail: impl Into<String>,
) {
    out.push(FlashCheck {
        level,
        title: tr(&title.into()),
        detail: tr(&detail.into()),
    });
}

fn odin_file_supported(name: &str) -> bool {
    let n = name.to_lowercase();
    [".tar.md5", ".tar", ".md5", ".img", ".bin", ".lz4", ".pit"]
        .iter()
        .any(|e| n.ends_with(e))
}

fn odin_member_key(m: &(String, String, String, u64)) -> String {
    format!("{}|{}|{}", m.0, m.1, m.2)
}

fn option_chip(ui: &mut Ui, pal: &Palette, value: &mut bool, label: &str, tip: &str) {
    let label = tr(label);
    let tip = tr(tip);
    let (bg, fg) = if *value {
        (pal.primary, pal.on_primary)
    } else {
        (pal.surface_container_highest, pal.on_surface)
    };
    if widgets::chip(ui, bg, fg, &label, false)
        .on_hover_text(tip)
        .clicked()
    {
        *value = !*value;
    }
}

fn pit_path_field(
    ui: &mut Ui,
    pal: &Palette,
    inner_w: f32,
    value: &mut String,
    hint: &str,
) {
    let hint = tr(hint);
    egui::Frame::new()
        .fill(pal.surface_container_highest)
        .corner_radius(16.0)
        .inner_margin(Margin {
            left: 12,
            right: 8,
            top: 2,
            bottom: 2,
        })
        .show(ui, |ui| {
            ui.set_width((inner_w - 24.0).max(80.0));
            ui.horizontal(|ui| {
                tr_label(ui, 
                    tr_rich(ic::DATA_OBJECT)
                        .font(theme::icons(17.0))
                        .color(pal.on_surface_variant),
                );
                ui.add(
                    egui::TextEdit::singleline(value)
                        .font(mono(13.0))
                        .frame(egui::Frame::NONE)
                        .desired_width((ui.available_width() - 4.0).max(60.0))
                        .hint_text(
                            tr_rich(hint)
                                .font(theme::regular(12.0))
                                .color(theme::with_alpha(pal.on_surface_variant, 170)),
                        )
                        .text_color(pal.on_surface)
                        .margin(Margin::symmetric(4, 8)),
                );
            });
        });
}

fn spec_card(
    ui: &mut Ui,
    pal: &Palette,
    width: f32,
    icon: &str,
    title: &str,
    body: impl FnOnce(&mut Ui),
) {
    let title = tr(title);
    egui::Frame::new()
        .fill(pal.surface_container_low)
        .corner_radius(28.0)
        .inner_margin(Margin::symmetric(18, 16))
        .show(ui, |ui| {
            let inner_w = (width - 36.0).max(120.0);
            ui.set_width(inner_w);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                ui.painter()
                    .circle_filled(r.center(), 17.0, theme::with_alpha(pal.primary, 30));
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    icon,
                    theme::icons(18.0),
                    pal.primary,
                );
                ui.add_space(2.0);
                tr_label(ui, 
                    tr_rich(title)
                        .font(theme::medium(17.0))
                        .color(pal.on_surface),
                );
            });
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.y = 5.0;
            body(ui);
        });
}

fn kv(ui: &mut Ui, pal: &Palette, width: f32, label: &str, value: impl AsRef<str>) {
    let label = tr(label);
    let value = tr(value.as_ref());
    let value = if value.trim().is_empty() { "—".to_string() } else { value };
    let label_w = (width * 0.38).clamp(104.0, 160.0);
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(label_w, 20.0), Sense::hover());
        let font = theme::regular(12.5);
        let text = widgets::ellipsize(ui.painter(), &label, &font, label_w - 8.0);
        ui.painter().text(
            egui::Pos2::new(rect.left(), rect.top() + 10.0),
            Align2::LEFT_CENTER,
            text,
            font,
            pal.on_surface_variant,
        );
        ui.add(
            tr_egui_label(
                tr_rich(value)
                    .font(theme::medium(13.0))
                    .color(pal.on_surface),
            )
            .wrap(),
        );
    });
}

fn fr_num(v: f32, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    if decimals == 0 && s.ends_with(".0") {
        s.trim_end_matches(".0").to_string()
    } else {
        s.replace('.', ",")
    }
}

fn fr_iso_date(raw: &str) -> String {
    let parts: Vec<&str> = raw.trim().split('-').collect();
    if parts.len() == 3 && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit())) {
        format!("{}/{}/{}", parts[2], parts[1], parts[0])
    } else {
        raw.to_string()
    }
}

fn fmt_timeout(ms: u32) -> String {
    if ms == 0 {
        return "Jamais".to_string();
    }
    let secs = ms / 1000;
    if secs >= 60 && secs % 60 == 0 {
        format!("{} min", secs / 60)
    } else if secs >= 60 {
        format!("{} min {} s", secs / 60, secs % 60)
    } else {
        format!("{secs} s")
    }
}

fn selinux_label(v: &str) -> String {
    match v.trim() {
        "Enforcing" => "Actif (Enforcing)".to_string(),
        "Permissive" => "Permissif (Permissive)".to_string(),
        "Disabled" => "Désactivé".to_string(),
        other => other.to_string(),
    }
}

fn verified_boot_label(v: &str) -> String {
    match v.trim() {
        "green" => "Vert (officiel)".to_string(),
        "orange" => "Orange (déverrouillé)".to_string(),
        "yellow" => "Jaune (clé personnalisée)".to_string(),
        "red" => "Rouge (échec de vérification)".to_string(),
        other => other.to_string(),
    }
}

fn split_gles(raw: &str) -> (String, String) {
    let mut it = raw.splitn(4, ' ');
    let a = it.next().unwrap_or("");
    let b = it.next().unwrap_or("");
    let c = it.next().unwrap_or("");
    let rest = it.next().unwrap_or("");
    let ver = format!("{a} {b} {c}").trim().to_string();
    (ver, rest.trim().to_string())
}

fn fmt_ram(kb: u64) -> String {
    if kb == 0 {
        return String::new();
    }
    fr_num(kb as f32 / 1_048_576.0, 2) + " Go"
}

fn sim_state_label(raw: &str) -> String {
    let parts: Vec<String> = raw
        .split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| {
            match s {
                "LOADED" => "Chargée",
                "ABSENT" => "Absente",
                "READY" => "Prête",
                "NOT_READY" => "Non prête",
                "PIN_REQUIRED" => "PIN requis",
                "PUK_REQUIRED" => "PUK requis",
                "NETWORK_LOCKED" => "Bloquée réseau",
                "CARD_IO_ERROR" => "Erreur de lecture",
                "CARD_RESTRICTED" => "Restreinte",
                "PERM_DISABLED" => "Désactivée",
                "UNKNOWN" => "Inconnue",
                other => other,
            }
            .to_string()
        })
        .collect();
    if parts.is_empty() {
        "—".to_string()
    } else {
        parts.join(", ")
    }
}

fn cam_level_label(level: u32) -> &'static str {
    match level {
        0 => "Limited",
        1 => "Full",
        2 => "Legacy",
        3 => "Level 3",
        _ => "Inconnu",
    }
}

fn format_size(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.2} Go", bytes as f64 / 1e9)
    } else if bytes >= 1_000_000 {
        format!("{:.1} Mo", bytes as f64 / 1e6)
    } else {
        format!("{} Ko", (bytes / 1000).max(1))
    }
}

fn display_path(path: &Path) -> String {
    let s = path.to_string_lossy().to_string();
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= 42 {
        s
    } else {
        let tail: String = chars[chars.len() - 39..].iter().collect();
        format!("…{tail}")
    }
}
