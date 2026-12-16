//! Reads the real application name and icon of an installed Android app.
//!
//! The base APK stays on the phone: the small files we need (`AndroidManifest.xml`,
//! `resources.arsc` and the icon file) are extracted on the device with the
//! built-in `unzip` applet, then parsed here. Binary XML and resource tables are
//! decoded with a minimal built-in parser, so no Android SDK tool is required.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use crate::adb;

// ---------------------------------------------------------------- binary helper

struct Reader<'a> {
    d: &'a [u8],
}

impl<'a> Reader<'a> {
    fn u8(&self, off: usize) -> Option<u8> {
        self.d.get(off).copied()
    }

    fn u16(&self, off: usize) -> Option<u16> {
        let b = self.d.get(off..off + 2)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&self, off: usize) -> Option<u32> {
        let b = self.d.get(off..off + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

/// Parses an Android `ResStringPool` chunk starting at `start`.
fn parse_string_pool(d: &[u8], start: usize) -> Option<Vec<String>> {
    let r = Reader { d };
    if r.u16(start)? != 0x0001 {
        return None;
    }
    let header_size = r.u16(start + 2)? as usize;
    let size = r.u32(start + 4)? as usize;
    let count = r.u32(start + 8)? as usize;
    let flags = r.u32(start + 16)?;
    let strings_start = r.u32(start + 20)? as usize;
    let utf8 = flags & 0x100 != 0;
    let end = (start + size).min(d.len());
    let offsets_start = start + header_size;
    let data_start = start + strings_start;
    if offsets_start > d.len() || data_start > end {
        return None;
    }

    let mut out = Vec::with_capacity(count.min(65536));
    for i in 0..count {
        let Some(off) = r.u32(offsets_start + i * 4) else {
            break;
        };
        let mut p = data_start + off as usize;
        if p >= end {
            out.push(String::new());
            continue;
        }
        if utf8 {
            // UTF-16 length (1 or 2 bytes), then UTF-8 byte length (1 or 2 bytes).
            let b = r.u8(p)?;
            p += if b & 0x80 != 0 { 2 } else { 1 };
            let Some(&b) = d.get(p) else { break };
            p += 1;
            let len = if b & 0x80 != 0 {
                let Some(&b2) = d.get(p) else { break };
                p += 1;
                (((b & 0x7f) as usize) << 8) | b2 as usize
            } else {
                b as usize
            };
            let bytes = d.get(p..(p + len).min(d.len())).unwrap_or(&[]);
            out.push(String::from_utf8_lossy(bytes).into_owned());
        } else {
            let Some(len16) = r.u16(p) else { break };
            p += 2;
            let len: usize = if len16 & 0x8000 != 0 {
                let Some(lo) = r.u16(p) else { break };
                p += 2;
                (((len16 & 0x7fff) as usize) << 16) | lo as usize
            } else {
                len16 as usize
            };
            let mut units = Vec::with_capacity(len.min(4096));
            for k in 0..len {
                let Some(u) = r.u16(p + k * 2) else { break };
                units.push(u);
            }
            out.push(String::from_utf16_lossy(&units));
        }
    }
    Some(out)
}

// --------------------------------------------------------------------- manifest

#[derive(Clone)]
enum AttrVal {
    Str(String),
    Ref(u32),
}

struct ManifestInfo {
    label: Option<AttrVal>,
    icon: Option<AttrVal>,
}

fn attr_value(strings: &[String], raw: u32, dtype: u8, data: u32) -> Option<AttrVal> {
    if raw != u32::MAX {
        return strings.get(raw as usize).map(|s| AttrVal::Str(s.clone()));
    }
    match dtype {
        0x03 => strings.get(data as usize).map(|s| AttrVal::Str(s.clone())),
        0x01 if data != 0 => Some(AttrVal::Ref(data)),
        _ => None,
    }
}

/// Parses a binary XML document and returns the attributes of `<application>`.
fn parse_manifest(d: &[u8]) -> Option<ManifestInfo> {
    let r = Reader { d };
    if r.u16(0)? != 0x0003 {
        return None;
    }
    let header_size = r.u16(2)? as usize;
    let total = (r.u32(4)? as usize).min(d.len());
    let mut strings: Vec<String> = Vec::new();
    let mut resmap: Vec<u32> = Vec::new();
    let mut info = ManifestInfo {
        label: None,
        icon: None,
    };
    let mut off = header_size;
    while off + 8 <= total {
        let ctype = r.u16(off)?;
        let hsize = r.u16(off + 2)? as usize;
        let csize = r.u32(off + 4)? as usize;
        if csize < 8 || off + csize > total {
            break;
        }
        match ctype {
            0x0001 => {
                if let Some(s) = parse_string_pool(d, off) {
                    strings = s;
                }
            }
            0x0180 => {
                let n = hsize.saturating_sub(0).min(csize) / 4;
                let n = if csize > hsize { (csize - hsize) / 4 } else { n };
                let mut v = Vec::with_capacity(n.min(16384));
                for i in 0..n {
                    if let Some(x) = r.u32(off + hsize + i * 4) {
                        v.push(x);
                    }
                }
                resmap = v;
            }
            0x0102 => {
                let ext = off + hsize;
                if ext + 20 > off + csize {
                    break;
                }
                let name_idx = r.u32(ext + 4)? as usize;
                let attr_start = r.u16(ext + 8)? as usize;
                let attr_size = (r.u16(ext + 10)? as usize).max(20);
                let attr_count = r.u16(ext + 12)? as usize;
                let name = strings.get(name_idx).map(|s| s.as_str()).unwrap_or("");
                if name == "application" {
                    let attrs = ext + attr_start;
                    for i in 0..attr_count {
                        let a = attrs + i * attr_size;
                        if a + 20 > off + csize {
                            break;
                        }
                        let aname_idx = r.u32(a + 4)? as usize;
                        let raw = r.u32(a + 8)?;
                        let dtype = r.u8(a + 15)?;
                        let data = r.u32(a + 16)?;
                        let aname = strings.get(aname_idx).map(|s| s.as_str()).unwrap_or("");
                        let res_id = resmap.get(aname_idx).copied().unwrap_or(0);
                        let is_label = res_id == 0x0101_0001 || aname == "label";
                        let is_icon = res_id == 0x0101_0002 || aname == "icon";
                        if !is_label && !is_icon {
                            continue;
                        }
                        if let Some(v) = attr_value(&strings, raw, dtype, data) {
                            if is_label {
                                info.label = Some(v);
                            } else {
                                info.icon = Some(v);
                            }
                        }
                    }
                    return Some(info);
                }
            }
            _ => {}
        }
        off += csize;
    }
    Some(info)
}

/// Extracts the `android:drawable` references from an icon XML (e.g. `<adaptive-icon>`).
fn collect_drawable_refs(xml: &[u8]) -> Vec<AttrVal> {
    let r = Reader { d: xml };
    let mut strings: Vec<String> = Vec::new();
    let mut resmap: Vec<u32> = Vec::new();
    let mut foreground = Vec::new();
    let mut other = Vec::new();
    let Some(ok) = r.u16(0) else { return other };
    if ok != 0x0003 {
        return other;
    }
    let header_size = r.u16(2).unwrap_or(8) as usize;
    let total = (r.u32(4).unwrap_or(0) as usize).min(xml.len());
    let mut off = header_size;
    while off + 8 <= total {
        let Some(ctype) = r.u16(off) else { break };
        let hsize = r.u16(off + 2).unwrap_or(8) as usize;
        let csize = r.u32(off + 4).unwrap_or(0) as usize;
        if csize < 8 || off + csize > total {
            break;
        }
        match ctype {
            0x0001 => {
                if let Some(s) = parse_string_pool(xml, off) {
                    strings = s;
                }
            }
            0x0180 => {
                let mut v = Vec::new();
                if csize > hsize {
                    let n = (csize - hsize) / 4;
                    for i in 0..n {
                        if let Some(x) = r.u32(off + hsize + i * 4) {
                            v.push(x);
                        }
                    }
                }
                resmap = v;
            }
            0x0102 => {
                let ext = off + hsize;
                if ext + 20 > off + csize {
                    break;
                }
                let name_idx = r.u32(ext + 4).unwrap_or(0) as usize;
                let attr_start = r.u16(ext + 8).unwrap_or(20) as usize;
                let attr_size = (r.u16(ext + 10).unwrap_or(20) as usize).max(20);
                let attr_count = r.u16(ext + 12).unwrap_or(0) as usize;
                let elem = strings
                    .get(name_idx)
                    .map(|s| s.as_str())
                    .unwrap_or("")
                    .to_lowercase();
                let attrs = ext + attr_start;
                for i in 0..attr_count {
                    let a = attrs + i * attr_size;
                    if a + 20 > off + csize {
                        break;
                    }
                    let aname_idx = r.u32(a + 4).unwrap_or(0) as usize;
                    let raw = r.u32(a + 8).unwrap_or(u32::MAX);
                    let dtype = r.u8(a + 15).unwrap_or(0);
                    let data = r.u32(a + 16).unwrap_or(0);
                    let aname = strings
                        .get(aname_idx)
                        .map(|s| s.as_str())
                        .unwrap_or("");
                    let res_id = resmap.get(aname_idx).copied().unwrap_or(0);
                    if res_id == 0x0101_0199 || aname == "drawable" {
                        if let Some(v) = attr_value(&strings, raw, dtype, data) {
                            if elem == "foreground" {
                                foreground.push(v);
                            } else if elem == "background" || elem == "inset" || elem == "layer-list" {
                                other.push(v);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        off += csize;
    }
    foreground.extend(other);
    foreground
}

// ------------------------------------------------------------------ resources

struct Candidate {
    density: u16,
    dtype: u8,
    data: u32,
}

struct RasterEntry {
    key: String,
    path: String,
    density: u16,
}

struct Arsc {
    strings: Vec<String>,
    map: HashMap<u32, Vec<Candidate>>,
    raster_icons: Vec<RasterEntry>,
}

/// Resource files are often stored without a file extension; only `.xml`
/// entries are definitely not bitmaps.
fn is_image_candidate(path: &str) -> bool {
    !path.to_lowercase().ends_with(".xml")
}

fn looks_like_image(b: &[u8]) -> bool {
    b.starts_with(&[0x89, b'P', b'N', b'G'])
        || (b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP")
        || b.starts_with(&[0xFF, 0xD8, 0xFF])
        || b.starts_with(b"GIF8")
}

impl Arsc {
    fn parse(d: &[u8]) -> Option<Self> {
        let r = Reader { d };
        if r.u16(0)? != 0x0002 {
            return None;
        }
        let header_size = r.u16(2)? as usize;
        let total = (r.u32(4)? as usize).min(d.len());
        let mut strings: Vec<String> = Vec::new();
        let mut map: HashMap<u32, Vec<Candidate>> = HashMap::new();
        let mut raster_icons: Vec<RasterEntry> = Vec::new();
        let mut off = header_size;
        while off + 8 <= total {
            let ctype = r.u16(off)?;
            let hsize = r.u16(off + 2)? as usize;
            let csize = r.u32(off + 4)? as usize;
            if csize < 8 || off + csize > total {
                break;
            }
            match ctype {
                0x0001 => {
                    if let Some(s) = parse_string_pool(d, off) {
                        strings = s;
                    }
                }
                0x0200 => parse_package(
                    d,
                    off,
                    hsize,
                    csize,
                    &strings,
                    &mut map,
                    &mut raster_icons,
                ),
                _ => {}
            }
            off += csize;
        }
        Some(Self {
            strings,
            map,
            raster_icons,
        })
    }

    fn resolve(&self, id: u32, depth: u32) -> Option<(u8, u32)> {
        if depth > 6 {
            return None;
        }
        let cands = self.map.get(&id)?;
        for c in cands {
            if c.dtype == 0x03 {
                return Some((c.dtype, c.data));
            }
        }
        for c in cands {
            if c.dtype == 0x01 {
                if let Some(v) = self.resolve(c.data, depth + 1) {
                    return Some(v);
                }
            }
        }
        None
    }

    fn resolve_string(&self, id: u32) -> Option<String> {
        let (dt, data) = self.resolve(id, 0)?;
        if dt == 0x03 {
            return self.strings.get(data as usize).cloned();
        }
        None
    }

    /// All string values attached to a resource id, across every configuration.
    fn paths_for(&self, id: u32, depth: u32) -> Vec<(u16, String)> {
        if depth > 4 {
            return Vec::new();
        }
        let mut out = Vec::new();
        if let Some(cands) = self.map.get(&id) {
            for c in cands {
                if c.dtype == 0x03 {
                    if let Some(s) = self.strings.get(c.data as usize) {
                        out.push((c.density, s.clone()));
                    }
                }
            }
            if out.is_empty() {
                for c in cands {
                    if c.dtype == 0x01 {
                        out.extend(self.paths_for(c.data, depth + 1));
                    }
                }
            }
        }
        out
    }

    fn sorted_candidates(&self, id: u32) -> Vec<String> {
        sorted_raster_paths(&self.paths_for(id, 0))
    }

    fn launcher_candidates(&self) -> Vec<String> {
        let mut v: Vec<(i32, &str)> = self
            .raster_icons
            .iter()
            .map(|e| {
                let key_score = if e.key.contains("launcher") { 0 } else { 1 };
                (
                    key_score * 1000 + e.density.abs_diff(480) as i32,
                    e.path.as_str(),
                )
            })
            .collect();
        v.sort_by_key(|(s, _)| *s);
        let mut out: Vec<String> = Vec::new();
        for (_, p) in v {
            if !out.iter().any(|x| x == p) {
                out.push(p.to_string());
            }
        }
        out
    }
}

fn sorted_raster_paths(paths: &[(u16, String)]) -> Vec<String> {
    let mut v: Vec<(u32, &str)> = paths
        .iter()
        .filter(|(_, p)| is_image_candidate(p))
        .map(|(d, p)| (d.abs_diff(480) as u32, p.as_str()))
        .collect();
    v.sort_by_key(|(s, _)| *s);
    let mut out: Vec<String> = Vec::new();
    for (_, p) in v {
        if !out.iter().any(|x| x == p) {
            out.push(p.to_string());
        }
    }
    out
}

fn parse_package(
    d: &[u8],
    start: usize,
    hsize: usize,
    csize: usize,
    global: &[String],
    map: &mut HashMap<u32, Vec<Candidate>>,
    raster: &mut Vec<RasterEntry>,
) {
    let r = Reader { d };
    let Some(pkg_id) = r.u32(start + 8) else {
        return;
    };
    let pkg_end = (start + csize).min(d.len());
    let key_strings_off = r.u32(start + 276).unwrap_or(0) as usize;
    let keys: Vec<String> = if key_strings_off != 0 && start + key_strings_off + 8 <= pkg_end {
        parse_string_pool(d, start + key_strings_off).unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut sub = start + hsize;
    while sub + 8 <= pkg_end {
        let ctype = r.u16(sub).unwrap_or(0);
        let shsize = r.u16(sub + 2).unwrap_or(0) as usize;
        let ssize = r.u32(sub + 4).unwrap_or(0) as usize;
        if ssize < 8 || sub + ssize > pkg_end {
            break;
        }
        if ctype == 0x0201 {
            parse_type(d, sub, shsize, ssize, pkg_id, global, &keys, map, raster);
        }
        sub += ssize;
    }
}

#[allow(clippy::too_many_arguments)]
fn parse_type(
    d: &[u8],
    start: usize,
    hsize: usize,
    csize: usize,
    pkg_id: u32,
    global: &[String],
    keys: &[String],
    map: &mut HashMap<u32, Vec<Candidate>>,
    raster: &mut Vec<RasterEntry>,
) {
    let r = Reader { d };
    let type_id = r.u8(start + 8).unwrap_or(0) as u32;
    let flags = r.u8(start + 9).unwrap_or(0);
    let entry_count = r.u32(start + 12).unwrap_or(0) as usize;
    let entries_start = r.u32(start + 16).unwrap_or(0) as usize;
    let density = r.u16(start + 20 + 14).unwrap_or(0);
    if type_id == 0 {
        return;
    }
    let end = (start + csize).min(d.len());
    let offsets = start + hsize;
    let entries_base = start + entries_start;
    if entries_base > end {
        return;
    }

    let mut handle_entry = |entry_id: u32, off_bytes: usize| {
        let e = entries_base + off_bytes;
        if e + 8 > end {
            return;
        }
        let entry_flags = r.u16(e + 2).unwrap_or(0);
        let (dtype, data, key_idx) = if entry_flags & 0x0008 != 0 {
            // Compact entry: key (u16), flags (u16, high byte = data type), data (u32).
            let key = r.u16(e).unwrap_or(0) as u32;
            let dt = (entry_flags >> 8) as u8;
            let data = r.u32(e + 4).unwrap_or(0);
            (dt, data, key)
        } else {
            if entry_flags & 0x0001 != 0 {
                return; // complex/bag entry
            }
            let esize = r.u16(e).unwrap_or(0) as usize;
            let key = r.u32(e + 4).unwrap_or(0);
            let v = e + esize;
            if v + 8 > end {
                return;
            }
            let dt = r.u8(v + 3).unwrap_or(0);
            let data = r.u32(v + 4).unwrap_or(0);
            (dt, data, key)
        };
        if dtype != 0x03 && dtype != 0x01 {
            return;
        }
        let res_id = (pkg_id << 24) | (type_id << 16) | entry_id;
        map.entry(res_id).or_default().push(Candidate {
            density,
            dtype,
            data,
        });
        if dtype == 0x03 {
            if let Some(s) = global.get(data as usize) {
                // Only real compiled resource paths are image candidates; other
                // strings (e.g. "App icon" labels) must never be fetched as files.
                if s.starts_with("res/") && is_image_candidate(s) {
                    if let Some(k) = keys.get(key_idx as usize) {
                        let kl = k.to_lowercase();
                        if kl.contains("launcher") || kl.contains("app_icon") {
                            raster.push(RasterEntry {
                                key: kl,
                                path: s.clone(),
                                density,
                            });
                        }
                    }
                }
            }
        }
    };

    if flags & 0x01 != 0 {
        // Sparse: pairs of (u16 entry index, u16 offset / 4).
        for i in 0..entry_count {
            let p = offsets + i * 4;
            if p + 4 > end {
                break;
            }
            let idx = r.u16(p).unwrap_or(0) as u32;
            let off = r.u16(p + 2).unwrap_or(0) as usize * 4;
            handle_entry(idx, off);
        }
    } else if flags & 0x02 != 0 {
        // 16-bit offsets, real offset = value * 4 (0xFFFF = no entry).
        for i in 0..entry_count {
            let p = offsets + i * 2;
            if p + 2 > end {
                break;
            }
            let v = r.u16(p).unwrap_or(0xffff);
            if v == 0xffff {
                continue;
            }
            handle_entry(i as u32, v as usize * 4);
        }
    } else {
        for i in 0..entry_count {
            let p = offsets + i * 4;
            if p + 4 > end {
                break;
            }
            let v = r.u32(p).unwrap_or(u32::MAX);
            if v == u32::MAX {
                continue;
            }
            handle_entry(i as u32, v as usize);
        }
    }
}

// ------------------------------------------------------------- device fetching

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn fetch_entry(serial: &str, apk_q: &str, path: &str) -> Option<Vec<u8>> {
    let p = sh_quote(path);
    let bytes = adb::exec_out_bytes(
        serial,
        &format!("unzip -p {apk_q} {p}"),
        Duration::from_secs(20),
    );
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

fn resolve_icon(
    serial: &str,
    apk_q: &str,
    arsc: &Arsc,
    id: u32,
    depth: u32,
) -> Option<Vec<u8>> {
    if depth > 2 {
        return None;
    }
    // 1. Direct bitmap resource (PNG / WebP / JPEG / GIF).
    for path in arsc.sorted_candidates(id) {
        if let Some(b) = fetch_entry(serial, apk_q, &path) {
            if looks_like_image(&b) {
                return Some(b);
            }
        }
    }
    // 2. XML icon: adaptive icon, inset, layer-list...
    let paths = arsc.paths_for(id, 0);
    if let Some((_, xml_path)) = paths
        .iter()
        .find(|(_, p)| p.to_lowercase().ends_with(".xml"))
    {
        if let Some(xml) = fetch_entry(serial, apk_q, xml_path) {
            for child in collect_drawable_refs(&xml) {
                match child {
                    AttrVal::Ref(rid) => {
                        if let Some(b) = resolve_icon(serial, apk_q, arsc, rid, depth + 1) {
                            return Some(b);
                        }
                    }
                    AttrVal::Str(s) => {
                        if s.starts_with("res/") {
                            if let Some(b) = fetch_entry(serial, apk_q, &s) {
                                if looks_like_image(&b) {
                                    return Some(b);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

fn fetch_from_device(serial: &str, package: &str, apk_path: &str) -> Option<(String, Option<Vec<u8>>)> {
    if apk_path.is_empty() {
        return None;
    }
    let apk_q = sh_quote(apk_path);
    let manifest = adb::exec_out_bytes(
        serial,
        &format!("unzip -p {apk_q} AndroidManifest.xml"),
        Duration::from_secs(20),
    );
    if manifest.len() < 8 {
        return None;
    }
    let info = parse_manifest(&manifest)?;

    let needs_arsc = matches!(info.label, Some(AttrVal::Ref(_)))
        || matches!(info.icon, Some(AttrVal::Ref(_)));
    let arsc = if needs_arsc {
        // Some system apps ship a 50+ MB resource table; cap the transfer so a
        // single huge app cannot stall the background loader.
        let bytes = adb::exec_out_bytes(
            serial,
            &format!("unzip -p {apk_q} resources.arsc | head -c 12582912"),
            Duration::from_secs(30),
        );
        if bytes.is_empty() {
            None
        } else {
            Arsc::parse(&bytes)
        }
    } else {
        None
    };

    let label = match &info.label {
        Some(AttrVal::Str(s)) if !s.trim().is_empty() => Some(s.clone()),
        Some(AttrVal::Ref(id)) => arsc.as_ref().and_then(|a| a.resolve_string(*id)),
        _ => None,
    };
    let label = label
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| package.to_string());

    let icon_bytes = match &info.icon {
        Some(AttrVal::Ref(id)) => arsc
            .as_ref()
            .and_then(|a| resolve_icon(serial, &apk_q, a, *id, 0))
            .or_else(|| {
                arsc.as_ref().and_then(|a| {
                    a.launcher_candidates().into_iter().find_map(|p| {
                        fetch_entry(serial, &apk_q, &p).filter(|b| looks_like_image(b))
                    })
                })
            }),
        _ => None,
    };

    Some((label, icon_bytes))
}

// ------------------------------------------------------------------------ cache

fn cache_dir() -> Option<PathBuf> {
    let base = std::env::var("XDG_CACHE_HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var("HOME").ok().map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join("multitool").join("appmeta-v2"))
}

fn safe_name(package: &str) -> String {
    package
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub struct LoadedMeta {
    pub label: String,
    pub icon: Option<(u32, u32, Vec<u8>)>,
    pub ok: bool,
}

fn decode_icon(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory(bytes).ok()?;
    let thumb = img.thumbnail(96, 96).to_rgba8();
    Some((thumb.width(), thumb.height(), thumb.into_raw()))
}

/// Returns the application label and a 96 px RGBA icon (when available).
/// Results are cached on disk so each app is analyzed only once.
pub fn load_meta(serial: &str, package: &str, apk_path: &str) -> LoadedMeta {
    let dir = cache_dir();
    let name = safe_name(package);
    let label_file = dir.as_ref().map(|d| d.join(format!("{name}.txt")));
    let img_file = dir.as_ref().map(|d| d.join(format!("{name}.img")));

    if let Some(lf) = &label_file {
        if let Ok(cached) = std::fs::read_to_string(lf) {
            let label = cached.trim_end_matches('\n').to_string();
            let icon = img_file
                .as_ref()
                .and_then(|f| std::fs::read(f).ok())
                .and_then(|b| decode_icon(&b));
            return LoadedMeta {
                label: if label.is_empty() {
                    package.to_string()
                } else {
                    label
                },
                icon,
                ok: true,
            };
        }
    }

    let Some((label, icon_bytes)) = fetch_from_device(serial, package, apk_path) else {
        return LoadedMeta {
            label: package.to_string(),
            icon: None,
            ok: false,
        };
    };

    if let Some(d) = &dir {
        let _ = std::fs::create_dir_all(d);
        if let Some(lf) = &label_file {
            let _ = std::fs::write(lf, format!("{label}\n"));
        }
        if let (Some(imf), Some(bytes)) = (&img_file, &icon_bytes) {
            let _ = std::fs::write(imf, bytes);
        }
    }

    let icon = icon_bytes.as_deref().and_then(decode_icon);
    LoadedMeta {
        label,
        icon,
        ok: true,
    }
}


