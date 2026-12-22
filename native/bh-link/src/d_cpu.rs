use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::raw::c_int;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::{
    check_periodic_gate, chmod_path, choose_limit, clamp_percent, classify_role, decide_cpu_mode,
    dyn_close, dyn_inotify_add_watch, dyn_inotify_init1, dyn_poll, dyn_read, dyn_signal,
    emit_code, geteuid, judge_verify, read_auth_config, runtime_const, startup_gate, write_order,
    zs, PollFd, BIN_ID_CPU, EXIT_REGION_LOCKED, EXIT_SECURITY_REFUSED, IN_CLOEXEC,
    IN_CLOSE_WRITE, IN_CREATE, IN_DELETE, IN_MODIFY, IN_MOVED_TO, IN_NONBLOCK, POLLERR, POLLHUP,
    POLLIN, POLLNVAL, SIGINT, SIGTERM,
};
use zeroize::Zeroize;

static TERMINATE: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_sig: c_int) {
    TERMINATE.store(true, Ordering::SeqCst);
}

struct Config {
    cpu_root: PathBuf,
    mode_file: PathBuf,
    power_file: PathBuf,
    powersave_file: PathBuf,
    backlight_override: Option<PathBuf>,
    guard_interval: Duration,
    idle_interval: Duration,
    screen_poll_interval: Duration,
    sys_tweaks: bool,
    cfg_key: [u8; 32],
}

impl Drop for Config {
    fn drop(&mut self) {
        self.cfg_key.zeroize();
    }
}

#[cfg(feature = "test_harness")]
fn env_path(key: &str, default: &str) -> PathBuf {
    std::env::var_os(key).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(default))
}

#[cfg(feature = "test_harness")]
fn env_secs(key: &str, default: u64) -> Duration {
    let secs = std::env::var(key).ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(default);
    Duration::from_secs(secs.max(1))
}

impl Config {
    fn build(cfg_key: [u8; 32]) -> Self {
        let def_cpu = zs!("/sys/devices/system/cpu");
        let def_txt = zs!("/data/local/tmp/BatteryHoney/txt");
        let f_mode = zs!("mode.txt");
        let f_power = zs!("power.txt");
        let f_psave = zs!("powersave.txt");

        #[cfg(feature = "test_harness")]
        let (cpu_root, mode_file, power_file, powersave_file, backlight_override, guard_interval, idle_interval, screen_poll_interval, sys_tweaks) = {
            let custom_cpu = std::env::var_os("BH_CPU_ROOT").is_some();
            let raw_cpu = env_path("BH_CPU_ROOT", def_cpu.as_str());
            let cpu_root = fs::canonicalize(&raw_cpu).unwrap_or(raw_cpu);
            let txt_dir = env_path("BH_TXT_DIR", def_txt.as_str());
            let mode_dir = std::env::var_os("BH_CORTEX_DIR").map(PathBuf::from).unwrap_or_else(|| txt_dir.clone());
            let power_dir = std::env::var_os("BH_TMP_DIR").map(PathBuf::from).unwrap_or_else(|| txt_dir.clone());
            let no_tweaks = custom_cpu || std::env::var("BH_NO_SYS_TWEAKS").ok().as_deref() == Some("1");
            (
                cpu_root,
                mode_dir.join(f_mode.as_str()),
                power_dir.join(f_power.as_str()),
                txt_dir.join(f_psave.as_str()),
                std::env::var_os("BH_BACKLIGHT").map(PathBuf::from),
                env_secs("BH_GUARD_INTERVAL_SECS", runtime_const(4)),
                env_secs("BH_IDLE_INTERVAL_SECS", runtime_const(5)),
                env_secs("BH_SCREEN_POLL_SECS", 10),
                !no_tweaks,
            )
        };

        #[cfg(not(feature = "test_harness"))]
        let (cpu_root, mode_file, power_file, powersave_file, backlight_override, guard_interval, idle_interval, screen_poll_interval, sys_tweaks) = {
            let raw_cpu = PathBuf::from(def_cpu.as_str());
            let cpu_root = fs::canonicalize(&raw_cpu).unwrap_or(raw_cpu);
            let txt_dir = PathBuf::from(def_txt.as_str());
            (
                cpu_root,
                txt_dir.join(f_mode.as_str()),
                txt_dir.join(f_power.as_str()),
                txt_dir.join(f_psave.as_str()),
                None,
                Duration::from_secs(runtime_const(4).max(1)),
                Duration::from_secs(runtime_const(5).max(1)),
                Duration::from_secs(10),
                true,
            )
        };

        Config {
            cpu_root,
            mode_file,
            power_file,
            powersave_file,
            backlight_override,
            guard_interval,
            idle_interval,
            screen_poll_interval,
            sys_tweaks,
            cfg_key,
        }
    }
}

fn read_trim(p: &Path) -> io::Result<String> {
    Ok(fs::read_to_string(p)?.trim().to_string())
}

fn read_u64(p: &Path) -> Option<u64> {
    read_trim(p).ok()?.parse().ok()
}

fn parse_cpu_list(s: &str) -> BTreeSet<u32> {
    let mut set = BTreeSet::new();
    for part in s.split(|c: char| c == ',' || c.is_whitespace()) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((a, b)) = part.split_once('-') {
            if let (Ok(a), Ok(b)) = (a.trim().parse::<u32>(), b.trim().parse::<u32>()) {
                if a <= b && b - a < 4096 {
                    set.extend(a..=b);
                }
            }
        } else if let Ok(c) = part.parse::<u32>() {
            set.insert(c);
        }
    }
    set
}

fn read_cpu_list(p: &Path) -> BTreeSet<u32> {
    read_trim(p).map(|s| parse_cpu_list(&s)).unwrap_or_default()
}

fn numbered_entries(dir: &Path, prefix: &str) -> Vec<(u32, PathBuf)> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            if let Some(num) = name.strip_prefix(prefix) {
                if !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()) {
                    if let Ok(n) = num.parse::<u32>() {
                        out.push((n, e.path()));
                    }
                }
            }
        }
    }
    out.sort();
    out
}

fn run_cmd_quiet(program: &str, args: &[&str]) {
    let _ = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

struct Cluster {
    index: usize,
    _role: u8,
    policy_id: Option<u32>,
    cores: Vec<u32>,
    policy_dir: Option<PathBuf>,
    hw_min: u64,
    hw_max: u64,
    steps: Vec<u64>,
}

struct HwInfo {
    min: u64,
    max: u64,
    steps: Vec<u64>,
}

fn read_hw(dir: &Path) -> Option<HwInfo> {
    let f_min = zs!("cpuinfo_min_freq");
    let f_max = zs!("cpuinfo_max_freq");
    let f_steps = zs!("scaling_available_frequencies");
    let min = read_u64(&dir.join(f_min.as_str()))?;
    let max = read_u64(&dir.join(f_max.as_str()))?;
    if max == 0 || min > max {
        return None;
    }
    let mut steps: Vec<u64> = read_trim(&dir.join(f_steps.as_str()))
        .map(|s| s.split_whitespace().filter_map(|t| t.parse::<u64>().ok()).collect())
        .unwrap_or_default();
    steps.retain(|&f| f >= min && f <= max);
    steps.sort_unstable();
    steps.dedup();
    Some(HwInfo { min, max, steps })
}

struct Detected {
    clusters: Vec<Cluster>,
    sig_hash: u64,
}

fn detect(root: &Path) -> Detected {
    struct Raw {
        cores: BTreeSet<u32>,
        policy_id: Option<u32>,
        policy: Option<PathBuf>,
        info: PathBuf,
        guessed: bool,
    }
    let mut covered: BTreeSet<u32> = BTreeSet::new();
    let mut raws: Vec<Raw> = Vec::new();

    let d_cpufreq = zs!("cpufreq");
    let p_policy = zs!("policy");
    let f_rel = zs!("related_cpus");
    let f_aff = zs!("affected_cpus");
    let p_cpu = zs!("cpu");

    // 1) Prefer cpufreq/policy*
    for (n, dir) in numbered_entries(&root.join(d_cpufreq.as_str()), p_policy.as_str()) {
        let mut cores = read_cpu_list(&dir.join(f_rel.as_str()));
        cores.extend(read_cpu_list(&dir.join(f_aff.as_str())));
        if cores.is_empty() {
            cores.insert(n);
        }
        cores.retain(|c| !covered.contains(c));
        if cores.is_empty() {
            continue;
        }
        covered.extend(cores.iter().copied());
        raws.push(Raw {
            cores,
            policy_id: Some(n),
            policy: Some(dir.clone()),
            info: dir,
            guessed: false,
        });
    }

    // 2) Fallback: per-core cpu*/cpufreq not covered by policy*
    for (n, cpudir) in numbered_entries(root, p_cpu.as_str()) {
        if covered.contains(&n) {
            continue;
        }
        let fdir = cpudir.join(d_cpufreq.as_str());
        if !fdir.is_dir() {
            continue;
        }
        let mut cores = read_cpu_list(&fdir.join(f_rel.as_str()));
        cores.extend(read_cpu_list(&fdir.join(f_aff.as_str())));
        let guessed = cores.is_empty();
        cores.insert(n);
        cores.retain(|c| !covered.contains(c));
        covered.extend(cores.iter().copied());
        raws.push(Raw { cores, policy_id: None, policy: None, info: fdir, guessed });
    }

    // 3) Read hardware bounds and group unmapped cores by cluster_id + frequency table
    let mut built: Vec<(Option<Vec<u64>>, Cluster)> = Vec::new();
    let d_topo = zs!("topology");
    let f_cid = zs!("cluster_id");
    for r in raws {
        let Some(hw) = read_hw(&r.info) else {
            continue;
        };
        let key = if r.guessed {
            let first = *r.cores.iter().next().unwrap_or(&0);
            let mut cdir = String::from(p_cpu.as_str());
            cdir.push_str(&first.to_string());
            let cid = read_trim(&root.join(cdir).join(d_topo.as_str()).join(f_cid.as_str()))
                .ok()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(u64::MAX);
            let mut k = Vec::with_capacity(3 + hw.steps.len());
            k.push(cid);
            k.push(hw.min);
            k.push(hw.max);
            k.extend_from_slice(&hw.steps);
            Some(k)
        } else {
            None
        };
        if let Some(k) = &key {
            if let Some((_, c)) = built.iter_mut().find(|(bk, _)| bk.as_ref() == Some(k)) {
                c.cores.extend(r.cores.iter().copied());
                c.cores.sort_unstable();
                continue;
            }
        }
        built.push((
            key,
            Cluster {
                index: 0,
                _role: 0,
                policy_id: r.policy_id,
                cores: r.cores.into_iter().collect(),
                policy_dir: r.policy,
                hw_min: hw.min,
                hw_max: hw.max,
                steps: hw.steps,
            },
        ));
    }
    let mut clusters: Vec<Cluster> = built.into_iter().map(|(_, c)| c).collect();

    // 4) Sort by max frequency and classify roles via LLVM-obfuscated bh-core
    clusters.sort_by_key(|c| (c.hw_max, c.cores.first().copied().unwrap_or(0)));
    let mut levels: Vec<u64> = clusters.iter().map(|c| c.hw_max).collect();
    levels.dedup();
    let lowest = levels.first().copied().unwrap_or(0);
    let highest = levels.last().copied().unwrap_or(0);
    let tiers = levels.len();
    let mut sig: u64 = 0xCBF2_9CE4_8422_2325;
    for (i, c) in clusters.iter_mut().enumerate() {
        c.index = i;
        c._role = classify_role(c.hw_max, lowest, highest, tiers);
        sig = (sig ^ c.hw_min ^ c.hw_max ^ (c.cores.len() as u64)).wrapping_mul(0x100000001B3);
        for &core in &c.cores {
            sig = (sig ^ (core as u64)).wrapping_mul(0x100000001B3);
        }
    }

    Detected { clusters, sig_hash: sig }
}

fn control_dirs(c: &Cluster, root: &Path, online: Option<&BTreeSet<u32>>) -> Vec<PathBuf> {
    let is_online = |core: &u32| online.map_or(true, |s| s.contains(core));
    if !c.cores.iter().any(is_online) {
        return Vec::new();
    }
    let f_smax = zs!("scaling_max_freq");
    if let Some(p) = &c.policy_dir {
        if p.join(f_smax.as_str()).exists() {
            return vec![fs::canonicalize(p).unwrap_or_else(|_| p.clone())];
        }
    }
    let p_cpu = zs!("cpu");
    let d_cpufreq = zs!("cpufreq");
    let mut seen = BTreeSet::new();
    c.cores
        .iter()
        .filter(|core| is_online(core))
        .map(|core| {
            let mut n = String::from(p_cpu.as_str());
            n.push_str(&core.to_string());
            root.join(n).join(d_cpufreq.as_str())
        })
        .filter(|d| d.join(f_smax.as_str()).exists())
        .map(|d| fs::canonicalize(&d).unwrap_or(d))
        .filter(|d| seen.insert(d.clone()))
        .collect()
}

fn knob_file(knob: u8) -> crate::ZeroStr {
    if knob == 0 {
        zs!("scaling_min_freq")
    } else {
        zs!("scaling_max_freq")
    }
}

enum WriteErr {
    PermissionDenied,
    Missing,
    Other,
}

fn write_raw(path: &Path, content: &str) -> io::Result<()> {
    match OpenOptions::new().write(true).truncate(true).open(path) {
        Ok(mut f) => f.write_all(content.as_bytes()),
        Err(e) if e.kind() == ErrorKind::PermissionDenied && geteuid() == 0 => {
            chmod_path(path, runtime_const(0) as u32);
            let mut f = OpenOptions::new().write(true).truncate(true).open(path)?;
            f.write_all(content.as_bytes())
        }
        Err(e) => Err(e),
    }
}

fn write_value(path: &Path, v: u64) -> io::Result<()> {
    let mut buf = v.to_string();
    buf.push('\n');
    write_raw(path, &buf)
}

fn write_verified(
    dir: &Path,
    knob: u8,
    wanted: u64,
    hw_min: u64,
    hw_max: u64,
    allow_kernel_snap: bool,
) -> Result<(), WriteErr> {
    let kf = knob_file(knob);
    let path = dir.join(kf.as_str());
    let f_min = zs!("scaling_min_freq");
    let f_max = zs!("scaling_max_freq");
    let mut ok_flag = false;

    for attempt in 0..3u32 {
        if attempt > 0 {
            sleep(Duration::from_millis(30));
        }
        match write_value(&path, wanted) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::PermissionDenied => return Err(WriteErr::PermissionDenied),
            Err(e) if e.kind() == ErrorKind::NotFound => return Err(WriteErr::Missing),
            Err(_) => continue,
        }
        let rmin = read_u64(&dir.join(f_min.as_str()));
        let rmax = read_u64(&dir.join(f_max.as_str()));
        match (knob, rmin, rmax) {
            (0, Some(mn), Some(mx)) if mn == wanted && mn <= mx => return Ok(()),
            (1, Some(mn), Some(mx)) if mx == wanted && mn <= mx => return Ok(()),
            (1, Some(mn), Some(mx)) if allow_kernel_snap && mn <= mx && mx >= hw_min && mx <= hw_max => {
                if mx == hw_max && wanted < hw_max && attempt == 0 {
                    continue;
                }
                return Ok(());
            }
            (_, Some(_), Some(_)) => {
                ok_flag = true;
            }
            _ => {}
        }
    }
    if ok_flag { Ok(()) } else { Err(WriteErr::Other) }
}

fn apply_mtk_hints(c: &Cluster, min_khz: u64, max_khz: u64, restoring: bool) {
    let p_dbg = zs!("/proc/cpudvfs/cpufreq_debug");
    let dbg = Path::new(p_dbg.as_str());
    if dbg.exists() {
        if let Some(pid) = c.policy_id {
            let line = format!("{pid} {min_khz} {max_khz}\n");
            let _ = write_raw(dbg, &line);
        }
    }
    let p_min = zs!("/proc/ppm/policy/hard_userlimit_min_cpu_freq");
    let p_max = zs!("/proc/ppm/policy/hard_userlimit_max_cpu_freq");
    let ppm_min = Path::new(p_min.as_str());
    let ppm_max = Path::new(p_max.as_str());
    if ppm_min.exists() && ppm_max.exists() {
        let s_min = format!("{} {min_khz}\n", c.index);
        let s_max = format!("{} {max_khz}\n", c.index);
        if restoring {
            let _ = write_raw(ppm_max, &s_max);
            let _ = write_raw(ppm_min, &s_min);
        } else {
            let _ = write_raw(ppm_min, &s_min);
            let _ = write_raw(ppm_max, &s_max);
        }
    }
}

fn discover_backlight(cfg: &Config) -> Option<PathBuf> {
    if let Some(p) = &cfg.backlight_override {
        return Some(p.clone());
    }
    let c0 = zs!("/sys/devices/platform/soc/5e00000.qcom,mdss_mdp/backlight/panel0-backlight/brightness");
    if Path::new(c0.as_str()).exists() {
        return Some(PathBuf::from(c0.as_str()));
    }
    let c1 = zs!("/sys/class/leds/lcd-backlight/brightness");
    if Path::new(c1.as_str()).exists() {
        return Some(PathBuf::from(c1.as_str()));
    }
    let c2 = zs!("/sys/class/backlight/panel0-backlight/brightness");
    if Path::new(c2.as_str()).exists() {
        return Some(PathBuf::from(c2.as_str()));
    }
    let bl_dir = zs!("/sys/class/backlight");
    let f_br = zs!("brightness");
    let mut found: Vec<PathBuf> = fs::read_dir(bl_dir.as_str())
        .map(|rd| rd.flatten().map(|e| e.path().join(f_br.as_str())).filter(|p| p.exists()).collect())
        .unwrap_or_default();
    found.sort();
    found.into_iter().next()
}

fn read_screen_on(backlight: Option<&Path>) -> Option<bool> {
    if let Some(v) = backlight.and_then(read_u64) {
        return Some(v > 0);
    }
    let p_cmd = zs!("cmd");
    let a0 = zs!("deviceidle");
    let a1 = zs!("get");
    let a2 = zs!("screen");
    let out = Command::new(p_cmd.as_str())
        .args([a0.as_str(), a1.as_str(), a2.as_str()])
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let t = s.trim();
    let v_true = zs!("true");
    let v_false = zs!("false");
    if t == v_true.as_str() {
        Some(true)
    } else if t == v_false.as_str() {
        Some(false)
    } else {
        None
    }
}

fn read_auth_percent(cfg: &Config, path: &Path, name: &str) -> u32 {
    let Some(val) = read_auth_config(&cfg.cfg_key, path, name) else {
        return 100;
    };
    match val.trim_end_matches('%').trim().parse::<i64>() {
        Ok(v) => clamp_percent(v),
        Err(_) => 100,
    }
}

struct Inotify {
    fd: c_int,
}

impl Inotify {
    fn new() -> Option<Self> {
        let fd = dyn_inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
        if fd < 0 { None } else { Some(Inotify { fd }) }
    }

    fn add(&self, p: &Path, mask: u32) -> bool {
        dyn_inotify_add_watch(self.fd, p, mask) >= 0
    }

    fn drain(&self) {
        let mut buf = [0u8; 4096];
        loop {
            let n = dyn_read(self.fd, &mut buf);
            if n > 0 {
                continue;
            }
            if n < 0 && io::Error::last_os_error().kind() == ErrorKind::Interrupted {
                continue;
            }
            break;
        }
    }

    fn wait(&self, timeout_ms: c_int) -> Result<bool, ErrorKind> {
        let mut p = PollFd { fd: self.fd, events: POLLIN, revents: 0 };
        let r = dyn_poll(&mut p, 1, timeout_ms);
        if r < 0 {
            return Err(io::Error::last_os_error().kind());
        }
        if r == 0 {
            return Ok(false);
        }
        if p.revents & (POLLERR | POLLHUP | POLLNVAL) != 0 {
            return Err(ErrorKind::Other);
        }
        Ok(p.revents & POLLIN != 0)
    }
}

impl Drop for Inotify {
    fn drop(&mut self) {
        dyn_close(self.fd);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Desired {
    Unlimited,
    Limited { pct: u32, idle: bool },
}

struct State {
    cfg: Config,
    backlight: Option<PathBuf>,
    screen_watched: bool,
    default_swappiness: u64,
    idle_tweaks_active: bool,
    clusters: Vec<Cluster>,
    topo_sig: u64,
    online_raw: Option<String>,
    online: Option<BTreeSet<u32>>,
    applied: Option<Desired>,
    applied_ok: bool,
    limits: Vec<u64>,
}

impl State {
    fn new(cfg: Config) -> Self {
        let backlight = discover_backlight(&cfg);
        let default_swappiness = if cfg.sys_tweaks {
            let p_swap = zs!("/proc/sys/vm/swappiness");
            read_u64(Path::new(p_swap.as_str())).unwrap_or(100)
        } else {
            100
        };
        State {
            cfg,
            backlight,
            screen_watched: false,
            default_swappiness,
            idle_tweaks_active: false,
            clusters: Vec::new(),
            topo_sig: 0,
            online_raw: None,
            online: None,
            applied: None,
            applied_ok: false,
            limits: Vec::new(),
        }
    }

    fn refresh_online(&mut self) {
        let f_on = zs!("online");
        self.online_raw = read_trim(&self.cfg.cpu_root.join(f_on.as_str())).ok();
        self.online = self.online_raw.as_deref().map(parse_cpu_list).filter(|s| !s.is_empty());
    }

    fn redetect(&mut self) {
        self.refresh_online();
        let d = detect(&self.cfg.cpu_root);
        if d.sig_hash != self.topo_sig {
            self.topo_sig = d.sig_hash;
            emit_code(0x10, d.clusters.len() as u64);
        }
        self.clusters = d.clusters;
    }

    fn desired(&mut self) -> Desired {
        let screen = read_screen_on(self.backlight.as_deref());
        let n_mode = zs!("mode.txt");
        let v_on = zs!("on");
        let mode_on = read_auth_config(&self.cfg.cfg_key, &self.cfg.mode_file, n_mode.as_str())
            .map(|s| s == v_on.as_str())
            .unwrap_or(false);
        let n_power = zs!("power.txt");
        let standby_pct = read_auth_percent(&self.cfg, &self.cfg.power_file, n_power.as_str());
        let has_screen_on = self.cfg.powersave_file.exists();
        let screen_on_pct = if has_screen_on {
            let n_psave = zs!("powersave.txt");
            read_auth_percent(&self.cfg, &self.cfg.powersave_file, n_psave.as_str())
        } else {
            100
        };
        let (kind, pct) = decide_cpu_mode(mode_on, screen, standby_pct, screen_on_pct, has_screen_on);
        match kind {
            1 => Desired::Limited { pct, idle: true },
            2 => Desired::Limited { pct, idle: false },
            _ => Desired::Unlimited,
        }
    }

    fn sync_sys_tweaks(&mut self, idle: bool) {
        if !self.cfg.sys_tweaks {
            return;
        }
        let p_swap = zs!("/proc/sys/vm/swappiness");
        let p_cmd = zs!("cmd");
        let a_di = zs!("deviceidle");
        if idle && !self.idle_tweaks_active {
            let _ = write_value(Path::new(p_swap.as_str()), runtime_const(3));
            let a_fi = zs!("force-inactive");
            let a_fl = zs!("force-idle");
            run_cmd_quiet(p_cmd.as_str(), &[a_di.as_str(), a_fi.as_str()]);
            run_cmd_quiet(p_cmd.as_str(), &[a_di.as_str(), a_fl.as_str()]);
            self.idle_tweaks_active = true;
        } else if !idle && self.idle_tweaks_active {
            let _ = write_value(Path::new(p_swap.as_str()), self.default_swappiness);
            let a_uf = zs!("unforce");
            run_cmd_quiet(p_cmd.as_str(), &[a_di.as_str(), a_uf.as_str()]);
            self.idle_tweaks_active = false;
        }
    }

    fn evaluate(&mut self, is_tick: bool, force: bool) {
        if self.clusters.is_empty() {
            return;
        }
        let d = self.desired();
        if force || self.applied != Some(d) || (is_tick && !self.applied_ok) {
            self.apply(d);
        } else if is_tick {
            self.guard(d);
        }
    }

    fn apply(&mut self, d: Desired) {
        let restoring = matches!(d, Desired::Unlimited);
        let idle = matches!(d, Desired::Limited { idle: true, .. });
        let pct = match d {
            Desired::Unlimited => 100,
            Desired::Limited { pct, .. } => pct,
        };
        self.sync_sys_tweaks(idle);

        let mut all_ok = true;
        let mut perm_denied = false;
        let mut limits = Vec::with_capacity(self.clusters.len());
        let f_min = zs!("scaling_min_freq");
        let f_max = zs!("scaling_max_freq");

        for c in &self.clusters {
            let (_target, chosen) = if restoring {
                (c.hw_max, c.hw_max)
            } else {
                choose_limit(c.hw_min, c.hw_max, &c.steps, pct)
            };
            let allow_snap = !restoring && pct < 100 && c.steps.is_empty();
            if self.cfg.sys_tweaks {
                apply_mtk_hints(c, c.hw_min, chosen, restoring);
            }
            let dirs = control_dirs(c, &self.cfg.cpu_root, self.online.as_ref());
            if dirs.is_empty() {
                limits.push(chosen);
                continue;
            }
            let seq = write_order(restoring, pct, c.hw_min, c.hw_max, chosen);
            let mut active_limit = chosen;
            for dir in &dirs {
                for (knob, v) in seq {
                    let snap_this = allow_snap && knob == 1;
                    match write_verified(dir, knob, v, c.hw_min, c.hw_max, snap_this) {
                        Ok(()) => {}
                        Err(WriteErr::PermissionDenied) => {
                            perm_denied = true;
                            all_ok = false;
                        }
                        Err(WriteErr::Missing) => {}
                        Err(WriteErr::Other) => {
                            all_ok = false;
                        }
                    }
                }
                let rmin = read_u64(&dir.join(f_min.as_str()));
                let rmax = read_u64(&dir.join(f_max.as_str()));
                if allow_snap {
                    if let Some(mx) = rmax {
                        if mx >= c.hw_min && mx <= c.hw_max {
                            active_limit = mx;
                        }
                    }
                }
                let verdict = judge_verify(rmin, rmax, c.hw_min, chosen, c.hw_max, allow_snap, restoring);
                if verdict >= 3 {
                    all_ok = false;
                }
            }
            limits.push(active_limit);
        }
        if perm_denied {
            emit_code(0xE1, 1);
        }
        emit_code(0x20, ((pct as u64) << 8) | (if all_ok { 0 } else { 1 }));
        self.applied = Some(d);
        self.applied_ok = all_ok;
        self.limits = limits;
    }

    fn guard(&mut self, d: Desired) {
        if !matches!(d, Desired::Limited { pct, .. } if pct < 100) {
            return;
        }
        let f_max = zs!("scaling_max_freq");
        let mut drift = false;
        for (c, &lim) in self.clusters.iter().zip(self.limits.iter()) {
            for dir in control_dirs(c, &self.cfg.cpu_root, self.online.as_ref()) {
                if let Some(mx) = read_u64(&dir.join(f_max.as_str())) {
                    if mx > lim {
                        drift = true;
                    }
                }
            }
        }
        if drift {
            emit_code(0x21, 1);
            self.apply(d);
        }
    }

    fn tick(&mut self) {
        let f_on = zs!("online");
        let raw = read_trim(&self.cfg.cpu_root.join(f_on.as_str())).ok();
        if raw != self.online_raw {
            self.redetect();
            self.evaluate(false, true);
            return;
        }
        if self.clusters.is_empty() {
            self.redetect();
            self.evaluate(false, true);
            return;
        }
        self.evaluate(true, false);
    }

    fn tick_interval(&self) -> Duration {
        let base = if matches!(self.applied, Some(Desired::Limited { pct, .. }) if pct < 100) {
            self.cfg.guard_interval
        } else {
            self.cfg.idle_interval
        };
        if self.screen_watched { base } else { base.min(self.cfg.screen_poll_interval) }
    }

    fn restore_all(&mut self) {
        if !self.clusters.is_empty() {
            self.apply(Desired::Unlimited);
        } else {
            self.sync_sys_tweaks(false);
        }
    }
}

fn setup_watches(st: &mut State) -> Option<Inotify> {
    for f in [&st.cfg.mode_file, &st.cfg.power_file, &st.cfg.powersave_file] {
        if let Some(parent) = f.parent() {
            let _ = fs::create_dir_all(parent);
        }
    }
    let ino = Inotify::new()?;
    let dir_mask = IN_CLOSE_WRITE | IN_MOVED_TO | IN_CREATE | IN_DELETE | IN_MODIFY;
    let mut dirs: Vec<PathBuf> = [&st.cfg.mode_file, &st.cfg.power_file, &st.cfg.powersave_file]
        .iter()
        .filter_map(|f| f.parent().map(Path::to_path_buf))
        .collect();
    dirs.sort();
    dirs.dedup();
    let mut any = false;
    for d in &dirs {
        if ino.add(d, dir_mask) {
            any = true;
        }
    }
    st.screen_watched = false;
    if let Some(b) = &st.backlight {
        if ino.add(b, IN_MODIFY) {
            any = true;
            st.screen_watched = true;
        }
    }
    if any { Some(ino) } else { None }
}

pub fn run() {
    dyn_signal(SIGTERM, on_signal);
    dyn_signal(SIGINT, on_signal);

    let cfg_key = match startup_gate(BIN_ID_CPU) {
        Ok(k) => k,
        Err(rc) => {
            emit_code(0xF0, rc as u64);
            std::process::exit(if rc == 1 { EXIT_REGION_LOCKED } else { EXIT_SECURITY_REFUSED });
        }
    };

    let cfg = Config::build(cfg_key);
    emit_code(0x01, BIN_ID_CPU as u64);

    let mut st = State::new(cfg);
    st.redetect();
    let mut ino = setup_watches(&mut st);
    st.evaluate(false, true);
    let mut next_tick = Instant::now() + st.tick_interval();

    loop {
        if TERMINATE.load(Ordering::SeqCst) {
            st.restore_all();
            crate::clear_pid(crate::BIN_ID_CPU);
    emit_code(0x0F, 0);
            return;
        }
        let now = Instant::now();
        if now >= next_tick {
            let g = check_periodic_gate();
            if g != 0 {
                st.restore_all();
                emit_code(0xF1, g as u64);
                std::process::exit(if g == 1 { EXIT_REGION_LOCKED } else { EXIT_SECURITY_REFUSED });
            }
            st.tick();
            next_tick = Instant::now() + st.tick_interval();
            continue;
        }
        let wait = next_tick - now;
        let Some(i) = ino.as_ref() else {
            sleep(wait.min(Duration::from_secs(1)));
            continue;
        };
        let ms = (wait.as_millis().min(60_000) as c_int) + 1;
        match i.wait(ms) {
            Err(ErrorKind::Interrupted) => continue,
            Err(_) => {
                ino = None;
                st.screen_watched = false;
                next_tick = Instant::now();
            }
            Ok(false) => {}
            Ok(true) => {
                i.drain();
                let start = Instant::now();
                while start.elapsed() < Duration::from_millis(600) && !TERMINATE.load(Ordering::SeqCst) {
                    match i.wait(150) {
                        Ok(true) => i.drain(),
                        _ => break,
                    }
                }
                let g = check_periodic_gate();
                if g != 0 {
                    st.restore_all();
                    emit_code(0xF1, g as u64);
                    std::process::exit(if g == 1 { EXIT_REGION_LOCKED } else { EXIT_SECURITY_REFUSED });
                }
                st.evaluate(false, false);
                next_tick = next_tick.min(Instant::now() + st.tick_interval());
            }
        }
    }
}
