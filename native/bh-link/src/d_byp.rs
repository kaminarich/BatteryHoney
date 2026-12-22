use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::raw::c_int;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::Duration;

use crate::{
    check_periodic_gate, chmod_path, dyn_close, dyn_inotify_add_watch, dyn_inotify_init1, dyn_poll,
    dyn_read, dyn_signal, emit_code, read_auth_config, runtime_const, startup_gate, zs, PollFd,
    BIN_ID_BYPASS, EXIT_REGION_LOCKED, EXIT_SECURITY_REFUSED, IN_CLOEXEC, IN_CLOSE_WRITE,
    IN_MODIFY, IN_MOVED_TO, IN_NONBLOCK, POLLIN, SIGINT, SIGTERM,
};
use zeroize::Zeroize;

static RUNNING: AtomicBool = AtomicBool::new(true);

extern "C" fn on_signal(_sig: c_int) {
    RUNNING.store(false, Ordering::SeqCst);
}

#[derive(Clone, Copy)]
enum BypassValKind {
    OneZero,
    ZeroOne,
    MtkPair,
}

struct ActiveBypassNode {
    path: PathBuf,
    kind: BypassValKind,
}

fn write_node(path: &Path, value: &str, final_mode: u32) -> bool {
    if !path.exists() {
        return false;
    }
    chmod_path(path, runtime_const(0) as u32);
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

fn scan_nodes() -> Vec<ActiveBypassNode> {
    let primary = [
        (zs!("/sys/devices/platform/charger/bypass_charger"), BypassValKind::OneZero),
        (zs!("/proc/mtk_battery_cmd/current_cmd"), BypassValKind::MtkPair),
        (zs!("/sys/devices/platform/charger/tran_aichg_disable_charger"), BypassValKind::OneZero),
        (zs!("/sys/devices/platform/mt-battery/disable_charger"), BypassValKind::OneZero),
    ];
    let mut found = Vec::new();
    for (p, kind) in &primary {
        if Path::new(p.as_str()).exists() {
            found.push(ActiveBypassNode { path: PathBuf::from(p.as_str()), kind: *kind });
        }
    }
    if !found.is_empty() {
        return found;
    }
    let fallback = [
        (zs!("/sys/class/power_supply/battery/input_suspend"), BypassValKind::OneZero),
        (zs!("/sys/class/power_supply/main/input_suspend"), BypassValKind::OneZero),
        (zs!("/sys/class/power_supply/battery/charging_enabled"), BypassValKind::ZeroOne),
        (zs!("/sys/class/power_supply/battery/battery_charging_enabled"), BypassValKind::ZeroOne),
    ];
    for (p, kind) in &fallback {
        if Path::new(p.as_str()).exists() {
            found.push(ActiveBypassNode { path: PathBuf::from(p.as_str()), kind: *kind });
        }
    }
    found
}

fn apply_bypass(nodes: &[ActiveBypassNode], enabled: bool) {
    let mode = if enabled { runtime_const(1) } else { runtime_const(0) } as u32;
    for n in nodes {
        let val = match (n.kind, enabled) {
            (BypassValKind::OneZero, true) | (BypassValKind::ZeroOne, false) => zs!("1\n"),
            (BypassValKind::OneZero, false) | (BypassValKind::ZeroOne, true) => zs!("0\n"),
            (BypassValKind::MtkPair, true) => zs!("1 0\n"),
            (BypassValKind::MtkPair, false) => zs!("0 0\n"),
        };
        let _ = write_node(&n.path, val.as_str(), mode);
    }
    emit_code(0x40, if enabled { 1 } else { 0 });
}

struct Watcher {
    fd: c_int,
}

impl Watcher {
    fn new(dir: &Path) -> Option<Self> {
        let fd = dyn_inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
        if fd < 0 {
            return None;
        }
        let mask = IN_MODIFY | IN_CLOSE_WRITE | IN_MOVED_TO;
        if dyn_inotify_add_watch(fd, dir, mask) >= 0 {
            return Some(Watcher { fd });
        }
        dyn_close(fd);
        None
    }

    fn wait(&self, timeout_ms: c_int) {
        let mut p = PollFd { fd: self.fd, events: POLLIN, revents: 0 };
        let r = dyn_poll(&mut p, 1, timeout_ms);
        if r > 0 && (p.revents & POLLIN) != 0 {
            let mut buf = [0u8; 4096];
            while dyn_read(self.fd, &mut buf) > 0 {}
            sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        dyn_close(self.fd);
    }
}

pub fn run() {
    dyn_signal(SIGTERM, on_signal);
    dyn_signal(SIGINT, on_signal);

    let mut cfg_key = match startup_gate(BIN_ID_BYPASS) {
        Ok(k) => k,
        Err(rc) => {
            emit_code(0xF0, rc as u64);
            std::process::exit(if rc == 1 { EXIT_REGION_LOCKED } else { EXIT_SECURITY_REFUSED });
        }
    };

    let def_txt = zs!("/data/local/tmp/BatteryHoney/txt");
    #[cfg(feature = "test_harness")]
    let txt_dir = std::env::var_os("BH_TXT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(def_txt.as_str()));
    #[cfg(not(feature = "test_harness"))]
    let txt_dir = PathBuf::from(def_txt.as_str());

    let _ = fs::create_dir_all(&txt_dir);
    let n_cfg = zs!("bypass.txt");
    let config_file = txt_dir.join(n_cfg.as_str());

    let nodes = scan_nodes();
    emit_code(0x01, BIN_ID_BYPASS as u64);
    let watcher = Watcher::new(&txt_dir);
    let mut applied: Option<bool> = None;

    while RUNNING.load(Ordering::SeqCst) {
        let g = check_periodic_gate();
        if g != 0 {
            if applied == Some(true) {
                apply_bypass(&nodes, false);
            }
            cfg_key.zeroize();
            emit_code(0xF1, g as u64);
            std::process::exit(if g == 1 { EXIT_REGION_LOCKED } else { EXIT_SECURITY_REFUSED });
        }

        let v_on = zs!("on");
        let want = read_auth_config(&cfg_key, &config_file, n_cfg.as_str())
            .map(|s| s == v_on.as_str())
            .unwrap_or(false);

        if applied != Some(want) {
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
        apply_bypass(&nodes, false);
    }
    cfg_key.zeroize();
    crate::clear_pid(crate::BIN_ID_BYPASS);
    emit_code(0x0F, 0);
}
