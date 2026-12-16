//! Material 3 Expressive theme: colours, fonts, icons and global egui styling.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Theme,
    ThemePreference, Visuals,
};

fn hex(v: u32) -> Color32 {
    Color32::from_rgb(((v >> 16) & 0xff) as u8, ((v >> 8) & 0xff) as u8, (v & 0xff) as u8)
}

pub fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Material 3 colour roles used by the application.
#[allow(dead_code)]
#[derive(Clone)]
pub struct Palette {
    pub primary: Color32,
    pub on_primary: Color32,
    pub primary_container: Color32,
    pub on_primary_container: Color32,
    pub secondary: Color32,
    pub on_secondary: Color32,
    pub secondary_container: Color32,
    pub on_secondary_container: Color32,
    pub tertiary: Color32,
    pub on_tertiary: Color32,
    pub tertiary_container: Color32,
    pub on_tertiary_container: Color32,
    pub error: Color32,
    pub on_error: Color32,
    pub error_container: Color32,
    pub on_error_container: Color32,
    pub surface: Color32,
    pub on_surface: Color32,
    pub surface_variant: Color32,
    pub on_surface_variant: Color32,
    pub outline: Color32,
    pub outline_variant: Color32,
    pub surface_container_lowest: Color32,
    pub surface_container_low: Color32,
    pub surface_container: Color32,
    pub surface_container_high: Color32,
    pub surface_container_highest: Color32,
    pub inverse_surface: Color32,
    pub inverse_on_surface: Color32,
    pub inverse_primary: Color32,
    pub online: Color32,
    pub warning: Color32,
}

impl Palette {
    pub fn for_mode(dark: bool) -> Self {
        if dark {
            Self::dark()
        } else {
            Self::light()
        }
    }

    pub fn light() -> Self {
        Self {
            primary: hex(0x6750A4),
            on_primary: hex(0xFFFFFF),
            primary_container: hex(0xEADDFF),
            on_primary_container: hex(0x21005D),
            secondary: hex(0x625B71),
            on_secondary: hex(0xFFFFFF),
            secondary_container: hex(0xE8DEF8),
            on_secondary_container: hex(0x1D192B),
            tertiary: hex(0x7D5260),
            on_tertiary: hex(0xFFFFFF),
            tertiary_container: hex(0xFFD8E4),
            on_tertiary_container: hex(0x31111D),
            error: hex(0xB3261E),
            on_error: hex(0xFFFFFF),
            error_container: hex(0xF9DEDC),
            on_error_container: hex(0x410E0B),
            surface: hex(0xFEF7FF),
            on_surface: hex(0x1D1B20),
            surface_variant: hex(0xE7E0EC),
            on_surface_variant: hex(0x49454F),
            outline: hex(0x79747E),
            outline_variant: hex(0xCAC4D0),
            surface_container_lowest: hex(0xFFFFFF),
            surface_container_low: hex(0xF7F2FA),
            surface_container: hex(0xF3EDF7),
            surface_container_high: hex(0xECE6F0),
            surface_container_highest: hex(0xE6E0E9),
            inverse_surface: hex(0x322F35),
            inverse_on_surface: hex(0xF5EFF7),
            inverse_primary: hex(0xD0BCFF),
            online: hex(0x2E7D32),
            warning: hex(0xB26A00),
        }
    }

    pub fn dark() -> Self {
        Self {
            primary: hex(0xD0BCFF),
            on_primary: hex(0x381E72),
            primary_container: hex(0x4F378B),
            on_primary_container: hex(0xEADDFF),
            secondary: hex(0xCCC2DC),
            on_secondary: hex(0x332D41),
            secondary_container: hex(0x4A4458),
            on_secondary_container: hex(0xE8DEF8),
            tertiary: hex(0xEFB8C8),
            on_tertiary: hex(0x492532),
            tertiary_container: hex(0x633B48),
            on_tertiary_container: hex(0xFFD8E4),
            error: hex(0xF2B8B5),
            on_error: hex(0x601410),
            error_container: hex(0x8C1D18),
            on_error_container: hex(0xF9DEDC),
            surface: hex(0x141218),
            on_surface: hex(0xE6E0E9),
            surface_variant: hex(0x49454F),
            on_surface_variant: hex(0xCAC4D0),
            outline: hex(0x938F99),
            outline_variant: hex(0x49454F),
            surface_container_lowest: hex(0x0F0D13),
            surface_container_low: hex(0x1D1B20),
            surface_container: hex(0x211F26),
            surface_container_high: hex(0x2B2930),
            surface_container_highest: hex(0x36343B),
            inverse_surface: hex(0xE6E0E9),
            inverse_on_surface: hex(0x322F35),
            inverse_primary: hex(0x6750A4),
            online: hex(0x81C784),
            warning: hex(0xFFB74D),
        }
    }
}

// Fixed colours for the terminal surface (always dark, like a real console).
pub const TERM_BG: Color32 = Color32::from_rgb(0x15, 0x12, 0x1B);
pub const TERM_FG: Color32 = Color32::from_rgb(0xE9, 0xE3, 0xF1);
pub const TERM_PROMPT: Color32 = Color32::from_rgb(0xCF, 0xBC, 0xFF);
pub const TERM_DIM: Color32 = Color32::from_rgb(0x9A, 0x93, 0xA6);
pub const TERM_ERR: Color32 = Color32::from_rgb(0xFF, 0xB4, 0xAB);

/// Material Icons Round codepoints.
#[allow(dead_code)]
pub mod ic {
    pub const TERMINAL: &str = "\u{eb8e}";
    pub const SYSTEM_UPDATE: &str = "\u{e62a}";
    pub const POWER_SETTINGS_NEW: &str = "\u{e8ac}";
    pub const RESTART_ALT: &str = "\u{f053}";
    pub const BUILD: &str = "\u{e869}";
    pub const FOLDER: &str = "\u{e2c7}";
    pub const FOLDER_OPEN: &str = "\u{e2c8}";
    pub const ANDROID: &str = "\u{e859}";
    pub const SMART_PHONE: &str = "\u{e32c}";
    pub const REFRESH: &str = "\u{e5d5}";
    pub const CLOSE: &str = "\u{e5cd}";
    pub const CHECK_CIRCLE: &str = "\u{e86c}";
    pub const RADIO_UNCHECKED: &str = "\u{e836}";
    pub const CHEVRON_RIGHT: &str = "\u{e5cc}";
    pub const ARROW_UPWARD: &str = "\u{e5d8}";
    pub const HOME: &str = "\u{e88a}";
    pub const LIGHT_MODE: &str = "\u{e518}";
    pub const DARK_MODE: &str = "\u{e51c}";
    pub const SEND: &str = "\u{e163}";
    pub const ERROR: &str = "\u{e000}";
    pub const WARNING: &str = "\u{e002}";
    pub const INFO: &str = "\u{e88e}";
    pub const DELETE_SWEEP: &str = "\u{e16c}";
    pub const INSTALL_MOBILE: &str = "\u{eb72}";
    pub const SETTINGS_BACKUP_RESTORE: &str = "\u{e8ba}";
    pub const DEVELOPER_MODE: &str = "\u{e1b0}";
    pub const USB: &str = "\u{e1e0}";
    pub const DOWNLOAD: &str = "\u{f090}";
    pub const TASK_ALT: &str = "\u{e2e6}";
    pub const HOURGLASS_TOP: &str = "\u{ea5b}";
    pub const DATA_OBJECT: &str = "\u{ead3}";
    pub const DEVELOPER_BOARD: &str = "\u{e30d}";
    pub const WIDGETS: &str = "\u{e75e}";
    pub const APPS: &str = "\u{e5c3}";
    pub const SEARCH: &str = "\u{e8b6}";
    pub const DELETE: &str = "\u{e872}";
    pub const CLEANING_SERVICES: &str = "\u{f0ff}";
    pub const STOP: &str = "\u{e047}";
    pub const CAST_CONNECTED: &str = "\u{e308}";
    pub const PLAY_ARROW: &str = "\u{e037}";
    pub const STOP_CIRCLE: &str = "\u{ef71}";
    pub const ASPECT_RATIO: &str = "\u{e85b}";
    pub const BATTERY_FULL: &str = "\u{e1a4}";
    pub const BLUETOOTH: &str = "\u{e1a7}";
    pub const CELL_TOWER: &str = "\u{ebba}";
    pub const EXPAND_LESS: &str = "\u{e5ce}";
    pub const EXPAND_MORE: &str = "\u{e5cf}";
    pub const MEMORY: &str = "\u{e322}";
    pub const NFC: &str = "\u{e1bb}";
    pub const PERM_DEVICE_INFORMATION: &str = "\u{e8a5}";
    pub const PHOTO_CAMERA: &str = "\u{e412}";
    pub const SECURITY: &str = "\u{e32a}";
    pub const SENSORS: &str = "\u{e51e}";
    pub const SIM_CARD: &str = "\u{e32b}";
    pub const SPEED: &str = "\u{e9e4}";
    pub const STORAGE: &str = "\u{e1db}";
    pub const WIFI: &str = "\u{e63e}";
    pub const FLASH_ON: &str = "\u{e3e7}";
    pub const SHIELD: &str = "\u{e9e0}";
    pub const REMOVE: &str = "\u{e15b}";
    pub const LANGUAGE: &str = "\u{e894}";
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "roboto".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Roboto-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "roboto_medium".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Roboto-Medium.ttf"
        ))),
    );
    fonts.font_data.insert(
        "roboto_bold".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Roboto-Bold.ttf"
        ))),
    );
    fonts.font_data.insert(
        "material_icons".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/MaterialIconsRound-Regular.otf"
        ))),
    );

    if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
        fam.insert(0, "roboto".into());
    }
    fonts
        .families
        .entry(FontFamily::Name("medium".into()))
        .or_default()
        .extend(["roboto_medium".into(), "roboto".into()]);
    fonts
        .families
        .entry(FontFamily::Name("bold".into()))
        .or_default()
        .extend(["roboto_bold".into(), "roboto".into()]);
    fonts
        .families
        .entry(FontFamily::Name("icons".into()))
        .or_default()
        .push("material_icons".into());

    ctx.set_fonts(fonts);
}

pub fn apply_style(ctx: &egui::Context, pal: &Palette, dark: bool) {
    ctx.set_theme(if dark {
        ThemePreference::Dark
    } else {
        ThemePreference::Light
    });

    let mut visuals = if dark { Visuals::dark() } else { Visuals::light() };
    visuals.override_text_color = Some(pal.on_surface);
    visuals.panel_fill = pal.surface;
    visuals.window_fill = pal.surface_container;
    visuals.extreme_bg_color = pal.surface_container_highest;
    visuals.selection.bg_fill = with_alpha(pal.primary, 90);
    visuals.selection.stroke = Stroke::new(1.0, pal.primary);
    ctx.set_visuals_of(
        if dark { Theme::Dark } else { Theme::Light },
        visuals.clone(),
    );
    ctx.set_visuals(visuals);

    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 8.0);
        style.text_styles.insert(TextStyle::Body, regular(14.5));
        style.text_styles.insert(TextStyle::Button, medium(14.5));
        style.text_styles.insert(TextStyle::Heading, bold(24.0));
        style.text_styles.insert(TextStyle::Monospace, mono(13.5));
        style.text_styles.insert(TextStyle::Small, regular(11.5));
        style.interaction.tooltip_delay = 0.35;
    });
}
