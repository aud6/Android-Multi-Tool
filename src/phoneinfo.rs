//! Complete device spec sheet collected from the phone with a single adb shell call.

use std::collections::HashMap;
use std::time::Duration;

use crate::adb;

#[derive(Clone, Default)]
pub struct ScreenSpec {
    pub width: u32,
    pub height: u32,
    pub density: Option<u32>,
    pub xdpi: Option<f32>,
    pub ydpi: Option<f32>,
    pub refresh_current: Option<f32>,
    pub refresh_rates: Vec<f32>,
    pub hdr_types: Vec<u32>,
    pub max_luminance: Option<f32>,
    pub corner_radius: Option<u32>,
    pub cutout_top: Option<u32>,
    pub color_modes: Vec<u32>,
    pub brightness: Option<u32>,
    pub timeout_ms: Option<u32>,
}

#[derive(Clone, Default)]
pub struct BatterySpec {
    pub level: Option<u32>,
    pub status: Option<u32>,
    pub health: Option<u32>,
    pub present: bool,
    pub voltage_mv: Option<u32>,
    pub temperature_c: Option<f32>,
    pub technology: String,
    pub charge_counter_uah: Option<u64>,
    pub max_capacity_uah: Option<u64>,
    pub design_capacity_uah: Option<u64>,
    pub max_charging_current_ua: Option<u64>,
    pub max_charging_voltage_uv: Option<u64>,
    pub usb_powered: bool,
    pub ac_powered: bool,
    pub wireless_powered: bool,
    pub dock_powered: bool,
}

impl BatterySpec {
    pub fn status_label(&self) -> &'static str {
        match self.status {
            Some(1) => "Inconnu",
            Some(2) => "En charge",
            Some(3) => "Décharge",
            Some(4) => "Non en charge",
            Some(5) => "Pleine",
            _ => "—",
        }
    }

    pub fn health_label(&self) -> &'static str {
        match self.health {
            Some(1) => "Inconnue",
            Some(2) => "Bonne",
            Some(3) => "Surchauffe",
            Some(4) => "Morte",
            Some(5) => "Surtension",
            Some(6) => "Défaillance",
            Some(7) => "Trop froide",
            _ => "—",
        }
    }

    pub fn power_source(&self) -> String {
        let mut parts = Vec::new();
        if self.usb_powered {
            parts.push("USB");
        }
        if self.ac_powered {
            parts.push("Secteur");
        }
        if self.wireless_powered {
            parts.push("Sans fil");
        }
        if self.dock_powered {
            parts.push("Station");
        }
        if parts.is_empty() {
            "Batterie".to_string()
        } else {
            parts.join(" + ")
        }
    }
}

#[derive(Clone, Default)]
pub struct StorageSpec {
    pub total_kb: u64,
    pub used_kb: u64,
    pub avail_kb: u64,
}

#[derive(Clone, Default)]
pub struct CameraSpec {
    pub ids: Vec<String>,
    pub front: bool,
    pub flash: bool,
    pub megapixels: f32,
    pub pixels: (u32, u32),
    pub physical_mm: Option<(f32, f32)>,
    pub focal_mm: Option<f32>,
    pub aperture: Option<f32>,
    pub level: Option<u32>,
}

#[derive(Clone, Default)]
pub struct SensorSpec {
    pub kind: String,
    pub name: String,
    pub vendor: String,
}

#[derive(Clone, Default)]
pub struct NetSpec {
    pub wifi_on: bool,
    pub bluetooth_on: bool,
    pub airplane_on: bool,
    pub operator: String,
    pub sim_operator: String,
    pub network_type: String,
    pub sim_state: String,
    pub timezone: String,
    pub locale: String,
    pub addrs: Vec<(String, String)>,
}

#[derive(Clone, Default)]
pub struct PhoneInfo {
    pub props: Vec<(String, String)>,
    prop_map: HashMap<String, String>,
    pub uname: String,
    pub selinux: String,
    pub screen: ScreenSpec,
    pub battery: BatterySpec,
    pub mem_total_kb: u64,
    pub mem_avail_kb: u64,
    pub cpu_cores: u32,
    pub cpu_max_khz: Vec<u32>,
    pub gpu_vendor: String,
    pub gpu_renderer: String,
    pub gles_version: String,
    pub storage: Option<StorageSpec>,
    pub cameras: Vec<CameraSpec>,
    pub sensors: Vec<SensorSpec>,
    pub features: Vec<String>,
    pub net: NetSpec,
    pub uptime_s: u64,
}

impl PhoneInfo {
    pub fn prop(&self, key: &str) -> &str {
        self.prop_map.get(key).map(|s| s.as_str()).unwrap_or("")
    }

    pub fn prop_or(&self, key: &str, fallback: &str) -> String {
        let v = self.prop(key);
        if v.is_empty() {
            fallback.to_string()
        } else {
            v.to_string()
        }
    }

    pub fn num(&self, key: &str) -> Option<u64> {
        let v = self.prop(key).trim();
        if v.is_empty() {
            None
        } else {
            v.parse().ok()
        }
    }

    /// Kernel release, e.g. "5.4.302-Lineage".
    pub fn kernel_release(&self) -> String {
        self.uname
            .split_whitespace()
            .nth(2)
            .unwrap_or("")
            .to_string()
    }

    /// Rest of `uname -a` after the release: version and machine.
    pub fn kernel_version(&self) -> String {
        let mut it = self.uname.split_whitespace();
        let _ = it.next();
        let _ = it.next();
        let _ = it.next();
        it.collect::<Vec<_>>().join(" ")
    }

    pub fn has_feature(&self, name: &str) -> bool {
        self.features.iter().any(|f| f == name)
    }
}

const SCRIPT: &str = r#"echo '@@PROPS'
getprop
echo '@@UNAME'
uname -a
echo '@@SELINUX'
getenforce
echo '@@WM'
wm size
wm density
echo '@@DISPLAY'
dumpsys display | grep -m1 'mBaseDisplayInfo='
echo '@@BATTERY'
dumpsys battery
echo '@@MEM'
grep -E '^(MemTotal|MemAvailable):' /proc/meminfo
echo '@@CPU'
grep -c '^processor' /proc/cpuinfo
for f in /sys/devices/system/cpu/cpu*/cpufreq/cpuinfo_max_freq; do cat "$f" 2>/dev/null; echo; done | sort -n | uniq | tr '\n' ' '
echo
echo '@@GPU'
dumpsys SurfaceFlinger | grep -m1 '^GLES:'
echo '@@DF'
df -k /storage/emulated 2>/dev/null | tail -1
echo '@@CAM'
dumpsys media.camera | grep -A1 -E '^== Camera HAL device .*static information|^    Has a flash unit:|^    Facing:|^    Orientation:|android\.sensor\.info\.pixelArraySize|android\.sensor\.info\.physicalSize|android\.lens\.info\.availableFocalLengths|android\.lens\.info\.availableApertures|android\.info\.supportedHardwareLevel'
echo '@@SENSORS'
dumpsys sensorservice | sed -n '/Sensor List:/,/Fusion States/p'
echo '@@FEATURES'
pm list features
echo '@@NET'
echo "WIFI=$(settings get global wifi_on)"
echo "BT=$(settings get global bluetooth_on)"
echo "AIRPLANE=$(settings get global airplane_mode_on)"
echo "OP=$(getprop gsm.operator.alpha)"
echo "SIMOP=$(getprop gsm.sim.operator.alpha)"
echo "NETTYPE=$(getprop gsm.network.type)"
echo "SIMSTATE=$(getprop gsm.sim.state)"
echo "TZ=$(getprop persist.sys.timezone)"
echo "LOCALE=$(getprop persist.sys.locale)"
echo "BRIGHT=$(settings get system screen_brightness)"
echo "TIMEOUT=$(settings get system screen_off_timeout)"
echo '@@NETADDR'
ip -4 addr show scope global 2>/dev/null | grep -E '^[0-9]+: |inet '
echo '@@UPTIME'
cat /proc/uptime
"#;

pub fn load(serial: &str) -> Result<PhoneInfo, String> {
    let out = adb::shell(serial, SCRIPT, Duration::from_secs(30));
    if !out.ok() {
        let msg = out.text.trim();
        return Err(if msg.is_empty() {
            "Impossible de lire les informations du téléphone.".to_string()
        } else {
            msg.lines().next().unwrap_or(msg).to_string()
        });
    }
    if !out.text.contains("@@PROPS") {
        return Err("Réponse du téléphone illisible.".to_string());
    }
    Ok(parse(&out.text))
}

fn parse(text: &str) -> PhoneInfo {
    let mut sections: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut current: Option<&str> = None;
    for line in text.lines() {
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

    let mut info = PhoneInfo::default();

    // System properties.
    for line in sec("PROPS") {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix('[') {
            if let Some((key, val)) = rest.split_once("]: [") {
                let val = val.strip_suffix(']').unwrap_or(val);
                info.props.push((key.to_string(), val.to_string()));
                info.prop_map.insert(key.to_string(), val.to_string());
            }
        }
    }
    info.props.sort_by(|a, b| a.0.cmp(&b.0));

    info.uname = sec("UNAME").join(" ").trim().to_string();
    info.selinux = sec("SELINUX")
        .first()
        .map(|s| s.trim().to_string())
        .unwrap_or_default();

    // Screen.
    let display = sec("DISPLAY").join("\n");
    let wm = sec("WM").join(" ");
    info.screen = parse_screen(&display, &wm);

    // Battery.
    let mut bmap: HashMap<String, String> = HashMap::new();
    for line in sec("BATTERY") {
        if let Some((k, v)) = line.split_once(':') {
            bmap.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    let bnum = |k: &str| -> Option<u64> { bmap.get(k).and_then(|v| v.trim().parse().ok()) };
    let b = &mut info.battery;
    b.level = bnum("level").map(|v| v as u32);
    b.status = bnum("status").map(|v| v as u32);
    b.health = bnum("health").map(|v| v as u32);
    b.present = bmap.get("present").map(|v| v == "true").unwrap_or(false);
    b.voltage_mv = bnum("voltage").map(|v| v as u32);
    b.temperature_c = bnum("temperature").map(|v| v as f32 / 10.0);
    b.technology = bmap.get("technology").cloned().unwrap_or_default();
    b.charge_counter_uah = bnum("Charge counter");
    b.max_capacity_uah = bnum("Maximum capacity");
    b.design_capacity_uah = bnum("Design capacity");
    b.max_charging_current_ua = bnum("Max charging current");
    b.max_charging_voltage_uv = bnum("Max charging voltage");
    b.usb_powered = bmap.get("USB powered").map(|v| v == "true").unwrap_or(false);
    b.ac_powered = bmap.get("AC powered").map(|v| v == "true").unwrap_or(false);
    b.wireless_powered = bmap
        .get("Wireless powered")
        .map(|v| v == "true")
        .unwrap_or(false);
    b.dock_powered = bnum("Dock powered").map(|v| v != 0).unwrap_or(false);

    // Memory.
    for line in sec("MEM") {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 {
            let kb = parts[1].parse::<u64>().unwrap_or(0);
            if line.starts_with("MemTotal") {
                info.mem_total_kb = kb;
            } else if line.starts_with("MemAvailable") {
                info.mem_avail_kb = kb;
            }
        }
    }

    // CPU.
    if let Some(first) = sec("CPU").first() {
        info.cpu_cores = first.trim().parse().unwrap_or(0);
    }
    if let Some(list) = sec("CPU").get(1) {
        info.cpu_max_khz = list
            .split_whitespace()
            .filter_map(|t| t.parse::<u32>().ok())
            .collect();
    }

    // GPU.
    if let Some(line) = sec("GPU").first() {
        let rest = line.trim().strip_prefix("GLES:").unwrap_or(line).trim();
        let parts: Vec<&str> = rest.split(',').map(|p| p.trim()).collect();
        if parts.len() >= 3 {
            info.gpu_vendor = parts[0].to_string();
            info.gpu_renderer = parts[1].replace(" (TM)", "");
            info.gles_version = parts[2].to_string();
        }
    }

    // Storage.
    if let Some(line) = sec("DF").last() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 4 {
            let total = parts[1].parse::<u64>().unwrap_or(0);
            let used = parts[2].parse::<u64>().unwrap_or(0);
            let avail = parts[3].parse::<u64>().unwrap_or(0);
            if total > 0 {
                info.storage = Some(StorageSpec {
                    total_kb: total,
                    used_kb: used,
                    avail_kb: avail,
                });
            }
        }
    }

    info.cameras = parse_cameras(&sec("CAM"));

    // Sensors.
    let mut seen_sensors: Vec<String> = Vec::new();
    for line in sec("SENSORS") {
        let line = line.trim();
        if !line.starts_with("0x") || !line.contains("| type: ") {
            continue;
        }
        let parts: Vec<&str> = line.split('|').map(|p| p.trim()).collect();
        if parts.len() < 4 {
            continue;
        }
        let Some(name) = parts[0].split_once(')').map(|(_, n)| n.trim()) else {
            continue;
        };
        let vendor = parts[1].to_string();
        let type_part = parts[3].strip_prefix("type:").unwrap_or("").trim();
        let type_id = type_part.split('(').next().unwrap_or(type_part).trim();
        let kind = sensor_label(type_id);
        let key = type_id.to_string();
        if seen_sensors.contains(&key) {
            continue;
        }
        seen_sensors.push(key);
        info.sensors.push(SensorSpec {
            kind,
            name: name.to_string(),
            vendor,
        });
    }

    // Hardware / software features.
    for line in sec("FEATURES") {
        if let Some(f) = line.trim().strip_prefix("feature:") {
            info.features.push(f.to_string());
        }
    }

    // Network & display settings.
    let mut nmap: HashMap<String, String> = HashMap::new();
    for line in sec("NET") {
        if let Some((k, v)) = line.split_once('=') {
            nmap.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    let flag = |k: &str| -> bool {
        nmap.get(k)
            .map(|v| v.trim() == "1" || v.trim() == "true")
            .unwrap_or(false)
    };
    let n = &mut info.net;
    n.wifi_on = flag("WIFI");
    n.bluetooth_on = flag("BT");
    n.airplane_on = flag("AIRPLANE");
    n.operator = nmap.get("OP").cloned().unwrap_or_default();
    n.sim_operator = nmap.get("SIMOP").cloned().unwrap_or_default();
    n.network_type = nmap.get("NETTYPE").cloned().unwrap_or_default();
    n.sim_state = nmap.get("SIMSTATE").cloned().unwrap_or_default();
    n.timezone = nmap.get("TZ").cloned().unwrap_or_default();
    n.locale = nmap.get("LOCALE").cloned().unwrap_or_default();

    info.screen.brightness = nmap.get("BRIGHT").and_then(|v| v.trim().parse().ok());
    info.screen.timeout_ms = nmap.get("TIMEOUT").and_then(|v| v.trim().parse().ok());

    let mut iface = String::new();
    for line in sec("NETADDR") {
        let line = line.trim_end();
        if let Some((head, _)) = line.split_once(':') {
            if head.trim().chars().all(|c| c.is_ascii_digit()) && !head.trim().is_empty() {
                let name = line
                    .split(':')
                    .nth(1)
                    .unwrap_or("")
                    .trim()
                    .split('@')
                    .next()
                    .unwrap_or("")
                    .to_string();
                iface = name;
                continue;
            }
        }
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("inet ") {
            let ip = rest.split_whitespace().next().unwrap_or("");
            let ip = ip.split('/').next().unwrap_or(ip);
            if !ip.is_empty() && !iface.is_empty() {
                n.addrs.push((iface.clone(), ip.to_string()));
            }
        }
    }

    if let Some(first) = sec("UPTIME").first() {
        info.uptime_s = first
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0) as u64;
    }

    info
}

fn parse_screen(display: &str, wm: &str) -> ScreenSpec {
    let mut s = ScreenSpec::default();
    // Fallback from `wm size` / `wm density`.
    for line in wm.lines() {
        let line = line.trim();
        let mut it = line.split_whitespace();
        match it.next() {
            Some("Physical") | Some("Override") => {
                let kind = it.next().unwrap_or("");
                let val = it.next().unwrap_or("");
                if kind == "size:" {
                    if let Some((w, h)) = val.split_once('x') {
                        let (w, h) = (
                            w.parse::<u32>().unwrap_or(0),
                            h.parse::<u32>().unwrap_or(0),
                        );
                        if w > 0 && h > 0 && (s.width == 0 || line.starts_with("Override")) {
                            s.width = w;
                            s.height = h;
                        }
                    }
                } else if kind == "density:" {
                    if let Ok(d) = val.parse::<u32>() {
                        s.density = Some(d);
                    }
                }
            }
            _ => {}
        }
    }
    if display.is_empty() {
        return s;
    }
    if let Some(idx) = display.find("real ") {
        let rest = &display[idx + 5..];
        let parts: Vec<&str> = rest.split_whitespace().collect();
        if parts.len() >= 3 && parts[1] == "x" {
            if let (Ok(w), Ok(h)) = (parts[0].parse::<u32>(), parts[2].parse::<u32>()) {
                s.width = w;
                s.height = h;
            }
        }
    }
    if let Some(idx) = display.find("density ") {
        let rest = &display[idx + 8..];
        let mut it = rest.split_whitespace();
        if let Some(d) = it.next().and_then(|v| v.parse::<u32>().ok()) {
            s.density = Some(d);
        }
        if let Some(paren) = rest.find('(') {
            if let Some(end) = rest[paren..].find(')') {
                let inner = &rest[paren + 1..paren + end];
                if let Some((x, y)) = inner.split_once('x') {
                    s.xdpi = x.trim().parse().ok();
                    s.ydpi = y.trim().parse().ok();
                }
            }
        }
    }
    if let Some(idx) = display.find("renderFrameRate ") {
        let rest = &display[idx + 16..];
        let tok = rest.split(|c: char| c == ',' || c.is_whitespace()).next();
        if let Some(v) = tok.and_then(|t| t.parse::<f32>().ok()) {
            s.refresh_current = Some(v);
        }
    }
    if let Some(idx) = display.find("supportedModes [") {
        let rest = &display[idx..];
        let end = rest.find(']').map(|i| i + 1).unwrap_or(rest.len());
        let block = &rest[..end];
        let mut rates: Vec<f32> = Vec::new();
        let mut search = block;
        while let Some(i) = search.find("fps=") {
            let after = &search[i + 4..];
            let tok: String = after
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if let Ok(v) = tok.parse::<f32>() {
                if !rates.iter().any(|r| (r - v).abs() < 0.05) {
                    rates.push(v);
                }
            }
            search = &after[tok.len()..];
        }
        rates.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        s.refresh_rates = rates;
    }
    if let Some(idx) = display.find("mSupportedHdrTypes=[") {
        let rest = &display[idx + 21..];
        if let Some(end) = rest.find(']') {
            s.hdr_types = rest[..end]
                .split(',')
                .filter_map(|t| t.trim().parse::<u32>().ok())
                .collect();
        }
    }
    if let Some(idx) = display.find("mMaxLuminance=") {
        let rest = &display[idx + 14..];
        let tok: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        s.max_luminance = tok.parse().ok();
    }
    if let Some(idx) = display.find("RoundedCorner{position=TopLeft") {
        let rest = &display[idx..];
        if let Some(i) = rest.find("radius=") {
            let after = &rest[i + 7..];
            let tok: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            s.corner_radius = tok.parse().ok();
        }
    }
    if let Some(idx) = display.find("DisplayCutout{insets=") {
        let block = &display[idx..];
        if let Some(ri) = block.find("Rect(") {
            let rest = &block[ri + 5..];
            if let Some(end) = rest.find(')') {
                let nums: Vec<u32> = rest[..end]
                    .split(|c: char| !c.is_ascii_digit() && c != '-')
                    .filter(|t| !t.is_empty())
                    .filter_map(|t| t.parse::<i64>().ok())
                    .filter(|v| *v >= 0)
                    .map(|v| v as u32)
                    .collect();
                if nums.len() >= 2 && nums[1] > 0 {
                    s.cutout_top = Some(nums[1]);
                }
            }
        }
    }
    if let Some(idx) = display.find("supportedColorModes [") {
        let rest = &display[idx + 21..];
        if let Some(end) = rest.find(']') {
            s.color_modes = rest[..end]
                .split(',')
                .filter_map(|t| t.trim().parse::<u32>().ok())
                .collect();
        }
    }
    s
}

fn parse_cameras(lines: &[&str]) -> Vec<CameraSpec> {
    struct RawCam {
        id: String,
        front: bool,
        flash: bool,
        pixels: (u32, u32),
        physical: Option<(f32, f32)>,
        focal: Option<f32>,
        aperture: Option<f32>,
        level: Option<u32>,
    }
    let mut raws: Vec<RawCam> = Vec::new();
    let mut cur: Option<RawCam> = None;
    let mut pending = "";
    for raw_line in lines {
        let line = raw_line.trim();
        if raw_line.starts_with("== Camera HAL device") && raw_line.contains("static information") {
            if let Some(c) = cur.take() {
                raws.push(c);
            }
            let id = raw_line
                .split_whitespace()
                .nth(4)
                .unwrap_or("")
                .rsplit('/')
                .next()
                .unwrap_or("")
                .to_string();
            cur = Some(RawCam {
                id,
                front: false,
                flash: false,
                pixels: (0, 0),
                physical: None,
                focal: None,
                aperture: None,
                level: None,
            });
            pending = "";
            continue;
        }
        if line.starts_with("== ") {
            pending = "";
            continue;
        }
        let Some(cam) = cur.as_mut() else { continue };
        if let Some(v) = raw_line.strip_prefix("    Has a flash unit:") {
            cam.flash = v.trim() == "true";
            pending = "";
            continue;
        }
        if let Some(v) = raw_line.strip_prefix("    Facing:") {
            cam.front = v.trim().eq_ignore_ascii_case("Front");
            pending = "";
            continue;
        }
        if raw_line.starts_with("    Orientation:") {
            continue;
        }
        if raw_line.contains("android.sensor.info.pixelArraySize") {
            pending = "pixels";
            continue;
        }
        if raw_line.contains("android.sensor.info.physicalSize") {
            pending = "physical";
            continue;
        }
        if raw_line.contains("android.lens.info.availableFocalLengths") {
            pending = "focal";
            continue;
        }
        if raw_line.contains("android.lens.info.availableApertures") {
            pending = "aperture";
            continue;
        }
        if raw_line.contains("android.info.supportedHardwareLevel") {
            pending = "level";
            continue;
        }
        if !pending.is_empty() && line.starts_with('[') && line.ends_with(']') {
            let inner = &line[1..line.len() - 1];
            let nums: Vec<f32> = inner
                .split_whitespace()
                .filter_map(|t| t.parse::<f32>().ok())
                .collect();
            match pending {
                "pixels" if nums.len() >= 2 => {
                    cam.pixels = (nums[0] as u32, nums[1] as u32);
                }
                "physical" if nums.len() >= 2 => {
                    cam.physical = Some((nums[0], nums[1]));
                }
                "focal" if !nums.is_empty() => cam.focal = Some(nums[0]),
                "aperture" if !nums.is_empty() => cam.aperture = Some(nums[0]),
                "level" if !nums.is_empty() => cam.level = Some(nums[0] as u32),
                _ => {}
            }
            pending = "";
        }
    }
    if let Some(c) = cur.take() {
        raws.push(c);
    }
    raws.retain(|c| c.pixels.0 > 0 && c.pixels.1 > 0);

    // Group identical sensors (several ids often expose the same module).
    let mut groups: Vec<CameraSpec> = Vec::new();
    for r in raws {
        let mp = (r.pixels.0 as f32 * r.pixels.1 as f32 / 1_000_000.0 * 10.0).round() / 10.0;
        let same = groups.iter_mut().find(|g| {
            g.front == r.front
                && g.pixels == r.pixels
                && g.flash == r.flash
                && match (g.focal_mm, r.focal) {
                    (Some(a), Some(b)) => (a - b).abs() < 0.05,
                    _ => false,
                }
        });
        if let Some(g) = same {
            g.ids.push(r.id);
        } else {
            groups.push(CameraSpec {
                ids: vec![r.id],
                front: r.front,
                flash: r.flash,
                megapixels: mp,
                pixels: r.pixels,
                physical_mm: r.physical,
                focal_mm: r.focal,
                aperture: r.aperture,
                level: r.level,
            });
        }
    }
    // Back cameras first, then front.
    groups.sort_by(|a, b| a.front.cmp(&b.front).then(b.megapixels.total_cmp(&a.megapixels)));
    groups
}

fn sensor_label(type_id: &str) -> String {
    let short = type_id.strip_prefix("android.sensor.").unwrap_or(type_id);
    let label = match short {
        "accelerometer" => "Accéléromètre",
        "magnetic_field" => "Magnétomètre",
        "magnetic_field_uncalibrated" => "Magnétomètre non calibré",
        "orientation" => "Orientation",
        "gyroscope" => "Gyroscope",
        "gyroscope_uncalibrated" => "Gyroscope non calibré",
        "light" => "Capteur de lumière",
        "pressure" => "Baromètre",
        "proximity" => "Capteur de proximité",
        "gravity" => "Gravité",
        "linear_acceleration" => "Accélération linéaire",
        "rotation_vector" => "Vecteur de rotation",
        "game_rotation_vector" => "Vecteur de rotation (jeu)",
        "geomagnetic_rotation_vector" => "Vecteur de rotation géomagnétique",
        "step_detector" => "Détecteur de pas",
        "step_counter" => "Compteur de pas",
        "significant_motion" => "Mouvement significatif",
        "tilt_detector" => "Détecteur d'inclinaison",
        "device_orientation" => "Orientation de l'appareil",
        "ambient_temperature" => "Température ambiante",
        "relative_humidity" => "Humidité relative",
        "heart_rate" => "Fréquence cardiaque",
        "pose_6dof" => "Position 6 axes",
        "stationary_detect" => "Détection d'immobilité",
        "motion_detect" => "Détection de mouvement",
        "pick_up_gesture" => "Geste de prise en main",
        "hinge_angle" => "Angle de charnière",
        "xiaomi.sensor.sar_algo" | "xiaomi.sensor.sar_algo_1" | "xiaomi.sensor.sar_secondary" => "Capteur SAR",
        "xiaomi.sensor.phonecall" => "Détection d'appel",
        "xiaomi.sensor.oem_pocket" => "Détection en poche",
        "xiaomi.sensor.knuckle" => "Captures par jointures",
        "xiaomi.sensor.hand_detect" => "Détection de main",
        "xiaomi.sensor.front_cct" | "xiaomi.sensor.front_cct_strm" => "Température de couleur (avant)",
        "xiaomi.sensor.elevator" => "Détecteur d'ascenseur",
        "xiaomi.sensor.back_lux" => "Luminosité arrière",
        "xiaomi.sensor.activity_recognition" => "Reconnaissance d'activité",
        "xiaomi.sensor.3d_signature" => "Signature 3D",
        "xiaomi.sensor.pressure.factory" => "Pression (usine)",
        "xiaomi.sensor.ambientlight.factory" => "Lumière ambiante (usine)",
        "xiaomi.sensor.large_area_detect" => "Détection de grande zone",
        "xiaomi.sensor.dbtap" => "Double tap (dos)",
        "xiaomi.sensor.aod" => "Always-on display",
        "xiaomi.sensor.nonui" => "Capteur non-UI",
        "xiaomi.sensor.oem13" => "Capteur OEM 13",
        _ => return short.to_string(),
    };
    label.to_string()
}

pub fn hdr_label(t: u32) -> &'static str {
    match t {
        1 => "Dolby Vision",
        2 => "HDR10",
        3 => "HLG",
        4 => "HDR10+",
        _ => "",
    }
}

/// Human readable label for an `android.hardware.*` feature.
pub fn feature_label(raw: &str) -> String {
    let (key, val) = match raw.split_once('=') {
        Some((k, v)) => (k, Some(v)),
        None => (raw, None),
    };
    let suffix = key.strip_prefix("android.hardware.").unwrap_or(key);
    let label = match suffix {
        "audio.low_latency" => "Audio faible latence",
        "audio.output" => "Sortie audio",
        "audio.pro" => "Audio professionnel",
        "biometrics.face" => "Reconnaissance faciale",
        "biometrics.fingerprint" => "Lecteur d'empreintes",
        "bluetooth" => "Bluetooth",
        "bluetooth_le" => "Bluetooth LE",
        "camera" => "Appareil photo",
        "camera.any" => "Caméra (toutes)",
        "camera.autofocus" => "Autofocus",
        "camera.capability.manual_post_processing" => "Caméra : post-traitement manuel",
        "camera.capability.manual_sensor" => "Caméra : capteur manuel",
        "camera.capability.raw" => "Caméra : RAW",
        "camera.flash" => "Flash",
        "camera.front" => "Caméra avant",
        "camera.level.full" => "Caméra : niveau complet",
        "consumerir" => "Infrarouge (télécommande)",
        "faketouch" => "Tactile simulé",
        "felica" => "FeliCa (NFC Japon)",
        "fingerprint" => "Lecteur d'empreintes",
        "location" => "Localisation",
        "location.gps" => "GPS",
        "location.network" => "Localisation par réseau",
        "microphone" => "Microphone",
        "nfc" => "NFC",
        "nfc.any" => "NFC (toutes)",
        "nfc.ese" => "NFC eSE",
        "nfc.hce" => "NFC HCE",
        "nfc.hcef" => "NFC HCEF",
        "nfc.uicc" => "NFC UICC",
        "opengles.aep" => "OpenGL ES AEP",
        "ram.normal" => "RAM normale",
        "screen.landscape" => "Écran paysage",
        "screen.portrait" => "Écran portrait",
        "se.omapi.ese" => "OMAPI eSE",
        "se.omapi.uicc" => "OMAPI UICC",
        "security.model.compatible" => "Modèle de sécurité compatible",
        "sensor.accelerometer" => "Accéléromètre",
        "sensor.barometer" => "Baromètre",
        "sensor.compass" => "Boussole",
        "sensor.gyroscope" => "Gyroscope",
        "sensor.hifi_sensors" => "Capteurs haute précision",
        "sensor.light" => "Capteur de lumière",
        "sensor.proximity" => "Capteur de proximité",
        "sensor.stepcounter" => "Compteur de pas",
        "sensor.stepdetector" => "Détecteur de pas",
        "telephony" => "Téléphonie",
        "telephony.calling" => "Appels",
        "telephony.cdma" => "CDMA",
        "telephony.data" => "Données mobiles",
        "telephony.gsm" => "GSM",
        "telephony.ims" => "IMS (VoLTE / VoWiFi)",
        "telephony.messaging" => "SMS / MMS",
        "telephony.radio.access" => "Accès radio",
        "telephony.subscription" => "Abonnements SIM",
        "touchscreen" => "Écran tactile",
        "touchscreen.multitouch" => "Multi-touch",
        "touchscreen.multitouch.distinct" => "Multi-touch (points distincts)",
        "touchscreen.multitouch.jazzhand" => "Multi-touch (suivi des mains)",
        "usb.accessory" => "USB accessoire",
        "usb.host" => "USB hôte (OTG)",
        "vulkan.compute" => "Vulkan compute",
        "vulkan.level" => {
            return format!("Vulkan niveau {}", val.unwrap_or("?"));
        }
        "vulkan.version" => {
            let v = val.and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
            let major = v >> 22;
            let minor = (v >> 12) & 0x3ff;
            let patch = v & 0xfff;
            return format!("Vulkan {major}.{minor}.{patch}");
        }
        "wifi" => "Wi-Fi",
        "wifi.aware" => "Wi-Fi Aware",
        "wifi.direct" => "Wi-Fi Direct",
        "wifi.passpoint" => "Wi-Fi Passpoint",
        "wifi.rtt" => "Wi-Fi RTT",
        _ => return suffix.replace('.', " "),
    };
    label.to_string()
}

pub fn network_type_label(raw: &str) -> String {
    let first = raw
        .split(',')
        .map(|s| s.trim())
        .find(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))
        .unwrap_or("");
    match first {
        "NR" => "5G NR".to_string(),
        "LTE" => "4G LTE".to_string(),
        "LTE_CA" => "4G+ LTE".to_string(),
        "HSPA" | "HSPA+" | "HSDPA" | "HSUPA" | "UMTS" => "3G".to_string(),
        "EDGE" | "GPRS" | "GSM" => "2G".to_string(),
        "unknown" | "" => "Inconnu".to_string(),
        other => other.to_string(),
    }
}

pub fn first_token(raw: &str) -> String {
    raw.split(',')
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .to_string()
}

pub fn closure_card_ratio(w: u32, h: u32) -> String {
    fn gcd(mut a: u32, mut b: u32) -> u32 {
        while b != 0 {
            let t = a % b;
            a = b;
            b = t;
        }
        a
    }
    if w == 0 || h == 0 {
        return String::new();
    }
    let g = gcd(w.max(h), w.min(h));
    format!("{}:{}", w.max(h) / g, w.min(h) / g)
}

/// Formats a UTC epoch (seconds) as DD/MM/YYYY.
pub fn format_date_utc(secs: i64) -> String {
    if secs <= 0 {
        return String::new();
    }
    let days = secs.div_euclid(86400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{d:02}/{m:02}/{y:04}")
}

pub fn format_uptime(secs: u64) -> String {
    let d = secs / 86_400;
    let h = (secs % 86_400) / 3600;
    let m = (secs % 3600) / 60;
    if d > 0 {
        format!("{d} j {h} h {m} min")
    } else if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{m} min {} s", secs % 60)
    }
}
