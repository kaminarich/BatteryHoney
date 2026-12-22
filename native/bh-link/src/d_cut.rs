use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::raw::c_int;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::Duration;

use crate::{
    check_periodic_gate, chmod_path, classify_charge_path, decide_autocut, dyn_close,
    dyn_inotify_add_watch, dyn_inotify_init1, dyn_poll, dyn_read, dyn_signal, emit_code,
    is_current_stopped, read_auth_config, runtime_const, startup_gate, zs, PollFd,
    BIN_ID_AUTOCUT, EXIT_REGION_LOCKED, EXIT_SECURITY_REFUSED, IN_CLOEXEC, IN_CLOSE_WRITE,
    IN_MODIFY, IN_MOVED_TO, IN_NONBLOCK, POLLIN, SIGINT, SIGTERM,
};
use zeroize::Zeroize;

static RUNNING: AtomicBool = AtomicBool::new(true);

extern "C" fn on_signal(_sig: c_int) {
    RUNNING.store(false, Ordering::SeqCst);
}

fn read_trim(p: &Path) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

fn read_u32(p: &Path) -> u32 {
    read_trim(p).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0)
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

fn scan_charge_nodes() -> Vec<PathBuf> {
    let bases = [
        zs!("/sys/class/power_supply/battery"),
        zs!("/sys/class/power_supply/main"),
        zs!("/sys/class/power_supply/usb"),
        zs!("/sys/class/power_supply/ac"),
        zs!("/sys/devices/platform/charger"),
        zs!("/sys/devices/platform/mtk-pmic"),
        zs!("/sys/devices/platform/11f01000.i2c/i2c-5/5-0034/11f01000.i2c:mt6375@34:mtk-gauge/power_supply/battery"),
    ];
    let names = [
        zs!("charging_enabled"),
        zs!("battery_charging_enabled"),
        zs!("input_suspend"),
        zs!("charge_disable"),
        zs!("charger_disable"),
        zs!("constant_charge_current_max"),
        zs!("step_charging_enabled"),
        zs!("mains_charge_core"),
        zs!("enable_charger"),
        zs!("tran_custom_disable_charger"),
        zs!("tran_telecom_disable_charger"),
        zs!("tran_aichg_disable_charger"),
        zs!("bypass_charger"),
    ];
    let mut nodes = Vec::new();
    for base in &bases {
        for name in &names {
            let mut full = String::with_capacity(base.len() + 1 + name.len());
            full.push_str(base.as_str());
            full.push('/');
            full.push_str(name.as_str());
            let flags = classify_charge_path(&full);
            if (flags & 1) == 0 && Path::new(&full).exists() {
                nodes.push(PathBuf::from(full));
            }
        }
    }
    let mtk = zs!("/proc/mtk_battery_cmd/current_cmd");
    if Path::new(mtk.as_str()).exists() {
        nodes.push(PathBuf::from(mtk.as_str()));
    }
    nodes
}

fn write_single_node(path: &Path, enabled: bool) {
    let s = path.to_string_lossy();
    let mode = if enabled { runtime_const(0) } else { runtime_const(1) } as u32;
    let flags = classify_charge_path(&s);
    if (flags & 4) != 0 {
        let v = if enabled { zs!("0 0\n") } else { zs!("1 0\n") };
        write_node(path, v.as_str(), mode);
    } else if (flags & 8) != 0 {
        if enabled {
            let mut v = runtime_const(2).to_string();
            v.push('\n');
            write_node(path, &v, mode);
        } else {
            let v = zs!("0\n");
            write_node(path, v.as_str(), mode);
        }
    } else {
        let inv = (flags & 2) != 0;
        let v = if enabled ^ inv { zs!("1\n") } else { zs!("0\n") };
        write_node(path, v.as_str(), mode);
    }
}

fn set_charging(nodes: &[PathBuf], enabled: bool) {
    for n in nodes {
        write_single_node(n, enabled);
    }
}

fn charging_stopped(battery_dir: &Path) -> bool {
    let f_st = zs!("status");
    if let Some(status) = read_trim(&battery_dir.join(f_st.as_str())) {
        let s1 = zs!("Not charging");
        let s2 = zs!("Discharging");
        if status == s1.as_str() || status == s2.as_str() {
            return true;
        }
    }
    let f_cur = zs!("current_now");
    let cur_path = battery_dir.join(f_cur.as_str());
    if cur_path.exists() {
        if let Some(raw) = read_trim(&cur_path) {
            let trimmed = raw.strip_prefix('-').unwrap_or(&raw);
            if let Ok(v) = trimmed.parse::<i64>() {
                return is_current_stopped(v);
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
                emit_code(0x31, 1);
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
            let mut s = node.to_string_lossy().into_owned();
            s.push('\n');
            let _ = fs::write(working_file, s.as_bytes());
            chmod_path(working_file, runtime_const(0) as u32);
            *cut = true;
            emit_code(0x31, 2);
            return;
        }
        write_single_node(node, true);
    }
    set_charging(nodes, false);
    *cut = true;
    emit_code(0x31, nodes.len() as u64);
}

fn restore_charging(nodes: &[PathBuf], working_file: &Path) {
    if let Some(cached) = read_trim(working_file) {
        if !cached.is_empty() {
            write_single_node(Path::new(&cached), true);
        }
    }
    set_charging(nodes, true);
    let _ = fs::remove_file(working_file);
    emit_code(0x32, 0);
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

    let mut cfg_key = match startup_gate(BIN_ID_AUTOCUT) {
        Ok(k) => k,
        Err(rc) => {
            emit_code(0xF0, rc as u64);
            std::process::exit(if rc == 1 { EXIT_REGION_LOCKED } else { EXIT_SECURITY_REFUSED });
        }
    };

    let def_txt = zs!("/data/local/tmp/BatteryHoney/txt");
    let def_bat = zs!("/sys/class/power_supply/battery");
    #[cfg(feature = "test_harness")]
    let (txt_dir, battery_dir) = (
        std::env::var_os("BH_TXT_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(def_txt.as_str())),
        std::env::var_os("BH_BATTERY_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(def_bat.as_str())),
    );
    #[cfg(not(feature = "test_harness"))]
    let (txt_dir, battery_dir) = (PathBuf::from(def_txt.as_str()), PathBuf::from(def_bat.as_str()));

    let _ = fs::create_dir_all(&txt_dir);
    let n_cfg = zs!("autocut.txt");
    let n_work = zs!("working_path.txt");
    let n_cap = zs!("capacity");
    let config_file = txt_dir.join(n_cfg.as_str());
    let working_file = txt_dir.join(n_work.as_str());
    let capacity_file = battery_dir.join(n_cap.as_str());

    let nodes = scan_charge_nodes();
    emit_code(0x01, BIN_ID_AUTOCUT as u64);
    let watcher = Watcher::new(&txt_dir);
    let mut cut = false;

    while RUNNING.load(Ordering::SeqCst) {
        let g = check_periodic_gate();
        if g != 0 {
            if cut {
                restore_charging(&nodes, &working_file);
            }
            cfg_key.zeroize();
            emit_code(0xF1, g as u64);
            std::process::exit(if g == 1 { EXIT_REGION_LOCKED } else { EXIT_SECURITY_REFUSED });
        }

        let target = read_auth_config(&cfg_key, &config_file, n_cfg.as_str())
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0)
            .min(100);
        let capacity = read_u32(&capacity_file);

        let (action, wait_ms) = decide_autocut(target, capacity, cut);
        match action {
            1 => cut_charging(&nodes, &working_file, &battery_dir, &mut cut),
            2 => {
                restore_charging(&nodes, &working_file);
                cut = false;
            }
            _ => {}
        }

        if let Some(w) = &watcher {
            w.wait(wait_ms);
        } else {
            sleep(Duration::from_millis(wait_ms as u64));
        }
    }

    if cut {
        restore_charging(&nodes, &working_file);
    }
    cfg_key.zeroize();
    crate::clear_pid(crate::BIN_ID_AUTOCUT);
    emit_code(0x0F, 0);
}
