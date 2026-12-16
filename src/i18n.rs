//! Runtime localization (Français, English, Русский).
//! Translations live in `locales/en.tsv` and `locales/ru.tsv` (source text key -> translation).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

use eframe::egui::{self, RichText, WidgetText};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Fr,
    En,
    Ru,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Fr, Lang::En, Lang::Ru];

    pub fn code(self) -> &'static str {
        match self {
            Lang::Fr => "FR",
            Lang::En => "EN",
            Lang::Ru => "RU",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Lang::Fr => "Français",
            Lang::En => "English",
            Lang::Ru => "Русский",
        }
    }

    pub fn index(self) -> u8 {
        match self {
            Lang::Fr => 0,
            Lang::En => 1,
            Lang::Ru => 2,
        }
    }

    pub fn from_index(v: u8) -> Lang {
        match v {
            1 => Lang::En,
            2 => Lang::Ru,
            _ => Lang::Fr,
        }
    }
}

static CURRENT_LANG: AtomicU8 = AtomicU8::new(0);

pub fn lang() -> Lang {
    Lang::from_index(CURRENT_LANG.load(Ordering::Relaxed))
}

pub fn set_lang(l: Lang) {
    CURRENT_LANG.store(l.index(), Ordering::Relaxed);
}

// ------------------------------------------------------------------ dictionary

struct Pattern {
    segs: Vec<String>,
    translated: String,
    weight: usize,
}

struct Dict {
    exact: HashMap<String, String>,
    patterns: Vec<Pattern>,
}

const EN_TSV: &str = include_str!("../locales/en.tsv");
const RU_TSV: &str = include_str!("../locales/ru.tsv");

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Splits a format template like "Erreur : {} ({e})" into literal segments.
/// Returns None for templates with escaped braces or malformed braces.
fn split_template(t: &str) -> Option<Vec<String>> {
    if t.contains("{{") || t.contains("}}") {
        return None;
    }
    let mut segs = Vec::new();
    let mut cur = String::new();
    let mut chars = t.chars().peekable();
    let mut found = false;
    while let Some(c) = chars.next() {
        if c == '{' {
            let mut spec = String::new();
            let mut closed = false;
            for c2 in chars.by_ref() {
                if c2 == '}' {
                    closed = true;
                    break;
                }
                if c2 == '{' {
                    return None;
                }
                spec.push(c2);
            }
            if !closed {
                return None;
            }
            let _ = spec;
            segs.push(std::mem::take(&mut cur));
            found = true;
        } else if c == '}' {
            return None;
        } else {
            cur.push(c);
        }
    }
    if !found {
        return None;
    }
    segs.push(cur);
    Some(segs)
}

fn placeholder_count(t: &str) -> usize {
    let mut n = 0usize;
    let mut chars = t.chars();
    while let Some(c) = chars.next() {
        if c == '{' {
            while let Some(c2) = chars.next() {
                if c2 == '}' {
                    n += 1;
                    break;
                }
            }
        }
    }
    n
}

fn build_dict(tsv: &str) -> Dict {
    let mut exact = HashMap::new();
    let mut patterns = Vec::new();
    for raw_line in tsv.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((ek, ev)) = line.split_once('\t') else {
            continue;
        };
        let key = unescape(ek);
        let val = unescape(ev);
        if key.is_empty() {
            continue;
        }
        if val != key {
            exact.insert(key.clone(), val.clone());
        }
        if let Some(segs) = split_template(&key) {
            let n = placeholder_count(&key);
            if n > 0 && placeholder_count(&val) == n {
                let weight: usize = segs.iter().map(|s| s.chars().count()).sum();
                if weight > 0 && val != key {
                    patterns.push(Pattern {
                        segs,
                        translated: val,
                        weight,
                    });
                }
            }
        }
    }
    patterns.sort_by(|a, b| b.weight.cmp(&a.weight));
    Dict { exact, patterns }
}

fn en_dict() -> &'static Dict {
    static D: OnceLock<Dict> = OnceLock::new();
    D.get_or_init(|| build_dict(EN_TSV))
}

fn ru_dict() -> &'static Dict {
    static D: OnceLock<Dict> = OnceLock::new();
    D.get_or_init(|| build_dict(RU_TSV))
}

fn substitute(translated: &str, captures: &[String]) -> String {
    let mut out = String::with_capacity(translated.len() + 16);
    let mut chars = translated.chars();
    let mut ci = 0usize;
    while let Some(c) = chars.next() {
        if c == '{' {
            let mut spec = String::new();
            let mut closed = false;
            for c2 in chars.by_ref() {
                if c2 == '}' {
                    closed = true;
                    break;
                }
                spec.push(c2);
            }
            if closed {
                if let Some(cap) = captures.get(ci) {
                    out.push_str(cap);
                    ci += 1;
                } else {
                    out.push('{');
                    out.push_str(&spec);
                    out.push('}');
                }
            } else {
                out.push('{');
                out.push_str(&spec);
            }
        } else if c == '}' {
            // lone closing brace: keep it
            out.push('}');
        } else {
            out.push(c);
        }
    }
    out
}

fn match_pattern(p: &Pattern, s: &str) -> Option<Vec<String>> {
    let n = p.segs.len().checked_sub(1)?;
    let first = p.segs.first()?;
    let last = p.segs.last()?;
    let mut rest = s;
    if !first.is_empty() {
        rest = rest.strip_prefix(first.as_str())?;
    }
    if !last.is_empty() {
        rest = rest.strip_suffix(last.as_str())?;
    }
    let mut caps = Vec::with_capacity(n);
    if n == 1 {
        caps.push(rest.to_string());
        return Some(caps);
    }
    let mut cursor = rest;
    for seg in &p.segs[1..n] {
        if seg.is_empty() {
            caps.push(String::new());
            continue;
        }
        let pos = cursor.find(seg.as_str())?;
        caps.push(cursor[..pos].to_string());
        cursor = &cursor[pos + seg.len()..];
    }
    caps.push(cursor.to_string());
    Some(caps)
}

fn translate_with(dict: &Dict, s: &str) -> String {
    if let Some(v) = dict.exact.get(s) {
        return v.clone();
    }
    for p in &dict.patterns {
        if let Some(mut caps) = match_pattern(p, s) {
            // Translate captured fragments when they are themselves known UI labels.
            for cap in &mut caps {
                *cap = translate_with(dict, cap);
            }
            return substitute(&p.translated, &caps);
        }
    }
    // Composite strings built in the UI (e.g. "Model · Connected") are translated part by part.
    if s.contains(" · ") {
        let parts: Vec<String> = s.split(" · ").map(|p| translate_with(dict, p)).collect();
        return parts.join(" · ");
    }
    s.to_string()
}

/// Translates a UI string (exact match, or format-template match for dynamic strings).
/// Unknown strings are returned unchanged.
pub fn tr(s: &str) -> String {
    match lang() {
        Lang::Fr => s.to_string(),
        Lang::En => translate_with(en_dict(), s),
        Lang::Ru => translate_with(ru_dict(), s),
    }
}

// ----------------------------------------------------------- egui helpers

/// `RichText::new` equivalent that translates the source string.
pub fn tr_rich(text: impl Into<String>) -> RichText {
    let s = text.into();
    RichText::new(tr(&s))
}

pub trait TrText {
    fn into_tr_widget(self) -> WidgetText;
}

impl TrText for &str {
    fn into_tr_widget(self) -> WidgetText {
        tr(self).into()
    }
}

impl TrText for &&str {
    fn into_tr_widget(self) -> WidgetText {
        tr(self).into()
    }
}

impl TrText for String {
    fn into_tr_widget(self) -> WidgetText {
        tr(&self).into()
    }
}

impl TrText for &String {
    fn into_tr_widget(self) -> WidgetText {
        tr(self).into()
    }
}

impl TrText for RichText {
    fn into_tr_widget(self) -> WidgetText {
        self.into()
    }
}

impl TrText for WidgetText {
    fn into_tr_widget(self) -> WidgetText {
        self
    }
}

/// `ui.label(...)` equivalent that translates plain strings.
pub fn tr_label(ui: &mut egui::Ui, text: impl TrText) -> egui::Response {
    ui.label(text.into_tr_widget())
}

/// `egui::Label::new(...)` equivalent that translates plain strings.
pub fn tr_egui_label(text: impl TrText) -> egui::Label {
    egui::Label::new(text.into_tr_widget())
}
