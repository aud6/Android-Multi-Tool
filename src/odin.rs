//! Portage Rust du protocole Odin4Flasher (Samsung Download Mode, port série).
//! Protocole ODIN/LOKE, PIT, archives TAR/TAR.MD5, LZ4, flash BL/AP/CP/CSC/USERDATA.
//!
//! Derived from Odin4Flasher by Paraziite Developer, MIT License (see THIRD_PARTY_NOTICES.md).

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use std::ffi::CString;

// ------------------------------------------------------------------- types

pub const SLOT_KEYS: [&str; 5] = ["BL", "AP", "CP", "CSC", "USERDATA"];

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct OdinDevice {
    pub port: String,
    pub name: String,
    pub description: String,
    pub manufacturer: String,
    pub vendor_id: u16,
    pub product_id: u16,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct PitPartition {
    pub bin_type: i32,
    pub device_type: i32,
    pub id: i32,
    pub attribute: i32,
    pub update_attribute: i32,
    pub block_size: i32,
    pub block_count: i32,
    pub file_offset: i32,
    pub file_size: i32,
    pub name: String,
    pub file_name: String,
    pub delta_name: String,
}

#[derive(Clone, Debug)]
pub struct FlashItem {
    pub file_path: PathBuf,
    pub selected_members: Vec<String>,
    pub partition_name: Option<String>,
}

#[derive(Clone, Debug)]
pub struct FlashOptions {
    pub packet_size: u64,
    pub buffer_size: u64,
    pub reboot: bool,
    pub efs_clear: bool,
    pub boot_update: bool,
}

impl Default for FlashOptions {
    fn default() -> Self {
        Self {
            packet_size: 1024 * 1024,
            buffer_size: 30 * 1024 * 1024,
            reboot: true,
            efs_clear: false,
            boot_update: false,
        }
    }
}

#[derive(Clone, Debug)]
pub enum OdinEvent {
    Log(String),
    Progress { part: String, done: u64, total: u64 },
    Pit(Vec<PitPartition>),
    Done { ok: bool, message: String },
}

// ------------------------------------------------------------ port discovery

fn read_sysfs(path: &Path) -> String {
    std::fs::read_to_string(path)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn usb_parent_info(mut path: PathBuf) -> (u16, u16, String, String, String) {
    let mut vid = 0u16;
    let mut pid = 0u16;
    let mut product = String::new();
    let mut manufacturer = String::new();
    let mut serial = String::new();
    for _ in 0..10 {
        if vid == 0 {
            let v = read_sysfs(&path.join("idVendor"));
            if let Ok(n) = u16::from_str_radix(v.trim(), 16) {
                vid = n;
            }
        }
        if pid == 0 {
            let p = read_sysfs(&path.join("idProduct"));
            if let Ok(n) = u16::from_str_radix(p.trim(), 16) {
                pid = n;
            }
        }
        if product.is_empty() {
            product = read_sysfs(&path.join("product"));
        }
        if manufacturer.is_empty() {
            manufacturer = read_sysfs(&path.join("manufacturer"));
        }
        if serial.is_empty() {
            serial = read_sysfs(&path.join("serial"));
        }
        let Some(parent) = path.parent() else { break };
        if parent == path {
            break;
        }
        path = parent.to_path_buf();
    }
    (vid, pid, product, manufacturer, serial)
}

/// Scans Linux serial ports created for Samsung Download/USB modems.
pub fn list_ports() -> Vec<OdinDevice> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir("/sys/class/tty") else {
        return out;
    };
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().to_string();
        if !(name.starts_with("ttyACM") || name.starts_with("ttyUSB")) {
            continue;
        }
        let dev_path = PathBuf::from("/dev").join(&name);
        if !dev_path.exists() {
            continue;
        }
        let sys_dev = ent.path().join("device");
        let Ok(canon) = std::fs::canonicalize(&sys_dev) else {
            out.push(OdinDevice {
                port: dev_path.to_string_lossy().to_string(),
                name: name.clone(),
                ..Default::default()
            });
            continue;
        };
        let (vid, pid, product, manufacturer, serial) = usb_parent_info(canon);
        let desc = if !product.is_empty() {
            product.clone()
        } else if !manufacturer.is_empty() {
            manufacturer.clone()
        } else {
            name.clone()
        };
        out.push(OdinDevice {
            port: dev_path.to_string_lossy().to_string(),
            name,
            description: if serial.is_empty() {
                desc
            } else {
                format!("{desc} · {serial}")
            },
            manufacturer,
            vendor_id: vid,
            product_id: pid,
        });
    }
    out.sort_by(|a, b| {
        let pa = is_preferred(a);
        let pb = is_preferred(b);
        pb.cmp(&pa).then_with(|| a.port.cmp(&b.port))
    });
    out
}

pub fn is_preferred(d: &OdinDevice) -> bool {
    let blob = format!("{} {}", d.description, d.manufacturer).to_lowercase();
    d.vendor_id == 0x04E8
        || d.product_id == 0x685D
        || blob.contains("samsung")
        || blob.contains("gadget")
        || blob.contains("odin")
        || blob.contains("modem")
}

// -------------------------------------------------------------- PIT parsing

fn read_i32_le(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn cstr_bytes(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

pub fn pit_is_valid(pit: &[u8]) -> bool {
    if pit.len() < 28 {
        return false;
    }
    let magic = u32::from_le_bytes([pit[0], pit[1], pit[2], pit[3]]);
    let count = read_i32_le(pit, 4);
    magic == 0x12349876 && count > 0 && pit.len() >= 28 + count as usize * 132
}

pub fn parse_pit(pit: &[u8]) -> Result<Vec<PitPartition>, String> {
    if !pit_is_valid(pit) {
        return Err("PIT invalide (magic ou taille incorrecte)".to_string());
    }
    let count = read_i32_le(pit, 4) as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let o = 28 + i * 132;
        let p = &pit[o..o + 132];
        out.push(PitPartition {
            bin_type: read_i32_le(p, 0),
            device_type: read_i32_le(p, 4),
            id: read_i32_le(p, 8),
            attribute: read_i32_le(p, 12),
            update_attribute: read_i32_le(p, 16),
            block_size: read_i32_le(p, 20),
            block_count: read_i32_le(p, 24),
            file_offset: read_i32_le(p, 28),
            file_size: read_i32_le(p, 32),
            name: cstr_bytes(&p[36..68]),
            file_name: cstr_bytes(&p[68..100]),
            delta_name: cstr_bytes(&p[100..132]),
        });
    }
    Ok(out)
}

fn find_pit_by_name<'a>(parts: &'a [PitPartition], name: &str) -> Option<&'a PitPartition> {
    parts
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
}

fn find_pit_by_file<'a>(parts: &'a [PitPartition], file: &str) -> Option<&'a PitPartition> {
    parts
        .iter()
        .find(|p| p.file_name.eq_ignore_ascii_case(file))
}

// -------------------------------------------------------------- TAR archive

#[derive(Clone, Debug)]
pub struct TarEntry {
    pub name: String,
    pub base_name: String,
    pub offset: u64,
    pub size: u64,
    pub is_dir: bool,
}

pub fn is_tar_like(path: &Path) -> bool {
    let n = path
        .file_name()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    n.ends_with(".tar") || n.ends_with(".tar.md5") || n.ends_with(".md5")
}

fn parse_octal(field: &[u8]) -> u64 {
    let mut v = 0u64;
    for &c in field {
        if c == 0 || c == b' ' {
            break;
        }
        if !(b'0'..=b'7').contains(&c) {
            break;
        }
        v = (v << 3) + (c - b'0') as u64;
    }
    v
}

fn clean_tar_name(raw: &[u8]) -> String {
    let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    let mut s = String::from_utf8_lossy(&raw[..end]).to_string();
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_string();
    }
    s
}

fn base_name(name: &str) -> String {
    name.rsplit('/').next().unwrap_or(name).to_string()
}

fn list_tar_entries(path: &Path) -> Result<Vec<TarEntry>, String> {
    let mut f = File::open(path).map_err(|e| format!("Impossible d'ouvrir l'archive : {e}"))?;
    let file_size = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut out = Vec::new();
    let mut pos = 0u64;
    let mut hdr = [0u8; 512];
    while pos + 512 <= file_size {
        f.seek(SeekFrom::Start(pos))
            .map_err(|e| format!("Lecture archive impossible : {e}"))?;
        if f.read_exact(&mut hdr).is_err() {
            break;
        }
        if hdr.iter().all(|&c| c == 0) {
            break;
        }
        let has_ustar = &hdr[257..262] == b"ustar";
        let raw_name = clean_tar_name(&hdr[0..100]);
        if !has_ustar && raw_name.is_empty() {
            break;
        }
        if raw_name.is_empty() {
            break;
        }
        let size = parse_octal(&hdr[124..136]);
        let typeflag = hdr[156] as char;
        let is_dir = typeflag == '5' || raw_name.ends_with('/');
        let offset = pos + 512;
        out.push(TarEntry {
            base_name: base_name(&raw_name),
            name: raw_name,
            offset,
            size,
            is_dir,
        });
        let data_blocks = (size + 511) / 512;
        pos = offset + data_blocks * 512;
    }
    Ok(out)
}

pub fn flashable_entries(path: &Path) -> Result<Vec<TarEntry>, String> {
    let entries = list_tar_entries(path)?;
    Ok(entries
        .into_iter()
        .filter(|e| {
            !e.is_dir && e.size > 0 && !e.name.to_lowercase().starts_with("meta-data")
        })
        .collect())
}

struct EntryReader {
    file: File,
    entry: TarEntry,
}

impl EntryReader {
    fn open(path: &Path, entry: &TarEntry) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("Impossible d'ouvrir l'archive : {e}"))?;
        Ok(Self {
            file,
            entry: entry.clone(),
        })
    }

    fn read_at(&mut self, rel: u64, len: usize) -> Result<Vec<u8>, String> {
        if rel > self.entry.size {
            return Err("Plage de lecture TAR invalide".to_string());
        }
        let len = len.min((self.entry.size - rel) as usize);
        if len == 0 {
            return Ok(Vec::new());
        }
        let mut buf = vec![0u8; len];
        let abs = self.entry.offset + rel;
        let mut done = 0usize;
        while done < len {
            let n = self
                .file
                .read_at(&mut buf[done..], abs + done as u64)
                .map_err(|e| format!("Lecture courte dans l'archive : {e}"))?;
            if n == 0 {
                return Err("Lecture courte dans l'archive".to_string());
            }
            done += n;
        }
        Ok(buf)
    }
}

// -------------------------------------------------------------------- LZ4

fn is_lz4_frame(b: &[u8]) -> bool {
    b.len() >= 4 && b[0] == 0x04 && b[1] == 0x22 && b[2] == 0x4D && b[3] == 0x18
}

fn strip_lz4_suffix(s: &str) -> String {
    if s.to_lowercase().ends_with(".lz4") {
        s[..s.len() - 4].to_string()
    } else {
        s.to_string()
    }
}

fn lz4_decompress_block(src: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity((src.len() * 3).min(max_out));
    let mut i = 0usize;
    while i < src.len() {
        if out.len() > max_out {
            return Err("Bloc LZ4 trop grand".to_string());
        }
        let token = src[i];
        i += 1;
        let mut lit_len = (token >> 4) as usize;
        if lit_len == 15 {
            loop {
                if i >= src.len() {
                    return Err("Bloc LZ4 tronqué (littéraux)".to_string());
                }
                let b = src[i];
                i += 1;
                lit_len += b as usize;
                if b != 255 {
                    break;
                }
            }
        }
        if i + lit_len > src.len() {
            return Err("Bloc LZ4 tronqué (copie littérale)".to_string());
        }
        out.extend_from_slice(&src[i..i + lit_len]);
        i += lit_len;
        if i >= src.len() {
            break;
        }
        if i + 2 > src.len() {
            return Err("Bloc LZ4 tronqué (offset)".to_string());
        }
        let offset = u16::from_le_bytes([src[i], src[i + 1]]) as usize;
        i += 2;
        if offset == 0 || offset > out.len() {
            return Err("Offset LZ4 invalide".to_string());
        }
        let mut match_len = (token & 0x0F) as usize + 4;
        if (token & 0x0F) == 15 {
            loop {
                if i >= src.len() {
                    return Err("Bloc LZ4 tronqué (longueur match)".to_string());
                }
                let b = src[i];
                i += 1;
                match_len += b as usize;
                if b != 255 {
                    break;
                }
            }
        }
        let start = out.len() - offset;
        for k in 0..match_len {
            let b = out[start + k];
            out.push(b);
            if out.len() > max_out {
                return Err("Bloc LZ4 trop grand".to_string());
            }
        }
    }
    Ok(out)
}

fn peek_lz4_content_size(entry: &TarEntry, path: &Path) -> i64 {
    if entry.size < 15 {
        return -1;
    }
    let Ok(mut r) = EntryReader::open(path, entry) else {
        return -1;
    };
    let head = match r.read_at(0, 20) {
        Ok(h) => h,
        Err(_) => return -1,
    };
    if !is_lz4_frame(&head) {
        return -1;
    }
    let flg = head[4];
    if flg & (1 << 3) == 0 {
        return -1;
    }
    if head.len() < 15 {
        return -1;
    }
    let cs = u64::from_le_bytes([
        head[6], head[7], head[8], head[9], head[10], head[11], head[12], head[13],
    ]);
    cs as i64
}

fn decompress_lz4_entry(path: &Path, entry: &TarEntry) -> Result<Vec<u8>, String> {
    let mut rd = EntryReader::open(path, entry)?;
    let all = rd.read_at(0, entry.size as usize)?;
    if !is_lz4_frame(&all) {
        return Ok(all);
    }
    let mut pos = 4usize;
    if pos + 2 > all.len() {
        return Err("En-tête LZ4 tronqué".to_string());
    }
    let flg = all[pos];
    let bd = all[pos + 1];
    pos += 2;
    if ((flg >> 6) & 0x3) != 1 {
        return Err("Version LZ4 non supportée".to_string());
    }
    let block_checksum = flg & (1 << 4) != 0;
    let content_size_flag = flg & (1 << 3) != 0;
    let content_checksum = flg & (1 << 2) != 0;
    let dict_id_flag = flg & 1 != 0;
    if content_size_flag {
        pos += 8;
    }
    if dict_id_flag {
        pos += 4;
    }
    pos += 1; // header checksum
    let bmax = ((bd >> 4) & 0x7) as usize;
    let max_block = match bmax {
        4 => 64 * 1024,
        5 => 256 * 1024,
        6 => 1024 * 1024,
        7 => 4 * 1024 * 1024,
        _ => 4 * 1024 * 1024,
    };
    let mut out = Vec::new();
    loop {
        if pos + 4 > all.len() {
            return Err("Taille de bloc LZ4 tronquée".to_string());
        }
        let bh = u32::from_le_bytes([all[pos], all[pos + 1], all[pos + 2], all[pos + 3]]);
        pos += 4;
        if bh == 0 {
            break;
        }
        let uncompressed = bh & 0x8000_0000 != 0;
        let bsize = (bh & 0x7FFF_FFFF) as usize;
        if bsize == 0 || pos + bsize > all.len() {
            return Err("Bloc LZ4 invalide".to_string());
        }
        if uncompressed {
            out.extend_from_slice(&all[pos..pos + bsize]);
        } else {
            let dec = lz4_decompress_block(&all[pos..pos + bsize], max_block)?;
            out.extend_from_slice(&dec);
        }
        pos += bsize;
        if block_checksum {
            if pos + 4 > all.len() {
                return Err("Checksum bloc LZ4 tronqué".to_string());
            }
            pos += 4;
        }
    }
    if content_checksum && pos + 4 > all.len() {
        return Err("Checksum contenu LZ4 tronqué".to_string());
    }
    Ok(out)
}

struct Lz4FrameStream {
    reader: EntryReader,
    comp_pos: u64,
    content_size: i64,
    max_block: usize,
    block_checksum: bool,
    content_checksum: bool,
    ended: bool,
    pending: Vec<u8>,
    pos: usize,
}

impl Lz4FrameStream {
    fn new(reader: EntryReader) -> Result<Self, String> {
        let mut s = Self {
            reader,
            comp_pos: 0,
            content_size: -1,
            max_block: 4 * 1024 * 1024,
            block_checksum: false,
            content_checksum: false,
            ended: false,
            pending: Vec::new(),
            pos: 0,
        };
        s.parse_header()?;
        Ok(s)
    }

    fn read_comp(&mut self, len: usize) -> Result<Vec<u8>, String> {
        let d = self.reader.read_at(self.comp_pos, len)?;
        self.comp_pos += d.len() as u64;
        Ok(d)
    }

    fn parse_header(&mut self) -> Result<(), String> {
        let mag = self.read_comp(4)?;
        if !is_lz4_frame(&mag) {
            return Err("Ce n'est pas une frame LZ4".to_string());
        }
        let flg_bd = self.read_comp(2)?;
        if flg_bd.len() < 2 {
            return Err("En-tête LZ4 tronqué".to_string());
        }
        let flg = flg_bd[0];
        let bd = flg_bd[1];
        if ((flg >> 6) & 0x3) != 1 {
            return Err("Version LZ4 non supportée".to_string());
        }
        self.block_checksum = flg & (1 << 4) != 0;
        let content_size_flag = flg & (1 << 3) != 0;
        self.content_checksum = flg & (1 << 2) != 0;
        let dict_id_flag = flg & 1 != 0;
        if content_size_flag {
            let cs = self.read_comp(8)?;
            if cs.len() >= 8 {
                self.content_size = u64::from_le_bytes([
                    cs[0], cs[1], cs[2], cs[3], cs[4], cs[5], cs[6], cs[7],
                ]) as i64;
            }
        }
        if dict_id_flag {
            self.read_comp(4)?;
        }
        self.read_comp(1)?;
        let bmax = ((bd >> 4) & 0x7) as usize;
        self.max_block = match bmax {
            4 => 64 * 1024,
            5 => 256 * 1024,
            6 => 1024 * 1024,
            7 => 4 * 1024 * 1024,
            _ => 4 * 1024 * 1024,
        };
        Ok(())
    }

    fn decode_next_block(&mut self) -> Result<(), String> {
        if self.ended {
            return Ok(());
        }
        let hdr = self.read_comp(4)?;
        if hdr.len() < 4 {
            return Err("En-tête de bloc LZ4 tronqué".to_string());
        }
        let bh = u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
        if bh == 0 {
            self.ended = true;
            if self.content_checksum {
                let _ = self.read_comp(4)?;
            }
            return Ok(());
        }
        let uncompressed = bh & 0x8000_0000 != 0;
        let bsize = (bh & 0x7FFF_FFFF) as usize;
        if bsize == 0 || bsize as u64 > self.reader.entry.size.saturating_sub(self.comp_pos) {
            return Err("Taille de bloc LZ4 invalide".to_string());
        }
        let block = self.read_comp(bsize)?;
        if uncompressed {
            self.pending.extend_from_slice(&block);
        } else {
            let dec = lz4_decompress_block(&block, self.max_block)?;
            self.pending.extend_from_slice(&dec);
        }
        if self.block_checksum {
            let _ = self.read_comp(4)?;
        }
        Ok(())
    }

    /// True at the end of the frame and after the last pending byte
    /// (used only in its simple form).
    #[allow(dead_code)]
    fn at_end(&self) -> bool {
        self.ended && self.pos >= self.pending.len()
    }

    fn compact(&mut self) {
        if self.pos > 0 {
            if self.pos >= self.pending.len() {
                self.pending.clear();
                self.pos = 0;
            } else if self.pos > 1024 * 1024 {
                self.pending.drain(0..self.pos);
                self.pos = 0;
            }
        }
    }

    fn read(&mut self, max_len: usize) -> Result<Vec<u8>, String> {
        if max_len == 0 {
            return Ok(Vec::new());
        }
        self.compact();
        while self.pending.len() - self.pos < max_len && !self.ended {
            self.decode_next_block()?;
            self.compact();
        }
        let avail = self.pending.len() - self.pos;
        let take = max_len.min(avail);
        let out = self.pending[self.pos..self.pos + take].to_vec();
        self.pos += take;
        Ok(out)
    }
}

// --------------------------------------------------------------- serial I/O

struct SerialPort {
    fd: libc::c_int,
    path: String,
    timeout_ms: u64,
    cancel: Arc<AtomicBool>,
}

unsafe impl Send for SerialPort {}

impl SerialPort {
    fn open(path: &str, cancel: Arc<AtomicBool>) -> Result<Self, String> {
        let cpath = CString::new(path).map_err(|_| "Chemin de port invalide".to_string())?;
        let fd = unsafe {
            libc::open(
                cpath.as_ptr(),
                libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK,
            )
        };
        if fd < 0 {
            let e = std::io::Error::last_os_error();
            return Err(format!(
                "Impossible d'ouvrir {path} ({e}). Vérifiez le mode Download et les droits sur le port série."
            ));
        }
        unsafe {
            let mut tio: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(fd, &mut tio) != 0 {
                let e = std::io::Error::last_os_error();
                libc::close(fd);
                return Err(format!("Port série {path} indisponible ({e})"));
            }
            libc::cfmakeraw(&mut tio);
            tio.c_cflag |= libc::CLOCAL | libc::CREAD;
            tio.c_cflag &= !(libc::PARENB | libc::CSTOPB | libc::CRTSCTS);
            tio.c_cflag = (tio.c_cflag & !libc::CSIZE) | libc::CS8;
            tio.c_iflag &= !(libc::IXON | libc::IXOFF | libc::IXANY);
            tio.c_cc[libc::VMIN] = 0;
            tio.c_cc[libc::VTIME] = 0;
            libc::cfsetispeed(&mut tio, libc::B115200);
            libc::cfsetospeed(&mut tio, libc::B115200);
            if libc::tcsetattr(fd, libc::TCSANOW, &tio) != 0 {
                let e = std::io::Error::last_os_error();
                libc::close(fd);
                return Err(format!("Configuration du port série impossible ({e})"));
            }
            libc::tcflush(fd, libc::TCIOFLUSH);
        }
        Ok(Self {
            fd,
            path: path.to_string(),
            timeout_ms: 60000,
            cancel,
        })
    }

    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn send_exact(&mut self, data: &[u8]) -> Result<(), String> {
        if self.fd < 0 {
            return Err("Port série non ouvert".to_string());
        }
        let mut off = 0usize;
        let start = Instant::now();
        while off < data.len() {
            if self.is_cancelled() {
                return Err("Stopped by user".to_string());
            }
            if start.elapsed() > Duration::from_secs(15) {
                return Err(format!("Serial write timeout on {}", self.path));
            }
            let mut pfd = libc::pollfd {
                fd: self.fd,
                events: libc::POLLOUT,
                revents: 0,
            };
            let pr = unsafe { libc::poll(&mut pfd, 1, 200) };
            if pr < 0 {
                let e = std::io::Error::last_os_error();
                if e.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(format!("Serial write failed on {} ({e})", self.path));
            }
            if pr == 0 {
                continue;
            }
            if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                return Err(format!("Serial write failed on {} (port déconnecté)", self.path));
            }
            let n = unsafe {
                libc::write(
                    self.fd,
                    data[off..].as_ptr() as *const libc::c_void,
                    data.len() - off,
                )
            };
            if n < 0 {
                let e = std::io::Error::last_os_error();
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::Interrupted
                {
                    continue;
                }
                return Err(format!("Serial write failed on {} ({e})", self.path));
            }
            if n == 0 {
                return Err(format!("Serial write returned 0 on {}", self.path));
            }
            off += n as usize;
        }
        Ok(())
    }

    fn recv_exact_timeout(&mut self, buf: &mut [u8], timeout_ms: u64) -> Result<(), String> {
        if self.fd < 0 {
            return Err("Port série non ouvert".to_string());
        }
        let mut got = 0usize;
        let start = Instant::now();
        while got < buf.len() {
            if self.is_cancelled() {
                return Err("Stopped by user".to_string());
            }
            let elapsed = start.elapsed().as_millis() as u64;
            if elapsed > timeout_ms {
                return Err(format!(
                    "Serial read timeout on {}, got {}/{}",
                    self.path,
                    got,
                    buf.len()
                ));
            }
            let remain = (timeout_ms - elapsed).min(200) as i32;
            let mut pfd = libc::pollfd {
                fd: self.fd,
                events: libc::POLLIN,
                revents: 0,
            };
            let pr = unsafe { libc::poll(&mut pfd, 1, remain) };
            if pr < 0 {
                let e = std::io::Error::last_os_error();
                if e.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(format!("Serial read failed on {} ({e})", self.path));
            }
            if pr == 0 {
                continue;
            }
            if pfd.revents & (libc::POLLERR | libc::POLLNVAL) != 0 {
                return Err(format!("Serial read failed on {} (erreur port)", self.path));
            }
            let n = unsafe {
                libc::read(
                    self.fd,
                    buf[got..].as_mut_ptr() as *mut libc::c_void,
                    buf.len() - got,
                )
            };
            if n < 0 {
                let e = std::io::Error::last_os_error();
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::Interrupted
                {
                    continue;
                }
                return Err(format!("Serial read failed on {} ({e})", self.path));
            }
            if n == 0 {
                if pfd.revents & libc::POLLHUP != 0 {
                    return Err(format!(
                        "Serial read failed on {} (port fermé par le téléphone)",
                        self.path
                    ));
                }
                continue;
            }
            got += n as usize;
        }
        Ok(())
    }

    fn recv_exact(&mut self, buf: &mut [u8]) -> Result<(), String> {
        let t = self.timeout_ms;
        self.recv_exact_timeout(buf, t)
    }

    fn close(&mut self) {
        if self.fd >= 0 {
            unsafe {
                libc::close(self.fd);
            }
            self.fd = -1;
        }
    }
}

impl Drop for SerialPort {
    fn drop(&mut self) {
        self.close();
    }
}

fn is_device_gone_error(msg: &str) -> bool {
    let l = msg.to_lowercase();
    l.contains("err=31")
        || l.contains("err=6")
        || l.contains("err=22")
        || l.contains("serial port not open")
        || l.contains("timeout")
        || l.contains("serial write failed")
        || l.contains("serial read failed")
}

// ----------------------------------------------------------- ODIN protocol

const RQT_INIT: i32 = 100;
const RQT_PIT: i32 = 101;
const RQT_XMIT: i32 = 102;
const RQT_CLOSE: i32 = 103;

const INIT_TARGET: i32 = 0;
const INIT_TOTAL_SIZE: i32 = 2;
const INIT_PACKET_SIZE: i32 = 5;

const PIT_SET: i32 = 0;
const PIT_GET: i32 = 1;
const PIT_START: i32 = 2;
const PIT_COMPLETE: i32 = 3;

const XMIT_DOWNLOAD: i32 = 0;
const XMIT_START: i32 = 2;
const XMIT_COMPLETE: i32 = 3;

const CLOSE_END: i32 = 0;
const CLOSE_REBOOT: i32 = 1;
const CLOSE_REBOOT_RECOVERY: i32 = 3;
const PIT_CHUNK: usize = 500;

struct OdinSession {
    serial: SerialPort,
    log: Vec<String>,
}

fn build_request(rqt_id: i32, rqt_data: i32, ints: &[i32]) -> [u8; 1024] {
    let mut b = [0u8; 1024];
    b[0..4].copy_from_slice(&rqt_id.to_le_bytes());
    b[4..8].copy_from_slice(&rqt_data.to_le_bytes());
    for (i, v) in ints.iter().take(9).enumerate() {
        let o = 8 + i * 4;
        b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    b
}

impl OdinSession {
    fn new(port: &str, cancel: Arc<AtomicBool>) -> Result<Self, String> {
        Ok(Self {
            serial: SerialPort::open(port, cancel)?,
            log: Vec::new(),
        })
    }

    fn log(&mut self, emit: &mut dyn FnMut(OdinEvent), s: impl Into<String>) {
        let s = s.into();
        self.log.push(s.clone());
        emit(OdinEvent::Log(s));
    }

    fn recv_response(
        &mut self,
        expect_id: i32,
        check_positive: bool,
    ) -> Result<(i32, i32), String> {
        let mut buf = [0u8; 8];
        self.serial.recv_exact(&mut buf)?;
        let res_id = i32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
        let ack = i32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
        if res_id == -1 {
            return Err("Bootloader FAIL (0xFFFFFFFF)".to_string());
        }
        if res_id != expect_id {
            return Err(format!(
                "Unexpected resId 0x{:08x} (expected 0x{:08x}), ack={}",
                res_id as u32, expect_id as u32, ack
            ));
        }
        if check_positive && ack < 0 {
            return Err(format!("Negative ACK {ack}"));
        }
        Ok((res_id, ack))
    }

    fn exchange_simple(&mut self, id: i32, param: i32) -> Result<i32, String> {
        let req = build_request(id, param, &[]);
        self.serial.send_exact(&req)?;
        let (_, ack) = self.recv_response(id, true)?;
        Ok(ack)
    }

    fn exchange_complex(&mut self, id: i32, param: i32, ints: &[i32]) -> Result<i32, String> {
        let req = build_request(id, param, ints);
        self.serial.send_exact(&req)?;
        let (_, ack) = self.recv_response(id, true)?;
        Ok(ack)
    }

    fn handshake(&mut self, emit: &mut dyn FnMut(OdinEvent)) -> Result<(), String> {
        self.log(emit, "Handshake: ODIN -> LOKE");
        self.serial.send_exact(b"ODIN")?;
        let mut pong = [0u8; 4];
        self.serial.recv_exact(&mut pong)?;
        if &pong != b"LOKE" {
            let got = String::from_utf8_lossy(&pong).to_string();
            return Err(format!("Handshake failed (got {got}, expected LOKE)"));
        }
        self.log(emit, "Handshake OK (LOKE)");
        Ok(())
    }

    fn begin_session(
        &mut self,
        packet_size: u64,
        emit: &mut dyn FnMut(OdinEvent),
    ) -> Result<i32, String> {
        self.handshake(emit)?;
        let raw = self.exchange_simple(RQT_INIT, INIT_TARGET)?;
        let b = raw.to_le_bytes();
        let version = i16::from_le_bytes([b[2], b[3]]) as i32;
        self.log(
            emit,
            format!(
                "Protocol version={} platform={} revision={}",
                version, b[1], b[0]
            ),
        );
        match version {
            0 | 1 => {}
            2 | 3 => {
                self.exchange_complex(RQT_INIT, INIT_PACKET_SIZE, &[packet_size as i32])?;
            }
            _ => return Err("Unsupported protocol version".to_string()),
        }
        Ok(version)
    }

    fn get_pit(&mut self, emit: &mut dyn FnMut(OdinEvent)) -> Result<Vec<u8>, String> {
        let size = self.exchange_simple(RQT_PIT, PIT_GET)?;
        if size <= 0 {
            return Err("Invalid PIT size".to_string());
        }
        let size = size as usize;
        let mut pit = vec![0u8; size];
        let parts = (size + PIT_CHUNK - 1) / PIT_CHUNK;
        for i in 0..parts {
            let req = build_request(RQT_PIT, PIT_START, &[i as i32]);
            self.serial.send_exact(&req)?;
            let offset = i * PIT_CHUNK;
            let chunk = PIT_CHUNK.min(size - offset);
            self.serial.recv_exact(&mut pit[offset..offset + chunk])?;
        }
        let saved = self.serial.timeout_ms;
        self.serial.timeout_ms = 200;
        let mut extra = [0u8; 8];
        match self.serial.recv_exact(&mut extra) {
            Ok(()) => {
                let res_id = i32::from_le_bytes([extra[0], extra[1], extra[2], extra[3]]);
                let ack = i32::from_le_bytes([extra[4], extra[5], extra[6], extra[7]]);
                self.log(
                    emit,
                    format!("PIT: drained extra ack resId=0x{res_id:x} ack={ack}"),
                );
            }
            Err(_) => {}
        }
        self.serial.timeout_ms = saved;
        self.exchange_simple(RQT_PIT, PIT_COMPLETE)?;
        Ok(pit)
    }

    fn set_pit(&mut self, pit: &[u8]) -> Result<(), String> {
        if pit.is_empty() {
            return Err("Empty PIT".to_string());
        }
        self.exchange_simple(RQT_PIT, PIT_SET)?;
        let size = pit.len() as i32;
        self.exchange_complex(RQT_PIT, PIT_START, &[size])?;
        self.serial.send_exact(pit)?;
        self.recv_response(RQT_PIT, true)?;
        self.exchange_complex(RQT_PIT, PIT_COMPLETE, &[size])?;
        Ok(())
    }

    fn send_total_size(&mut self, total: u64) -> Result<(), String> {
        let words = [
            (total & 0xFFFF_FFFF) as i32,
            ((total >> 32) & 0xFFFF_FFFF) as i32,
        ];
        self.exchange_complex(RQT_INIT, INIT_TOTAL_SIZE, &words)?;
        Ok(())
    }

    fn begin_download(&mut self, chunk: u64, packet_size: u64) -> Result<(), String> {
        self.exchange_simple(RQT_XMIT, XMIT_DOWNLOAD)?;
        let rounded = ((chunk + packet_size - 1) / packet_size) * packet_size;
        self.exchange_complex(RQT_XMIT, XMIT_START, &[rounded as i32])?;
        Ok(())
    }

    fn send_data_packet(&mut self, packet: &[u8]) -> Result<(), String> {
        self.serial.send_exact(packet)?;
        self.recv_response(0, false)?;
        Ok(())
    }

    fn end_download(
        &mut self,
        size_flashed: i64,
        part_id: i32,
        device_type: i32,
        is_last: bool,
        bin_type: i32,
        efs_clear: bool,
        boot_update: bool,
    ) -> Result<(), String> {
        let data = [
            0,
            size_flashed as i32,
            bin_type,
            device_type,
            part_id,
            if is_last { 1 } else { 0 },
            if efs_clear { 1 } else { 0 },
            if boot_update { 1 } else { 0 },
        ];
        self.exchange_complex(RQT_XMIT, XMIT_COMPLETE, &data)?;
        Ok(())
    }

    fn close_session(
        &mut self,
        reboot: bool,
        emit: &mut dyn FnMut(OdinEvent),
    ) -> Result<(), String> {
        if let Err(e) = self.exchange_simple(RQT_CLOSE, CLOSE_END) {
            if !is_device_gone_error(&e) {
                return Err(e);
            }
            self.log(emit, "Close session: device already disconnected (ok)");
            return Ok(());
        }
        if !reboot {
            return Ok(());
        }
        match self.exchange_simple(RQT_CLOSE, CLOSE_REBOOT) {
            Ok(_) => self.log(emit, "Reboot command sent"),
            Err(e) => {
                if !is_device_gone_error(&e) {
                    return Err(e);
                }
                self.log(emit, "Reboot: COM dropped after reboot (expected)");
            }
        }
        Ok(())
    }

    fn reboot_to_recovery(&mut self, emit: &mut dyn FnMut(OdinEvent)) -> Result<(), String> {
        match self.exchange_simple(RQT_CLOSE, CLOSE_REBOOT_RECOVERY) {
            Ok(_) => self.log(emit, "Reboot-to-recovery command sent"),
            Err(e) => {
                if !is_device_gone_error(&e) {
                    return Err(e);
                }
                self.log(emit, "Reboot recovery: COM dropped (expected)");
            }
        }
        Ok(())
    }
}

// ------------------------------------------------------------ flash planning

struct StreamSource {
    label: String,
    part: PitPartition,
    archive_path: PathBuf,
    entry: TarEntry,
    is_lz4: bool,
    payload_bytes: u64,
}

fn round_up(value: u64, unit: u64) -> u64 {
    if unit == 0 {
        return value;
    }
    ((value + unit - 1) / unit) * unit
}

fn send_chunk_packets(
    session: &mut OdinSession,
    chunk_data: &[u8],
    packet_size: u64,
    label: &str,
    base_done: u64,
    total: u64,
    cancel: &Arc<AtomicBool>,
    emit: &mut dyn FnMut(OdinEvent),
) -> Result<(), String> {
    let ps = packet_size as usize;
    let mut local = 0usize;
    while local < chunk_data.len() {
        if cancel.load(Ordering::Relaxed) {
            return Err("Stopped by user".to_string());
        }
        let n = ps.min(chunk_data.len() - local);
        let mut pkt = chunk_data[local..local + n].to_vec();
        if pkt.len() < ps {
            pkt.resize(ps, 0);
        }
        session.send_data_packet(&pkt)?;
        local += n;
        emit(OdinEvent::Progress {
            part: label.to_string(),
            done: (base_done + local as u64).min(total),
            total,
        });
        if n < ps {
            break;
        }
    }
    Ok(())
}

fn flash_raw_stream(
    session: &mut OdinSession,
    reader: &mut EntryReader,
    src: &StreamSource,
    opts: &FlashOptions,
    cancel: &Arc<AtomicBool>,
    emit: &mut dyn FnMut(OdinEvent),
) -> Result<(), String> {
    let total = src.payload_bytes;
    let packet_size = opts.packet_size;
    let buffer_size = opts.buffer_size;
    let mut offset = 0u64;
    emit(OdinEvent::Progress {
        part: src.label.clone(),
        done: 0,
        total,
    });
    while offset < total {
        if cancel.load(Ordering::Relaxed) {
            return Err("Stopped by user".to_string());
        }
        let chunk = buffer_size.min(total - offset);
        let chunk_data = reader.read_at(offset, chunk as usize)?;
        if chunk_data.len() as u64 != chunk {
            return Err("Short read from archive".to_string());
        }
        session.begin_download(chunk, packet_size)?;
        send_chunk_packets(
            session,
            &chunk_data,
            packet_size,
            &src.label,
            offset,
            total,
            cancel,
            emit,
        )?;
        offset += chunk;
        session.end_download(
            chunk as i64,
            src.part.id,
            src.part.device_type,
            offset >= total,
            src.part.bin_type,
            opts.efs_clear,
            opts.boot_update,
        )?;
    }
    Ok(())
}

fn flash_lz4_stream(
    session: &mut OdinSession,
    reader: EntryReader,
    src: &StreamSource,
    opts: &FlashOptions,
    cancel: &Arc<AtomicBool>,
    emit: &mut dyn FnMut(OdinEvent),
) -> Result<(), String> {
    let mut lz4 = Lz4FrameStream::new(reader)?;
    let total = if src.payload_bytes > 0 {
        src.payload_bytes
    } else {
        lz4.content_size.max(0) as u64
    };
    if total == 0 {
        return Err("LZ4 content size unknown".to_string());
    }
    session.log(
        emit,
        format!(
            "LZ4 host-decompress {} -> {} bytes (normal XMIT)",
            src.entry.base_name, total
        ),
    );
    emit(OdinEvent::Progress {
        part: src.label.clone(),
        done: 0,
        total,
    });
    let packet_size = opts.packet_size;
    let buffer_size = opts.buffer_size;
    let mut offset = 0u64;
    while offset < total {
        if cancel.load(Ordering::Relaxed) {
            return Err("Stopped by user".to_string());
        }
        let chunk = buffer_size.min(total - offset);
        let mut chunk_data: Vec<u8> = Vec::with_capacity(chunk as usize);
        while (chunk_data.len() as u64) < chunk {
            if cancel.load(Ordering::Relaxed) {
                return Err("Stopped by user".to_string());
            }
            let piece = lz4.read((chunk - chunk_data.len() as u64) as usize)?;
            if piece.is_empty() {
                return Err("LZ4 stream ended early".to_string());
            }
            chunk_data.extend_from_slice(&piece);
        }
        session.begin_download(chunk, packet_size)?;
        send_chunk_packets(
            session,
            &chunk_data,
            packet_size,
            &src.label,
            offset,
            total,
            cancel,
            emit,
        )?;
        offset += chunk;
        session.end_download(
            chunk as i64,
            src.part.id,
            src.part.device_type,
            offset >= total,
            src.part.bin_type,
            opts.efs_clear,
            opts.boot_update,
        )?;
    }
    Ok(())
}

fn match_pit_file<'a>(parts: &'a [PitPartition], member_name: &str) -> Option<&'a PitPartition> {
    let base = base_name(member_name);
    let no_lz4 = strip_lz4_suffix(&base);
    if let Some(p) = find_pit_by_file(parts, &no_lz4) {
        return Some(p);
    }
    if let Some(p) = find_pit_by_file(parts, &base) {
        return Some(p);
    }
    let stem = Path::new(&no_lz4)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    find_pit_by_name(parts, &stem)
}

fn plan_item(
    item: &FlashItem,
    parts: &[PitPartition],
    session: &mut OdinSession,
    emit: &mut dyn FnMut(OdinEvent),
) -> Result<Vec<StreamSource>, String> {
    let mut out = Vec::new();
    if !item.file_path.exists() {
        return Err(format!("Missing file: {}", item.file_path.display()));
    }
    let finish_source = |s: StreamSource,
                             session: &mut OdinSession,
                             emit: &mut dyn FnMut(OdinEvent)|
     -> Result<StreamSource, String> {
        let mut s = s;
        if s.is_lz4 {
            let content = peek_lz4_content_size(&s.entry, &s.archive_path);
            if content > 0 {
                s.payload_bytes = content as u64;
            } else if s.entry.size <= 64 * 1024 * 1024 {
                let raw = decompress_lz4_entry(&s.archive_path, &s.entry)?;
                s.payload_bytes = raw.len() as u64;
            } else {
                return Err(format!(
                    "{}: LZ4 missing content size (needed for large stream)",
                    s.entry.base_name
                ));
            }
        } else {
            s.payload_bytes = s.entry.size;
        }
        // Probe LZ4 for raw files / entries without .lz4 suffix.
        if !s.is_lz4 && s.payload_bytes >= 4 {
            if let Ok(mut probe) = EntryReader::open(&s.archive_path, &s.entry) {
                if let Ok(head) = probe.read_at(0, 4) {
                    if is_lz4_frame(&head) {
                        s.is_lz4 = true;
                        let content = peek_lz4_content_size(&s.entry, &s.archive_path);
                        if content > 0 {
                            s.payload_bytes = content as u64;
                        } else if s.entry.size <= 64 * 1024 * 1024 {
                            let raw = decompress_lz4_entry(&s.archive_path, &s.entry)?;
                            s.payload_bytes = raw.len() as u64;
                        } else {
                            return Err(format!(
                                "{}: LZ4 missing content size (needed for large stream)",
                                s.entry.base_name
                            ));
                        }
                    }
                }
            }
        }
        let _ = (session, emit);
        Ok(s)
    };

    if is_tar_like(&item.file_path) {
        let entries = flashable_entries(&item.file_path)?;
        for e in entries {
            if !item.selected_members.is_empty()
                && !item.selected_members.contains(&e.name)
                && !item.selected_members.contains(&e.base_name)
            {
                continue;
            }
            let Some(part) = match_pit_file(parts, &e.name) else {
                session.log(emit, format!("Skip (no PIT match): {}", e.name));
                continue;
            };
            let is_lz4 = e.base_name.to_lowercase().ends_with(".lz4");
            let src = StreamSource {
                label: part.name.clone(),
                part: part.clone(),
                archive_path: item.file_path.clone(),
                entry: e,
                is_lz4,
                payload_bytes: 0,
            };
            out.push(finish_source(src, session, emit)?);
        }
        if out.is_empty() {
            return Err("No selected tar members matched PIT".to_string());
        }
        return Ok(out);
    }

    let fname = item
        .file_path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut part = match_pit_file(parts, &fname).cloned();
    if part.is_none() {
        if let Some(pn) = &item.partition_name {
            part = find_pit_by_name(parts, pn).cloned();
        }
    }
    let Some(part) = part else {
        return Err(format!("Cannot map {fname} to PIT"));
    };
    let size = std::fs::metadata(&item.file_path)
        .map(|m| m.len())
        .unwrap_or(0);
    let entry = TarEntry {
        name: fname.clone(),
        base_name: fname.clone(),
        offset: 0,
        size,
        is_dir: false,
    };
    let is_lz4 = fname.to_lowercase().ends_with(".lz4");
    let src = StreamSource {
        label: part.name.clone(),
        part,
        archive_path: item.file_path.clone(),
        entry,
        is_lz4,
        payload_bytes: 0,
    };
    out.push(finish_source(src, session, emit)?);
    Ok(out)
}

// ------------------------------------------------------------------ jobs

pub enum OdinJob {
    DumpPit {
        port: String,
        save_path: PathBuf,
    },
    FlashPit {
        port: String,
        pit_path: PathBuf,
        reboot: bool,
    },
    FlashImages {
        port: String,
        items: Vec<FlashItem>,
        options: FlashOptions,
        reboot_recovery: bool,
    },
}

/// Persistent ODIN session (kept open between jobs like FlashWorker's serial handle).
struct LiveSession {
    port: String,
    session: OdinSession,
    #[allow(dead_code)]
    version: i32,
    parts: Vec<PitPartition>,
}

static LIVE_SESSION: OnceLock<Mutex<Option<LiveSession>>> = OnceLock::new();

fn live_slot() -> &'static Mutex<Option<LiveSession>> {
    LIVE_SESSION.get_or_init(|| Mutex::new(None))
}

/// Drops the cached session if its port disappeared (phone unplugged / rebooted).
pub fn invalidate_missing_ports(available: &[String]) {
    if let Ok(mut g) = live_slot().try_lock() {
        if let Some(l) = g.as_ref() {
            if !available.iter().any(|p| p == &l.port) {
                *g = None;
            }
        }
    }
}

fn do_dump_pit(
    live: &mut LiveSession,
    save_path: &Path,
    reused: bool,
    emit: &mut dyn FnMut(OdinEvent),
) -> Result<String, String> {
    if reused {
        let msg = "Reusing open ODIN session (no re-handshake)".to_string();
        live.session.log(emit, msg);
    }
    let pit = live.session.get_pit(emit)?;
    let parts = parse_pit(&pit)?;
    if let Some(parent) = save_path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let mut f = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(save_path)
        .map_err(|e| format!("Impossible d'écrire le fichier PIT : {e}"))?;
    f.write_all(&pit)
        .map_err(|e| format!("Écriture PIT impossible : {e}"))?;
    live.session.log(emit, format!("PIT partitions: {}", parts.len()));
    emit(OdinEvent::Pit(parts.clone()));
    live.parts = parts.clone();
    live.session
        .log(emit, format!("PIT enregistré : {}", save_path.display()));
    Ok(format!("PIT prêt ({} partitions)", parts.len()))
}

fn do_flash_pit(
    live: &mut LiveSession,
    pit_path: &Path,
    reboot: bool,
    emit: &mut dyn FnMut(OdinEvent),
) -> Result<String, String> {
    let pit = std::fs::read(pit_path).map_err(|e| format!("Cannot open PIT file: {e}"))?;
    if !pit_is_valid(&pit) {
        return Err("Invalid PIT file".to_string());
    }
    live.session.set_pit(&pit)?;
    live.session.log(emit, "PIT écrit sur le téléphone");
    if reboot {
        live.session.close_session(true, emit)?;
    }
    live.session
        .log(emit, "PIT flash finished — session closed");
    Ok(if reboot {
        "PIT flashed — device rebooting".to_string()
    } else {
        "PIT flashed".to_string()
    })
}

fn do_flash_images(
    live: &mut LiveSession,
    items: &[FlashItem],
    options: &FlashOptions,
    reboot_recovery: bool,
    cancel: Arc<AtomicBool>,
    emit: &mut dyn FnMut(OdinEvent),
) -> Result<String, String> {
    if live.parts.is_empty() {
        let pit = live.session.get_pit(emit)?;
        let parts = parse_pit(&pit)?;
        live.session.log(emit, format!("PIT partitions: {}", parts.len()));
        live.parts = parts;
    }
    emit(OdinEvent::Pit(live.parts.clone()));

    let LiveSession {
        session, parts, ..
    } = live;
    let mut plan: Vec<StreamSource> = Vec::new();
    let mut total_bytes = 0u64;
    for it in items {
        if cancel.load(Ordering::Relaxed) {
            return Err("Stopped by user".to_string());
        }
        for s in plan_item(it, parts, session, emit)? {
            total_bytes += s.payload_bytes;
            plan.push(s);
        }
    }
    session.send_total_size(total_bytes)?;
    session.log(
        emit,
        format!(
            "Plan: {} stream(s), {} bytes flash payload",
            plan.len(),
            total_bytes
        ),
    );

    for src in &plan {
        if cancel.load(Ordering::Relaxed) {
            return Err("Stopped by user".to_string());
        }
        let reader = EntryReader::open(&src.archive_path, &src.entry)?;
        session.log(
            emit,
            format!(
                "Flashing {} <- {} (id={}, payload={} bytes, lz4={})",
                src.label,
                src.entry.base_name,
                src.part.id,
                src.payload_bytes,
                if src.is_lz4 { "yes" } else { "no" }
            ),
        );
        session.log(
            emit,
            format!(
                "Open {} @ archive offset {}",
                src.entry.base_name, src.entry.offset
            ),
        );
        if src.is_lz4 {
            flash_lz4_stream(session, reader, src, options, &cancel, emit)?;
        } else {
            let mut reader = reader;
            flash_raw_stream(session, &mut reader, src, options, &cancel, emit)?;
        }
    }

    let finish_res = if reboot_recovery {
        session.reboot_to_recovery(emit)
    } else {
        session.close_session(options.reboot, emit)
    };
    match finish_res {
        Ok(()) => {}
        Err(e) => {
            if !(options.reboot || reboot_recovery) || !is_device_gone_error(&e) {
                return Err(e);
            }
            session.log(emit, "Device rebooted — COM closed (expected)");
        }
    }
    session.log(emit, "Flash finished — session closed");
    Ok(if options.reboot || reboot_recovery {
        "Flash completed — device rebooting".to_string()
    } else {
        "Flash completed successfully".to_string()
    })
}

/// Runs one Odin job and always emits `OdinEvent::Done` at the end.
pub fn run_job(job: OdinJob, cancel: Arc<AtomicBool>, emit: &mut dyn FnMut(OdinEvent)) {
    let (port, packet_size) = match &job {
        OdinJob::DumpPit { port, .. } | OdinJob::FlashPit { port, .. } => (port.clone(), 1024 * 1024),
        OdinJob::FlashImages { port, options, .. } => (port.clone(), options.packet_size),
    };
    let keep_session = matches!(job, OdinJob::DumpPit { .. });

    let mutex = live_slot();
    let mut guard = match mutex.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    if guard
        .as_ref()
        .map(|l| l.port != port)
        .unwrap_or(false)
    {
        *guard = None;
    }
    let reused = guard.is_some();
    if !reused {
        let opened = OdinSession::new(&port, cancel.clone()).and_then(|mut s| {
            s.log(emit, format!("Opened {port}"));
            let version = s.begin_session(packet_size, emit)?;
            Ok((s, version))
        });
        match opened {
            Ok((session, version)) => {
                *guard = Some(LiveSession {
                    port: port.clone(),
                    session,
                    version,
                    parts: Vec::new(),
                });
            }
            Err(e) => {
                *guard = None;
                emit(OdinEvent::Done {
                    ok: false,
                    message: e,
                });
                return;
            }
        }
    }

    let res = {
        let live = guard.as_mut().unwrap();
        match job {
            OdinJob::DumpPit { save_path, .. } => {
                do_dump_pit(live, &save_path, reused, emit)
            }
            OdinJob::FlashPit {
                pit_path, reboot, ..
            } => do_flash_pit(live, &pit_path, reboot, emit),
            OdinJob::FlashImages {
                items,
                options,
                reboot_recovery,
                ..
            } => do_flash_images(
                live,
                &items,
                &options,
                reboot_recovery,
                cancel.clone(),
                emit,
            ),
        }
    };

    if !(res.is_ok() && keep_session) {
        *guard = None;
    }
    match res {
        Ok(msg) => emit(OdinEvent::Done {
            ok: true,
            message: msg,
        }),
        Err(e) => {
            let stopped = cancel.load(Ordering::Relaxed) || e.contains("Stopped by user");
            emit(OdinEvent::Log(if stopped {
                "Stopped — session closed".to_string()
            } else {
                "Session closed after error".to_string()
            }));
            emit(OdinEvent::Done {
                ok: false,
                message: e,
            });
        }
    }
}

/// Default output path for a dumped PIT file.
pub fn default_pit_save_path() -> PathBuf {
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
    dir.join(format!("odin-pit-{secs}.pit"))
}

/// Lists flashable entries of enabled TAR slots for the UI table.
pub fn tar_member_list(slots: &[(String, String)]) -> Vec<(String, String, String, u64)> {
    let mut out = Vec::new();
    for (slot, path) in slots {
        if path.trim().is_empty() {
            continue;
        }
        let p = Path::new(path.trim());
        if !is_tar_like(p) {
            continue;
        }
        if let Ok(entries) = flashable_entries(p) {
            for e in entries {
                out.push((slot.clone(), p.to_string_lossy().to_string(), e.name, e.size));
            }
        }
    }
    out
}

/// Helps the UI compute payload preview lines.
pub fn file_size_text(n: u64) -> String {
    if n >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", n as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if n >= 1024 * 1024 {
        format!("{} MB", n / (1024 * 1024))
    } else {
        format!("{} KB", (n / 1024).max(1))
    }
}

#[allow(dead_code)]
fn _keep_helpers_unused() {
    let _ = round_up(1, 1);
    let _ = Duration::from_millis(1);
}
