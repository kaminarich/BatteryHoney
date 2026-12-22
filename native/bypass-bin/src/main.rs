//! bypass-bin — charging bypass daemon for BatteryHoney 8.1+.
//!
//! Reversed from BatteryHoney 8.0's C++ bypass-bin and rewritten in Rust:
//! * Watches /data/local/tmp/BatteryHoney/txt/bypass.txt via inotify + poll.
//! * Supports dedicated MTK/Transsion bypass nodes (exact v8.0 list) plus safe
//!   standard Qualcomm/generic power_supply fallback nodes if no dedicated node exists.
//! * Cleanly restores charging (and 0644 permissions) when set to "off" or on SIGTERM/SIGINT.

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
        let _ = writeln!(io::stdout().lock(), "[bypass] {}", format_args!($($arg)*));
    }};
}

struct BypassNode {
    path: &'static str,
    enable: &'static str,
    disable: &'static str,
}

const PRIMARY_NODES: [BypassNode; 4] = [
    BypassNode { path: "/sys/devices/platform/charger/bypass_charger", enable: "1\n", disable: "0\n" },
    BypassNode { path: "/proc/mtk_battery_cmd/current_cmd", enable: "1 0\n", disable: "0 0\n" },
    BypassNode { path: "/sys/devices/platform/charger/tran_aichg_disable_charger", enable: "1\n", disable: "0\n" },
    BypassNode { path: "/sys/devices/platform/mt-battery/disable_charger", enable: "1\n", disable: "0\n" },
];

const FALLBACK_NODES: [BypassNode; 4] = [
    BypassNode { path: "/sys/class/power_supply/battery/input_suspend", enable: "1\n", disable: "0\n" },
    BypassNode { path: "/sys/class/power_supply/main/input_suspend", enable: "1\n", disable: "0\n" },
    BypassNode { path: "/sys/class/power_supply/battery/charging_enabled", enable: "0\n", disable: "1\n" },
    BypassNode { path: "/sys/class/power_supply/battery/battery_charging_enabled", enable: "0\n", disable: "1\n" },
];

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

fn scan_nodes() -> Vec<&'static BypassNode> {
    let found: Vec<&'static BypassNode> = PRIMARY_NODES.iter().filter(|n| Path::new(n.path).exists()).collect();
    if !found.is_empty() {
        return found;
    }
    FALLBACK_NODES.iter().filter(|n| Path::new(n.path).exists()).collect()
}

fn apply_bypass(nodes: &[&BypassNode], enabled: bool) {
    let mode = if enabled { 0o444 } else { 0o644 };
    for n in nodes {
        let val = if enabled { n.enable } else { n.disable };
        let ok = write_node(Path::new(n.path), val, mode);
        log!("{} -> {} ({})", n.path, val.trim(), if ok { "ok" } else { "failed" });
    }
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
    let _ = fs::create_dir_all(&txt_dir);
    let config_file = txt_dir.join("bypass.txt");

    let nodes = scan_nodes();
    log!("bypass-bin {} starting ({} bypass node(s) found)", env!("CARGO_PKG_VERSION"), nodes.len());
    let watcher = Watcher::new(&txt_dir);

    let mut applied: Option<bool> = None;

    while RUNNING.load(Ordering::SeqCst) {
        let want = fs::read_to_string(&config_file)
            .map(|s| s.trim() == "on")
            .unwrap_or(false);

        if applied != Some(want) {
            log!("bypass state -> {}", if want { "on" } else { "off" });
            apply_bypass(&nodes, want);
            applied = Some(want);
        }

        if let Some(w) = &watcher {
            w.wait(5_000);
        } else {
            sleep(Duration::from_secs(5));
        }
    }

    if applied == Some(true) {
        log!("termination signal — disabling bypass before exit");
        apply_bypass(&nodes, false);
    }
}
