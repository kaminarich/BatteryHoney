//! autocut-bin — automatic charging cut-off daemon for BatteryHoney 8.1+.
//!
//! Reversed from BatteryHoney 8.0's C++ autocut-bin and rewritten in Rust:
//! * Reads target percentage from /data/local/tmp/BatteryHoney/txt/autocut.txt (0 = off, 10..=100).
//! * Scans safe power_supply / charger / MTK sysfs control nodes, caches the
//!   first verified working node in working_path.txt, and verifies cut-off via
//!   battery/status ("Not charging" / "Discharging") or battery/current_now.
//! * Uses inotify + poll (no busy loops) and restores charging cleanly on SIGTERM/SIGINT.

use std::ffi::CString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::raw::{c_char, c_int, c_short, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::Duration;

#[cfg(target_os = "android")]
type NfdsT = u32;
#[cfg(not(target_os = "android"))]
type NfdsT = std::os::raw::c_ulong;

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: c_short,
    revents: c_short,
}

extern "C" {
    fn inotify_init1(flags: c_int) -> c_int;
    fn inotify_add_watch(fd: c_int, path: *const c_char, mask: u32) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
    fn close(fd: c_int) -> c_int;
    fn poll(fds: *mut PollFd, nfds: NfdsT, timeout: c_int) -> c_int;
    fn chmod(path: *const c_char, mode: u32) -> c_int;
    fn signal(signum: c_int, handler: extern "C" fn(c_int)) -> usize;
}

const IN_NONBLOCK: c_int = 0o4000;
const IN_CLOEXEC: c_int = 0o2000000;
const IN_MODIFY: u32 = 0x0000_0002;
const IN_CLOSE_WRITE: u32 = 0x0000_0008;
const IN_MOVED_TO: u32 = 0x0000_0080;
const POLLIN: c_short = 0x001;
const SIGINT: c_int = 2;
const SIGTERM: c_int = 15;

static RUNNING: AtomicBool = AtomicBool::new(true);

extern "C" fn on_signal(_sig: c_int) {
    RUNNING.store(false, Ordering::SeqCst);
}

macro_rules! log {
    ($($arg:tt)*) => {{
        let _ = writeln!(io::stdout().lock(), "[autocut] {}", format_args!($($arg)*));
    }};
}

const BASE_DIRS: [&str; 7] = [
    "/sys/class/power_supply/battery",
    "/sys/class/power_supply/main",
    "/sys/class/power_supply/usb",
    "/sys/class/power_supply/ac",
    "/sys/devices/platform/charger",
    "/sys/devices/platform/mtk-pmic",
    "/sys/devices/platform/11f01000.i2c/i2c-5/5-0034/11f01000.i2c:mt6375@34:mtk-gauge/power_supply/battery",
];

const NODE_NAMES: [&str; 13] = [
    "charging_enabled",
    "battery_charging_enabled",
    "input_suspend",
    "charge_disable",
    "charger_disable",
    "constant_charge_current_max",
    "step_charging_enabled",
    "mains_charge_core",
    "enable_charger",
    "tran_custom_disable_charger",
    "tran_telecom_disable_charger",
    "tran_aichg_disable_charger",
    "bypass_charger",
];

const MTK_CURRENT_CMD: &str = "/proc/mtk_battery_cmd/current_cmd";

fn read_trim(p: &Path) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

fn read_u32(p: &Path) -> u32 {
    read_trim(p).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0)
}

fn chmod_path(p: &Path, mode: u32) {
    if let Ok(c) = CString::new(p.as_os_str().as_bytes()) {
        unsafe { chmod(c.as_ptr(), mode) };
    }
}

fn write_node(path: &Path, value: &str, final_mode: u32) -> bool {
    if !path.exists() {
        return false;
    }
    chmod_path(path, 0o644);
    let ok = OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(path)
        .and_then(|mut f| f.write_all(value.as_bytes()))
        .is_ok();
    if ok {
        chmod_path(path, final_mode);
    }
    ok
}

fn unsafe_node(path: &str) -> bool {
    path.contains("battery/suspend")
        || path.contains("gauge")
        || path.contains("temp")
        || path.contains("status")
        || path.contains("current_now")
        || path.contains("voltage")
        || path.contains("current_avg")
        || path.contains("capacity")
}

fn inverted(path: &str) -> bool {
    path.contains("disable") || path.contains("suspend") || path.contains("bypass") || path.contains("tran_")
}

fn scan_charge_nodes() -> Vec<PathBuf> {
    let mut nodes = Vec::new();
    for base in BASE_DIRS {
        for name in NODE_NAMES {
            let full = format!("{base}/{name}");
            if !unsafe_node(&full) && Path::new(&full).exists() {
                nodes.push(PathBuf::from(full));
            }
        }
    }
    let mtk = Path::new(MTK_CURRENT_CMD);
    if mtk.exists() {
        nodes.push(mtk.to_path_buf());
    }
    nodes
}

fn write_single_node(path: &Path, enabled: bool) {
    let s = path.to_string_lossy();
    let mode = if enabled { 0o644 } else { 0o444 };
    if s == MTK_CURRENT_CMD {
        write_node(path, if enabled { "0 0\n" } else { "1 0\n" }, mode);
    } else if s.contains("constant_charge_current_max") {
        write_node(path, if enabled { "3000000\n" } else { "0\n" }, mode);
    } else {
        let val = if enabled ^ inverted(&s) { "1\n" } else { "0\n" };
        write_node(path, val, mode);
    }
}

fn set_charging(nodes: &[PathBuf], enabled: bool) {
    for n in nodes {
        write_single_node(n, enabled);
    }
}

fn charging_stopped(battery_dir: &Path) -> bool {
    if let Some(status) = read_trim(&battery_dir.join("status")) {
        if status == "Not charging" || status == "Discharging" {
            return true;
        }
    }
    let cur_path = battery_dir.join("current_now");
    if cur_path.exists() {
        if let Some(raw) = read_trim(&cur_path) {
            let trimmed = raw.strip_prefix('-').unwrap_or(&raw);
            if let Ok(v) = trimmed.parse::<i64>() {
                // On many Android kernels current_now is in uA (>150mA when actively charging)
                // or negative when discharging; match v8.0 check safely.
                return v < 50_000;
            }
        }
    }
    false
}

fn cut_charging(nodes: &[PathBuf], working_file: &Path, battery_dir: &Path, cut: &mut bool) {
    if let Some(cached) = read_trim(working_file) {
        if !cached.is_empty() && Path::new(&cached).exists() {
            let p = Path::new(&cached);
            write_single_node(p, false);
            sleep(Duration::from_secs(2));
            if charging_stopped(battery_dir) {
                *cut = true;
                log!("charging cut using cached node {cached}");
                return;
            }
            write_single_node(p, true);
            let _ = fs::remove_file(working_file);
        }
    }
    if charging_stopped(battery_dir) {
        *cut = true;
        return;
    }
    for node in nodes {
        write_single_node(node, false);
        sleep(Duration::from_secs(2));
        if charging_stopped(battery_dir) {
            let s = node.to_string_lossy();
            let _ = fs::write(working_file, format!("{s}\n"));
            chmod_path(working_file, 0o666);
            *cut = true;
            log!("charging cut verified on node {s}");
            return;
        }
        write_single_node(node, true);
    }
    set_charging(nodes, false);
    *cut = true;
    log!("applied fallback charging cut across {} node(s)", nodes.len());
}

fn restore_charging(nodes: &[PathBuf], working_file: &Path) {
    if let Some(cached) = read_trim(working_file) {
        if !cached.is_empty() {
            write_single_node(Path::new(&cached), true);
        }
    }
    set_charging(nodes, true);
    let _ = fs::remove_file(working_file);
    log!("charging restored");
}

struct Watcher {
    fd: c_int,
}

impl Watcher {
    fn new(dir: &Path) -> Option<Self> {
        let fd = unsafe { inotify_init1(IN_NONBLOCK | IN_CLOEXEC) };
        if fd < 0 {
            return None;
        }
        if let Ok(c) = CString::new(dir.as_os_str().as_bytes()) {
            let mask = IN_MODIFY | IN_CLOSE_WRITE | IN_MOVED_TO;
            if unsafe { inotify_add_watch(fd, c.as_ptr(), mask) } >= 0 {
                return Some(Watcher { fd });
            }
        }
        unsafe { close(fd) };
        None
    }

    fn wait(&self, timeout_ms: c_int) {
        let mut p = PollFd { fd: self.fd, events: POLLIN, revents: 0 };
        let r = unsafe { poll(&mut p, 1, timeout_ms) };
        if r > 0 && (p.revents & POLLIN) != 0 {
            let mut buf = [0u8; 4096];
            while unsafe { read(self.fd, buf.as_mut_ptr() as *mut c_void, buf.len()) } > 0 {}
            sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe { close(self.fd) };
    }
}

fn main() {
    unsafe {
        signal(SIGTERM, on_signal);
        signal(SIGINT, on_signal);
    }
    let txt_dir = std::env::var_os("BH_TXT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/data/local/tmp/BatteryHoney/txt"));
    let battery_dir = std::env::var_os("BH_BATTERY_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/sys/class/power_supply/battery"));

    let _ = fs::create_dir_all(&txt_dir);
    let config_file = txt_dir.join("autocut.txt");
    let working_file = txt_dir.join("working_path.txt");
    let capacity_file = battery_dir.join("capacity");

    let nodes = scan_charge_nodes();
    log!("autocut-bin {} starting ({} candidate charging nodes)", env!("CARGO_PKG_VERSION"), nodes.len());
    let watcher = Watcher::new(&txt_dir);
    let mut cut = false;

    while RUNNING.load(Ordering::SeqCst) {
        let target = read_u32(&config_file).min(100);
        let capacity = read_u32(&capacity_file);

        let wait_ms = if target == 0 {
            if cut {
                restore_charging(&nodes, &working_file);
                cut = false;
            }
            10_000
        } else if capacity >= target {
            if !cut {
                cut_charging(&nodes, &working_file, &battery_dir, &mut cut);
            }
            3_000
        } else {
            if capacity > 0 && cut {
                restore_charging(&nodes, &working_file);
                cut = false;
            }
            if cut { 3_000 } else { 10_000 }
        };

        if let Some(w) = &watcher {
            w.wait(wait_ms);
        } else {
            sleep(Duration::from_millis(wait_ms as u64));
        }
    }

    if cut {
        restore_charging(&nodes, &working_file);
    }
    log!("autocut-bin stopped cleanly");
}
