//! Custom-drawn Material 3 Expressive widgets for egui.

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};

use crate::theme::{self, ic, Palette};

pub fn activate(ui: &Ui, resp: &Response) -> bool {
    resp.clicked()
        || (resp.has_focus()
            && ui.input(|i| {
                i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)
            }))
}

pub fn ellipsize(painter: &egui::Painter, text: &str, font: &FontId, max_w: f32) -> String {
    if max_w <= 0.0 {
        return String::new();
    }
    let full = painter.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE);
    if full.size().x <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut s: String = chars[..mid].iter().collect();
        s.push('…');
        let w = painter
            .layout_no_wrap(s, font.clone(), Color32::WHITE)
            .size()
            .x;
        if w <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 {
        "…".to_string()
    } else {
        let mut s: String = chars[..lo].iter().collect();
        s.push('…');
        s
    }
}

/// Round icon button, diameter x diameter.
pub fn icon_button(
    ui: &mut Ui,
    pal: &Palette,
    icon: &str,
    diameter: f32,
    bg: Color32,
    fg: Color32,
    hover_bg: Color32,
    tooltip: &str,
) -> Response {
    let tooltip = crate::i18n::tr(tooltip);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click());
    let hovered = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let fill = theme::mix(bg, hover_bg, hovered);
    let pressed = resp.is_pointer_button_down_on();
    let r = if pressed { rect.shrink(diameter * 0.04) } else { rect };
    let p = ui.painter();
    p.circle_filled(r.center(), r.width() * 0.5, fill);
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        icon,
        theme::icons(diameter * 0.52),
        fg,
    );
    if resp.has_focus() {
        p.circle_stroke(
            rect.center(),
            rect.width() * 0.5 + 2.0,
            Stroke::new(2.0, pal.primary),
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(&tooltip)
}

/// Filled pill button with optional leading icon.
#[allow(clippy::too_many_arguments)]
pub fn pill_button(
    ui: &mut Ui,
    pal: &Palette,
    size: Vec2,
    icon: Option<&str>,
    label: &str,
    bg: Color32,
    fg: Color32,
    enabled: bool,
) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let hovered = if enabled {
        ui.ctx()
            .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12)
    } else {
        0.0
    };
    let base_bg = if enabled {
        bg
    } else {
        theme::mix(bg, pal.surface, 0.55)
    };
    let base_fg = if enabled {
        fg
    } else {
        theme::with_alpha(fg, 115)
    };
    let mut fill = theme::mix(base_bg, base_fg, 0.08 * hovered);
    let pressed = resp.is_pointer_button_down_on() && enabled;
    if pressed {
        fill = theme::mix(base_bg, base_fg, 0.06);
    }
    let radius = (size.y * 0.5).min(28.0);
    let r = if pressed { rect.shrink(1.5) } else { rect };
    let p = ui.painter();
    p.rect_filled(r, radius, fill);

    let label = crate::i18n::tr(label);
    let label_galley = p.layout_no_wrap(label, theme::medium(14.5), base_fg);
    let icon_w = if icon.is_some() { 19.0 + 8.0 } else { 0.0 };
    let total = icon_w + label_galley.size().x;
    let start_x = r.center().x - total * 0.5;
    if let Some(ic) = icon {
        p.text(
            Pos2::new(start_x + 9.5, r.center().y),
            Align2::CENTER_CENTER,
            ic,
            theme::icons(19.0),
            base_fg,
        );
    }
    p.galley(
        Pos2::new(
            start_x + icon_w,
            r.center().y - label_galley.size().y * 0.5,
        ),
        label_galley,
        base_fg,
    );
    if resp.has_focus() {
        p.rect_stroke(
            rect.expand(2.0),
            radius + 2.0,
            Stroke::new(2.0, pal.primary),
            StrokeKind::Outside,
        );
    }
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Navigation item for the sidebar (pill shaped when selected).
pub fn nav_item(
    ui: &mut Ui,
    pal: &Palette,
    icon: &str,
    label: &str,
    selected: bool,
    width: f32,
    enabled: bool,
) -> Response {
    let label = crate::i18n::tr(label);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 52.0), Sense::click());
    let hovered = if enabled {
        ui.ctx()
            .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12)
    } else {
        0.0
    };
    let bg = if selected {
        pal.secondary_container
    } else {
        theme::mix(Color32::TRANSPARENT, pal.surface_container_high, hovered)
    };
    let fg = if !enabled {
        theme::with_alpha(pal.on_surface_variant, 95)
    } else if selected {
        pal.on_secondary_container
    } else {
        pal.on_surface_variant
    };
    let p = ui.painter();
    p.rect_filled(rect, 26.0, bg);
    p.text(
        Pos2::new(rect.left() + 24.0, rect.center().y),
        Align2::CENTER_CENTER,
        icon,
        theme::icons(22.0),
        fg,
    );
    p.text(
        Pos2::new(rect.left() + 48.0, rect.center().y),
        Align2::LEFT_CENTER,
        &label,
        if selected {
            theme::bold(15.0)
        } else {
            theme::medium(15.0)
        },
        fg,
    );
    if resp.has_focus() {
        p.rect_stroke(
            rect.expand(2.0),
            28.0,
            Stroke::new(2.0, pal.primary),
            StrokeKind::Outside,
        );
    }
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp.on_hover_cursor(CursorIcon::NotAllowed)
    }
}

/// Small clickable chip.
pub fn chip(
    ui: &mut Ui,
    bg: Color32,
    fg: Color32,
    label: &str,
    mono_font: bool,
) -> Response {
    let font = if mono_font {
        theme::mono(12.0)
    } else {
        theme::medium(12.5)
    };
    let label = crate::i18n::tr(label);
    let w = ui
        .painter()
        .layout_no_wrap(label.clone(), font.clone(), fg)
        .size()
        .x;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w + 26.0, 32.0), Sense::click());
    let hovered = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let fill = theme::mix(bg, fg, 0.10 * hovered);
    let p = ui.painter();
    p.rect_filled(rect, 16.0, fill);
    p.text(rect.center(), Align2::CENTER_CENTER, &label, font, fg);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Non-interactive badge / pill label.
pub fn badge(ui: &mut Ui, bg: Color32, fg: Color32, text: &str) {
    let text = crate::i18n::tr(text);
    let font = theme::medium(12.0);
    let w = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), fg)
        .size()
        .x;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w + 22.0, 28.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 14.0, bg);
    p.text(rect.center(), Align2::CENTER_CENTER, &text, font, fg);
}

/// Small label without interaction, with a background dot.
pub fn status_chip(ui: &mut Ui, bg: Color32, fg: Color32, dot: Color32, text: &str) {
    let text = crate::i18n::tr(text);
    let font = theme::medium(12.5);
    let tw = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), fg)
        .size()
        .x;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(tw + 42.0, 34.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 17.0, bg);
    p.circle_filled(
        Pos2::new(rect.left() + 17.0, rect.center().y),
        4.5,
        dot,
    );
    p.text(
        Pos2::new(rect.left() + 29.0, rect.center().y),
        Align2::LEFT_CENTER,
        &text,
        font,
        fg,
    );
}

/// Big tonal card-button used for the reboot actions.
#[allow(clippy::too_many_arguments)]
pub fn tonal_button(
    ui: &mut Ui,
    pal: &Palette,
    size: Vec2,
    icon: &str,
    title: &str,
    subtitle: &str,
    bg: Color32,
    fg: Color32,
    enabled: bool,
) -> Response {
    let title = crate::i18n::tr(title);
    let subtitle = crate::i18n::tr(subtitle);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.14);
    let pressed = resp.is_pointer_button_down_on();
    let base_bg = if enabled {
        bg
    } else {
        theme::mix(bg, pal.surface, 0.55)
    };
    let base_fg = if enabled {
        fg
    } else {
        theme::with_alpha(fg, 115)
    };
    let mut fill = theme::mix(base_bg, base_fg, 0.09 * hovered);
    if pressed && enabled {
        fill = theme::mix(base_bg, base_fg, 0.06);
    }
    let r = if pressed && enabled {
        rect.shrink(1.5)
    } else {
        rect
    };
    let p = ui.painter();
    p.rect_filled(r, 28.0, fill);

    let c = Pos2::new(r.left() + 24.0 + 22.0, r.top() + 24.0 + 22.0);
    p.circle_filled(
        c,
        22.0,
        theme::with_alpha(base_fg, if enabled { 30 } else { 18 }),
    );
    p.text(c, Align2::CENTER_CENTER, icon, theme::icons(23.0), base_fg);

    let tx = r.left() + 24.0 + 44.0 + 14.0;
    let max_w = (r.right() - 20.0 - tx).max(60.0);
    let g_title = p.layout_no_wrap(title, theme::medium(16.5), base_fg);
    let g_sub = p.layout(
        subtitle,
        theme::regular(12.0),
        theme::with_alpha(base_fg, if enabled { 205 } else { 150 }),
        max_w,
    );
    let total_h = g_title.size().y + 4.0 + g_sub.size().y;
    let top = r.center().y - total_h * 0.5;
    let th = g_title.size().y;
    p.galley(Pos2::new(tx, top), g_title, base_fg);
    p.galley(Pos2::new(tx, top + th + 4.0), g_sub, base_fg);

    if resp.has_focus() {
        p.rect_stroke(
            rect.expand(2.0),
            30.0,
            Stroke::new(2.0, pal.primary),
            StrokeKind::Outside,
        );
    }
    let resp = resp.on_hover_cursor(if enabled {
        CursorIcon::PointingHand
    } else {
        CursorIcon::Default
    });
    if enabled {
        resp
    } else {
        resp.on_hover_text(crate::i18n::tr("Aucun appareil connecté"))
    }
}

fn paint_switch(p: &egui::Painter, rect: Rect, t: f32, pal: &Palette) {
    let radius = rect.height() * 0.5;
    let track = theme::mix(pal.surface_container_highest, pal.primary, t);
    p.rect_filled(rect, radius, track);
    if t < 0.99 {
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(2.0, theme::mix(pal.outline, pal.primary, t)),
            StrokeKind::Inside,
        );
    }
    let thumb_r = 8.0 + 4.0 * t;
    let pad = 16.0;
    let cx = rect.left() + pad + (rect.width() - 2.0 * pad) * t;
    let thumb = theme::mix(pal.outline, pal.on_primary, t);
    p.circle_filled(Pos2::new(cx, rect.center().y), thumb_r, thumb);
}

/// Row with a title, a subtitle and a Material 3 switch.
pub fn switch_row(
    ui: &mut Ui,
    pal: &Palette,
    width: f32,
    title: &str,
    subtitle: &str,
    checked: &mut bool,
) -> Response {
    let title = crate::i18n::tr(title);
    let subtitle = crate::i18n::tr(subtitle);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 58.0), Sense::click());
    let hovered = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let p = ui.painter();
    if hovered > 0.0 {
        p.rect_filled(
            rect,
            16.0,
            theme::with_alpha(pal.surface_container_high, (hovered * 170.0) as u8),
        );
    }
    let text_x = rect.left() + 12.0;
    let max_w = (rect.right() - 76.0 - text_x).max(40.0);
    let t_title = ellipsize(p, &title, &theme::medium(14.5), max_w);
    let t_sub = ellipsize(p, &subtitle, &theme::regular(12.0), max_w);
    p.text(
        Pos2::new(text_x, rect.top() + 19.0),
        Align2::LEFT_CENTER,
        t_title,
        theme::medium(14.5),
        pal.on_surface,
    );
    p.text(
        Pos2::new(text_x, rect.top() + 40.0),
        Align2::LEFT_CENTER,
        t_sub,
        theme::regular(12.0),
        pal.on_surface_variant,
    );
    let track = Rect::from_min_size(
        Pos2::new(rect.right() - 12.0 - 52.0, rect.center().y - 16.0),
        Vec2::new(52.0, 32.0),
    );
    let t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("t"), *checked, 0.18);
    paint_switch(p, track, t, pal);
    if resp.has_focus() {
        p.rect_stroke(
            rect.shrink(1.0),
            16.0,
            Stroke::new(2.0, pal.primary),
            StrokeKind::Inside,
        );
    }
    if activate(ui, &resp) {
        *checked = !*checked;
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Generic selectable row with leading icon, title, optional subtitle and trailing icon.
#[allow(clippy::too_many_arguments)]
pub fn list_row(
    ui: &mut Ui,
    pal: &Palette,
    width: f32,
    height: f32,
    icon: &str,
    title: &str,
    subtitle: &str,
    trailing: Option<(&str, Color32)>,
    selected: bool,
) -> Response {
    let title = crate::i18n::tr(title);
    let subtitle = crate::i18n::tr(subtitle);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovered = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.10);
    let bg = if selected {
        pal.secondary_container
    } else {
        theme::mix(Color32::TRANSPARENT, pal.surface_container_high, hovered)
    };
    let fg = if selected {
        pal.on_secondary_container
    } else {
        pal.on_surface
    };
    let sub_fg = if selected {
        theme::with_alpha(pal.on_secondary_container, 195)
    } else {
        pal.on_surface_variant
    };
    let icon_fg = if selected {
        pal.on_secondary_container
    } else {
        pal.primary
    };
    let p = ui.painter();
    p.rect_filled(rect, 16.0, bg);
    p.text(
        Pos2::new(rect.left() + 28.0, rect.center().y),
        Align2::CENTER_CENTER,
        icon,
        theme::icons(22.0),
        icon_fg,
    );
    let trailing_w = if trailing.is_some() { 34.0 } else { 12.0 };
    let text_x = rect.left() + 50.0;
    let max_w = (rect.right() - trailing_w - text_x).max(40.0);
    if subtitle.is_empty() {
        let t = ellipsize(p, &title, &theme::medium(14.0), max_w);
        p.text(
            Pos2::new(text_x, rect.center().y),
            Align2::LEFT_CENTER,
            t,
            theme::medium(14.0),
            fg,
        );
    } else {
        let t = ellipsize(p, &title, &theme::medium(14.0), max_w);
        let s = ellipsize(p, &subtitle, &theme::regular(11.5), max_w);
        p.text(
            Pos2::new(text_x, rect.center().y - 9.0),
            Align2::LEFT_CENTER,
            t,
            theme::medium(14.0),
            fg,
        );
        p.text(
            Pos2::new(text_x, rect.center().y + 10.0),
            Align2::LEFT_CENTER,
            s,
            theme::regular(11.5),
            sub_fg,
        );
    }
    if let Some((ticon, tcol)) = trailing {
        p.text(
            Pos2::new(rect.right() - 24.0, rect.center().y),
            Align2::CENTER_CENTER,
            ticon,
            theme::icons(21.0),
            tcol,
        );
    }
    if resp.has_focus() {
        p.rect_stroke(
            rect.shrink(1.0),
            16.0,
            Stroke::new(2.0, pal.primary),
            StrokeKind::Inside,
        );
    }
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    resp
}

/// Device entry for the sidebar.
pub fn device_card(
    ui: &mut Ui,
    pal: &Palette,
    width: f32,
    name: &str,
    serial: &str,
    state_label: &str,
    dot: Color32,
    selected: bool,
) -> Response {
    let name = crate::i18n::tr(name);
    let state_label = crate::i18n::tr(state_label);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 62.0), Sense::click());
    let hovered = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let bg = if selected {
        pal.primary_container
    } else {
        theme::mix(pal.surface_container_low, pal.surface_container_high, hovered)
    };
    let fg = if selected {
        pal.on_primary_container
    } else {
        pal.on_surface
    };
    let sub_fg = if selected {
        theme::with_alpha(pal.on_primary_container, 190)
    } else {
        pal.on_surface_variant
    };
    let p = ui.painter();
    p.rect_filled(rect, 20.0, bg);
    p.text(
        Pos2::new(rect.left() + 28.0, rect.center().y),
        Align2::CENTER_CENTER,
        ic::SMART_PHONE,
        theme::icons(23.0),
        fg,
    );
    let tx = rect.left() + 50.0;
    let max_w = (rect.right() - 26.0 - tx).max(30.0);
    let t = ellipsize(p, &name, &theme::medium(14.0), max_w);
    let s = ellipsize(p, &format!("{serial} · {state_label}"), &theme::regular(11.0), max_w);
    p.text(
        Pos2::new(tx, rect.center().y - 9.0),
        Align2::LEFT_CENTER,
        t,
        theme::medium(14.0),
        fg,
    );
    p.text(
        Pos2::new(rect.right() - 16.0, rect.center().y - 9.0),
        Align2::CENTER_CENTER,
        "●",
        theme::regular(8.0),
        dot,
    );
    p.text(
        Pos2::new(tx, rect.center().y + 10.0),
        Align2::LEFT_CENTER,
        s,
        theme::regular(11.0),
        sub_fg,
    );
    if resp.has_focus() {
        p.rect_stroke(
            rect.shrink(1.0),
            20.0,
            Stroke::new(2.0, pal.primary),
            StrokeKind::Inside,
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Morphing dots loading indicator (Material Expressive style).
pub fn loading_dots(ui: &mut Ui, color: Color32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(112.0, height), Sense::hover());
    let t = ui.input(|i| i.time) as f32;
    let n = 5;
    let spacing = 15.0;
    let start = rect.center().x - spacing * (n as f32 - 1.0) * 0.5;
    let p = ui.painter();
    for i in 0..n {
        let phase = (t * 1.6 - i as f32 * 0.18).rem_euclid(1.0);
        let bump = (phase * std::f32::consts::PI).sin().abs();
        let radius = 3.4 + 2.6 * bump;
        let cx = start + i as f32 * spacing;
        let corner = radius * (1.0 - bump);
        let r = Rect::from_center_size(Pos2::new(cx, rect.center().y), Vec2::splat(radius * 2.0));
        let col = theme::mix(theme::with_alpha(color, 110), color, bump);
        if corner < 1.5 {
            p.circle_filled(r.center(), radius, col);
        } else {
            p.rect_filled(r, corner, col);
        }
    }
    ui.ctx().request_repaint();
}

/// Thin horizontal separator.
pub fn divider(ui: &mut Ui, color: Color32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, color);
}

/// Row for the application manager: real icon (texture) or fallback glyph,
/// application name and subtitle (package name or type).
#[allow(clippy::too_many_arguments)]
pub fn app_row(
    ui: &mut Ui,
    pal: &Palette,
    width: f32,
    height: f32,
    title: &str,
    subtitle: &str,
    icon: Option<&egui::TextureHandle>,
    fallback_icon: &str,
    selected: bool,
) -> Response {
    let title = crate::i18n::tr(title);
    let subtitle = crate::i18n::tr(subtitle);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovered = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.10);
    let bg = if selected {
        pal.secondary_container
    } else {
        theme::mix(Color32::TRANSPARENT, pal.surface_container_high, hovered)
    };
    let fg = if selected {
        pal.on_secondary_container
    } else {
        pal.on_surface
    };
    let sub_fg = if selected {
        theme::with_alpha(pal.on_secondary_container, 195)
    } else {
        pal.on_surface_variant
    };
    let p = ui.painter();
    p.rect_filled(rect, 16.0, bg);
    let icon_center = Pos2::new(rect.left() + 30.0, rect.center().y);
    match icon {
        Some(tex) => {
            let r = Rect::from_center_size(icon_center, Vec2::splat(34.0));
            let uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));
            p.image(tex.id(), r, uv, Color32::WHITE);
        }
        None => {
            p.circle_filled(icon_center, 17.0, pal.surface_container_highest);
            p.text(
                icon_center,
                Align2::CENTER_CENTER,
                fallback_icon,
                theme::icons(19.0),
                pal.primary,
            );
        }
    }
    let text_x = rect.left() + 58.0;
    let max_w = (rect.right() - 16.0 - text_x).max(40.0);
    if subtitle.is_empty() {
        let t = ellipsize(p, &title, &theme::medium(14.0), max_w);
        p.text(
            Pos2::new(text_x, rect.center().y),
            Align2::LEFT_CENTER,
            t,
            theme::medium(14.0),
            fg,
        );
    } else {
        let t = ellipsize(p, &title, &theme::medium(14.0), max_w);
        let s = ellipsize(p, &subtitle, &theme::regular(11.5), max_w);
        p.text(
            Pos2::new(text_x, rect.center().y - 9.0),
            Align2::LEFT_CENTER,
            t,
            theme::medium(14.0),
            fg,
        );
        p.text(
            Pos2::new(text_x, rect.center().y + 10.0),
            Align2::LEFT_CENTER,
            s,
            theme::regular(11.5),
            sub_fg,
        );
    }
    if resp.has_focus() {
        p.rect_stroke(
            rect.shrink(1.0),
            16.0,
            Stroke::new(2.0, pal.primary),
            StrokeKind::Inside,
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}
