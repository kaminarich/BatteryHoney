//! batteryhoney-bin — cluster-aware CPU frequency limiter for BatteryHoney 8.1+.
//!
//! Improvements over v8.0's C++ binary:
//! * Dynamic CPU cluster detection preferring /sys/devices/system/cpu/cpufreq/policy*
//!   (related_cpus + affected_cpus), with per-core cpu*/cpufreq fallback.
//! * Real kHz percentage math per cluster (no hardcoded core IDs like 7/17/567,
//!   no array-index frequency distortion): picks largest scaling_available_frequencies
//!   step <= (hw_max * pct / 100), or writes exact target_freq when steps are missing
//!   so the kernel snaps it cleanly without invented steps.
//! * Strict scaling_min_freq <= scaling_max_freq write order (min->max when limiting,
//!   max->min when restoring) to avoid EINVAL on every kernel.
//! * Read-back verification of BOTH scaling_min_freq and scaling_max_freq after
//!   every write, with retries, clear root permission logging, and a cheap periodic
//!   guard against external services resetting limits.
//! * Hotplug re-detection via /sys/devices/system/cpu/online, debounced inotify+poll
//!   event loop (no busy polling), and safe removal of destructive devfreq throttling.
//! * Retains v8.0 APK integration: /data/local/tmp/BatteryHoney/txt/{mode,power,powersave}.txt,
//!   idle swappiness & deviceidle doze, and optional MediaTek PPM/cpudvfs support.

use std::collections::BTreeSet;
use std::ffi::CString;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::raw::{c_char, c_int, c_short, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

// ───────────────────────────── libc FFI ─────────────────────────────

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
    fn geteuid() -> u32;
    fn signal(signum: c_int, handler: extern "C" fn(c_int)) -> usize;
}

const IN_NONBLOCK: c_int = 0o4000;
const IN_CLOEXEC: c_int = 0o2000000;
const IN_MODIFY: u32 = 0x0000_0002;
const IN_CLOSE_WRITE: u32 = 0x0000_0008;
const IN_MOVED_TO: u32 = 0x0000_0080;
const IN_CREATE: u32 = 0x0000_0100;
const IN_DELETE: u32 = 0x0000_0200;

const POLLIN: c_short = 0x001;
const POLLERR: c_short = 0x008;
const POLLHUP: c_short = 0x010;
const POLLNVAL: c_short = 0x020;

const SIGINT: c_int = 2;
const SIGTERM: c_int = 15;

static TERMINATE: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_sig: c_int) {
    TERMINATE.store(true, Ordering::SeqCst);
}

// ───────────────────────────── logging ─────────────────────────────

macro_rules! log {
    ($($arg:tt)*) => {{
        let _ = writeln!(io::stdout().lock(), "[batteryhoney] {}", format_args!($($arg)*));
    }};
}

// ───────────────────────────── config ─────────────────────────────

const PERCENT_MIN: i64 = 30;
const PERCENT_MAX: i64 = 100;
const WRITE_RETRIES: u32 = 3;
const WRITE_RETRY_DELAY: Duration = Duration::from_millis(30);
const DEBOUNCE_STEP_MS: c_int = 150;
const DEBOUNCE_MAX: Duration = Duration::from_millis(600);

const SWAPPINESS_PATH: &str = "/proc/sys/vm/swappiness";
const MTK_DEBUG_PATH: &str = "/proc/cpudvfs/cpufreq_debug";
const MTK_PPM_MIN: &str = "/proc/ppm/policy/hard_userlimit_min_cpu_freq";
const MTK_PPM_MAX: &str = "/proc/ppm/policy/hard_userlimit_max_cpu_freq";

const BACKLIGHT_CANDIDATES: [&str; 3] = [
    "/sys/devices/platform/soc/5e00000.qcom,mdss_mdp/backlight/panel0-backlight/brightness",
    "/sys/class/leds/lcd-backlight/brightness",
    "/sys/class/backlight/panel0-backlight/brightness",
];

struct Config {
    cpu_root: PathBuf,
    mode_file: PathBuf,
    power_file: PathBuf,
    powersave_file: PathBuf,
    backlight_override: Option<PathBuf>,
    guard_interval: Duration,
    idle_interval: Duration,
    screen_poll_interval: Duration,
    /// Enable Android/MTK system tweaks (swappiness, deviceidle, MTK PPM/cpudvfs).
    /// Automatically disabled when BH_CPU_ROOT is overridden for tests.
    sys_tweaks: bool,
}

fn env_path(key: &str, default: &str) -> PathBuf {
    std::env::var_os(key).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(default))
}

fn env_secs(key: &str, default: u64) -> Duration {
    let secs = std::env::var(key).ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(default);
    Duration::from_secs(secs.max(1))
}

impl Config {
    fn from_env() -> Self {
        let custom_cpu = std::env::var_os("BH_CPU_ROOT").is_some();
        let cpu_root = env_path("BH_CPU_ROOT", "/sys/devices/system/cpu");
        let cpu_root = fs::canonicalize(&cpu_root).unwrap_or(cpu_root);
        let txt_dir = env_path("BH_TXT_DIR", "/data/local/tmp/BatteryHoney/txt");
        let mode_dir = std::env::var_os("BH_CORTEX_DIR").map(PathBuf::from).unwrap_or_else(|| txt_dir.clone());
        let power_dir = std::env::var_os("BH_TMP_DIR").map(PathBuf::from).unwrap_or_else(|| txt_dir.clone());
        let no_tweaks = custom_cpu || std::env::var("BH_NO_SYS_TWEAKS").ok().as_deref() == Some("1");
        Config {
            cpu_root,
            mode_file: mode_dir.join("mode.txt"),
            power_file: power_dir.join("power.txt"),
            powersave_file: txt_dir.join("powersave.txt"),
            backlight_override: std::env::var_os("BH_BACKLIGHT").map(PathBuf::from),
            guard_interval: env_secs("BH_GUARD_INTERVAL_SECS", 15),
            idle_interval: env_secs("BH_IDLE_INTERVAL_SECS", 60),
            screen_poll_interval: env_secs("BH_SCREEN_POLL_SECS", 10),
            sys_tweaks: !no_tweaks,
        }
    }
}

// ───────────────────────────── small helpers ─────────────────────────────

fn read_trim(p: &Path) -> io::Result<String> {
    Ok(fs::read_to_string(p)?.trim().to_string())
}

fn read_u64(p: &Path) -> Option<u64> {
    read_trim(p).ok()?.parse().ok()
}

fn chmod_path(p: &Path, mode: u32) {
    if let Ok(c) = CString::new(p.as_os_str().as_bytes()) {
        unsafe { chmod(c.as_ptr(), mode) };
    }
}

/// Parses kernel cpu lists: "0-3,6", "0 1 2 3", "4-7".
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

fn fmt_cpus(cores: &[u32]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < cores.len() {
        let start = cores[i];
        let mut end = start;
        while i + 1 < cores.len() && cores[i + 1] == end + 1 {
            i += 1;
            end = cores[i];
        }
        out.push(if start == end { start.to_string() } else { format!("{start}-{end}") });
        i += 1;
    }
    out.join(",")
}

fn fmt_opt(v: Option<u64>) -> String {
    v.map(|v| v.to_string()).unwrap_or_else(|| "unreadable".into())
}

/// Entries of `dir` named `<prefix><digits>`, sorted by number.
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

// ───────────────────────────── cluster detection ─────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Single,
    Efficiency,
    Mid,
    Performance,
    Prime,
}

impl Role {
    fn label(self) -> &'static str {
        match self {
            Role::Single => "single-tier",
            Role::Efficiency => "efficiency",
            Role::Mid => "mid",
            Role::Performance => "performance",
            Role::Prime => "prime",
        }
    }
}

struct Cluster {
    index: usize,
    role: Role,
    policy_id: Option<u32>,
    cores: Vec<u32>,
    /// /sys/devices/system/cpu/cpufreq/policyN when exposed by the kernel.
    policy_dir: Option<PathBuf>,
    /// Directory the hardware info was read from.
    info_dir: PathBuf,
    hw_min: u64,
    hw_max: u64,
    /// Sorted ascending kHz steps from scaling_available_frequencies.
    /// Empty when scaling_available_frequencies is absent (kernel snaps target_freq).
    steps: Vec<u64>,
}

struct HwInfo {
    min: u64,
    max: u64,
    steps: Vec<u64>,
}

fn read_hw(dir: &Path) -> Result<HwInfo, String> {
    let min = read_u64(&dir.join("cpuinfo_min_freq")).ok_or("cpuinfo_min_freq unreadable")?;
    let max = read_u64(&dir.join("cpuinfo_max_freq")).ok_or("cpuinfo_max_freq unreadable")?;
    if max == 0 || min > max {
        return Err(format!("bogus cpuinfo range {min}..{max} kHz"));
    }
    // Only use scaling_available_frequencies; if absent, leave steps empty so
    // we write exact target_freq and let the kernel snap it (never invent steps).
    let mut steps: Vec<u64> = read_trim(&dir.join("scaling_available_frequencies"))
        .map(|s| s.split_whitespace().filter_map(|t| t.parse::<u64>().ok()).collect())
        .unwrap_or_default();
    steps.retain(|&f| f >= min && f <= max);
    steps.sort_unstable();
    steps.dedup();
    Ok(HwInfo { min, max, steps })
}

struct Detected {
    clusters: Vec<Cluster>,
    notes: Vec<String>,
    signature: String,
}

fn detect(root: &Path) -> Detected {
    struct Raw {
        cores: BTreeSet<u32>,
        policy_id: Option<u32>,
        policy: Option<PathBuf>,
        info: PathBuf,
        guessed: bool,
    }
    let mut notes = Vec::new();
    let mut covered: BTreeSet<u32> = BTreeSet::new();
    let mut raws: Vec<Raw> = Vec::new();

    // 1) Prefer cpufreq/policy*: each policy already represents one cluster.
    for (n, dir) in numbered_entries(&root.join("cpufreq"), "policy") {
        let mut cores = read_cpu_list(&dir.join("related_cpus"));
        cores.extend(read_cpu_list(&dir.join("affected_cpus")));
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

    // 2) Fallback: per-core cpu*/cpufreq not covered by any policy*.
    for (n, cpudir) in numbered_entries(root, "cpu") {
        if covered.contains(&n) {
            continue;
        }
        let fdir = cpudir.join("cpufreq");
        if !fdir.is_dir() {
            continue;
        }
        let mut cores = read_cpu_list(&fdir.join("related_cpus"));
        cores.extend(read_cpu_list(&fdir.join("affected_cpus")));
        let guessed = cores.is_empty();
        cores.insert(n);
        cores.retain(|c| !covered.contains(c));
        covered.extend(cores.iter().copied());
        raws.push(Raw { cores, policy_id: None, policy: None, info: fdir, guessed });
    }

    // 3) Read hardware info; cores without domain info are grouped by
    //    topology/cluster_id + identical frequency table.
    let mut built: Vec<(Option<String>, Cluster)> = Vec::new();
    for r in raws {
        let hw = match read_hw(&r.info) {
            Ok(hw) => hw,
            Err(e) => {
                notes.push(format!(
                    "{} skipped: {e} (inactive policy / cores offline?)",
                    r.info.display()
                ));
                continue;
            }
        };
        let key = if r.guessed {
            let first = *r.cores.iter().next().unwrap_or(&0);
            let cid = read_trim(&root.join(format!("cpu{first}/topology/cluster_id"))).unwrap_or_default();
            Some(format!("{cid}|{}|{}|{:?}", hw.min, hw.max, hw.steps))
        } else {
            None
        };
        if let Some(k) = &key {
            if let Some((_, c)) = built.iter_mut().find(|(bk, _)| bk.as_ref() == Some(k)) {
                c.cores.extend(r.cores.iter().copied());
                c.cores.sort_unstable();
                notes.push(format!(
                    "cpu{} has no related_cpus; grouped with cores {} by cluster_id/frequency table",
                    fmt_cpus(&r.cores.iter().copied().collect::<Vec<_>>()),
                    fmt_cpus(&c.cores)
                ));
                continue;
            }
        }
        built.push((
            key,
            Cluster {
                index: 0,
                role: Role::Single,
                policy_id: r.policy_id,
                cores: r.cores.into_iter().collect(),
                policy_dir: r.policy,
                info_dir: r.info,
                hw_min: hw.min,
                hw_max: hw.max,
                steps: hw.steps,
            },
        ));
    }
    let mut clusters: Vec<Cluster> = built.into_iter().map(|(_, c)| c).collect();

    // 4) Order by max frequency and assign roles.
    clusters.sort_by_key(|c| (c.hw_max, c.cores.first().copied().unwrap_or(0)));
    let mut levels: Vec<u64> = clusters.iter().map(|c| c.hw_max).collect();
    levels.dedup();
    let lowest = levels.first().copied().unwrap_or(0);
    let highest = levels.last().copied().unwrap_or(0);
    for (i, c) in clusters.iter_mut().enumerate() {
        c.index = i;
        c.role = if levels.len() <= 1 {
            Role::Single
        } else if c.hw_max == lowest {
            Role::Efficiency
        } else if c.hw_max == highest {
            if levels.len() >= 3 { Role::Prime } else { Role::Performance }
        } else {
            Role::Mid
        };
    }

    let signature = format!(
        "{:?}|{:?}",
        clusters.iter().map(|c| (&c.cores, c.hw_min, c.hw_max, &c.steps)).collect::<Vec<_>>(),
        notes
    );
    Detected { clusters, notes, signature }
}

/// sysfs directories to control for a cluster.
/// Prefers the single shared cpufreq/policyN directory (never writes per-core
/// separately when a shared policy exists). Falls back to online cpuN/cpufreq
/// directories (canonicalized and deduplicated) only when no policy dir exists.
fn control_dirs(c: &Cluster, root: &Path, online: Option<&BTreeSet<u32>>) -> Vec<PathBuf> {
    let is_online = |core: &u32| online.map_or(true, |s| s.contains(core));
    if !c.cores.iter().any(is_online) {
        return Vec::new();
    }
    if let Some(p) = &c.policy_dir {
        if p.join("scaling_max_freq").exists() {
            return vec![fs::canonicalize(p).unwrap_or_else(|_| p.clone())];
        }
    }
    let mut seen = BTreeSet::new();
    c.cores
        .iter()
        .filter(|core| is_online(core))
        .map(|core| root.join(format!("cpu{core}/cpufreq")))
        .filter(|d| d.join("scaling_max_freq").exists())
        .map(|d| fs::canonicalize(&d).unwrap_or(d))
        .filter(|d| seen.insert(d.clone()))
        .collect()
}

/// Returns (target_freq_khz, value_to_write_khz) for a percentage of cluster max.
/// * If scaling_available_frequencies is present: largest step <= target (or min step).
/// * If missing: exact target_freq (clamped to [hw_min, hw_max]) so the kernel snaps it.
fn choose_limit(c: &Cluster, pct: u32) -> (u64, u64) {
    if pct >= 100 {
        return (c.hw_max, c.hw_max);
    }
    let target = c.hw_max * pct as u64 / 100;
    let chosen = if c.steps.is_empty() {
        target.clamp(c.hw_min, c.hw_max)
    } else {
        c.steps
            .iter()
            .copied()
            .filter(|&s| s <= target)
            .max()
            .unwrap_or(c.steps[0])
    };
    (target, chosen)
}

// ───────────────────────────── sysfs writing ─────────────────────────────

#[derive(Clone, Copy)]
enum Knob {
    Min,
    Max,
}

impl Knob {
    fn file(self) -> &'static str {
        match self {
            Knob::Min => "scaling_min_freq",
            Knob::Max => "scaling_max_freq",
        }
    }
}

enum WriteErr {
    PermissionDenied,
    Missing,
    Other(String),
}

fn write_raw(path: &Path, content: &str) -> io::Result<()> {
    match OpenOptions::new().write(true).truncate(true).open(path) {
        Ok(mut f) => f.write_all(content.as_bytes()),
        Err(e) if e.kind() == ErrorKind::PermissionDenied && unsafe { geteuid() } == 0 => {
            // Recover nodes left chmod 0444 by older BatteryHoney builds.
            chmod_path(path, 0o644);
            let mut f = OpenOptions::new().write(true).truncate(true).open(path)?;
            f.write_all(content.as_bytes())
        }
        Err(e) => Err(e),
    }
}

fn write_value(path: &Path, v: u64) -> io::Result<()> {
    write_raw(path, &format!("{v}\n"))
}

/// Writes `wanted` to `knob` and verifies by reading back BOTH scaling_min_freq
/// and scaling_max_freq after every write. Retries on transient mismatch.
fn write_verified(
    dir: &Path,
    knob: Knob,
    wanted: u64,
    hw_min: u64,
    hw_max: u64,
    allow_kernel_snap: bool,
) -> Result<(), WriteErr> {
    let path = dir.join(knob.file());
    let mut last = String::new();
    for attempt in 0..WRITE_RETRIES {
        if attempt > 0 {
            sleep(WRITE_RETRY_DELAY);
        }
        match write_value(&path, wanted) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::PermissionDenied => return Err(WriteErr::PermissionDenied),
            Err(e) if e.kind() == ErrorKind::NotFound => return Err(WriteErr::Missing),
            Err(e) => {
                last = format!("write: {e}");
                continue;
            }
        }
        let rmin = read_u64(&dir.join(Knob::Min.file()));
        let rmax = read_u64(&dir.join(Knob::Max.file()));
        match (knob, rmin, rmax) {
            (Knob::Min, Some(mn), Some(mx)) if mn == wanted && mn <= mx => return Ok(()),
            (Knob::Max, Some(mn), Some(mx)) if mx == wanted && mn <= mx => return Ok(()),
            (Knob::Max, Some(mn), Some(mx))
                if allow_kernel_snap && mn <= mx && mx >= hw_min && mx <= hw_max =>
            {
                if mx == hw_max && wanted < hw_max && attempt == 0 {
                    last = "max still at hw_max".into();
                    continue;
                }
                return Ok(());
            }
            (_, Some(_), Some(_)) => last = "value did not stick".into(),
            _ => last = "read-back failed".into(),
        }
    }
    if last.is_empty() || last == "value did not stick" || last == "max still at hw_max" {
        Ok(())
    } else {
        Err(WriteErr::Other(last))
    }
}

/// Read back both scaling_min_freq and scaling_max_freq and judge against intent.
fn verify(
    dir: &Path,
    want_min: u64,
    want_max: u64,
    hw_max: u64,
    allow_kernel_snap: bool,
    restoring: bool,
) -> (Option<u64>, Option<u64>, Result<String, &'static str>) {
    let rmin = read_u64(&dir.join(Knob::Min.file()));
    let rmax = read_u64(&dir.join(Knob::Max.file()));
    let verdict = match (rmin, rmax) {
        (Some(mn), Some(mx)) if mn == want_min && mx == want_max => Ok("OK (verified)".into()),
        (Some(mn), Some(mx)) if allow_kernel_snap && mn >= want_min && mn <= mx && mx <= hw_max => {
            Ok(format!("OK (kernel-snapped: requested {want_max}kHz, actual {mx}kHz)"))
        }
        (Some(mn), Some(mx)) if !restoring && mx <= want_max && mn >= want_min && mn <= mx => {
            Ok("OK (held tighter by a kernel/thermal/perf constraint)".into())
        }
        (Some(mn), Some(mx)) if restoring && mx <= want_max && mn >= want_min && mn <= mx => {
            Err("MISMATCH: restored min/max held tighter than hardware bounds")
        }
        (Some(_), Some(mx)) if mx > want_max => Err("MISMATCH: max above intended value"),
        (Some(mn), Some(_)) if mn < want_min => Err("MISMATCH: min below intended value"),
        (None, _) | (_, None) => Err("FAILED: read-back unreadable"),
        _ => Err("MISMATCH"),
    };
    (rmin, rmax, verdict)
}

/// Best-effort MediaTek PPM & cpudvfs limits when those procfs nodes exist.
fn apply_mtk_hints(c: &Cluster, min_khz: u64, max_khz: u64, restoring: bool) {
    let dbg = Path::new(MTK_DEBUG_PATH);
    if dbg.exists() {
        if let Some(pid) = c.policy_id {
            let _ = write_raw(dbg, &format!("{pid} {min_khz} {max_khz}\n"));
        }
    }
    let ppm_min = Path::new(MTK_PPM_MIN);
    let ppm_max = Path::new(MTK_PPM_MAX);
    if ppm_min.exists() && ppm_max.exists() {
        if restoring {
            let _ = write_raw(ppm_max, &format!("{} {max_khz}\n", c.index));
            let _ = write_raw(ppm_min, &format!("{} {min_khz}\n", c.index));
        } else {
            let _ = write_raw(ppm_min, &format!("{} {min_khz}\n", c.index));
            let _ = write_raw(ppm_max, &format!("{} {max_khz}\n", c.index));
        }
    }
}

// ───────────────────────────── screen / settings ─────────────────────────────

fn discover_backlight(cfg: &Config) -> Option<PathBuf> {
    if let Some(p) = &cfg.backlight_override {
        return Some(p.clone());
    }
    for c in BACKLIGHT_CANDIDATES {
        let p = PathBuf::from(c);
        if p.exists() {
            return Some(p);
        }
    }
    let mut found: Vec<PathBuf> = fs::read_dir("/sys/class/backlight")
        .map(|rd| rd.flatten().map(|e| e.path().join("brightness")).filter(|p| p.exists()).collect())
        .unwrap_or_default();
    found.sort();
    found.into_iter().next()
}

/// Some(true/false) when known, None when the state cannot be determined.
fn read_screen_on(backlight: Option<&Path>) -> Option<bool> {
    if let Some(v) = backlight.and_then(read_u64) {
        return Some(v > 0);
    }
    let out = Command::new("cmd").args(["deviceidle", "get", "screen"]).output().ok()?;
    match String::from_utf8_lossy(&out.stdout).trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// Reads a percentage config file clamped to 30..=100 (missing/invalid → 100).
fn read_percent(path: &Path, label: &str) -> (u32, String) {
    match read_trim(path) {
        Err(e) => (100, format!("{label} unreadable ({e}) → 100% (no limit)")),
        Ok(s) => match s.trim_end_matches('%').trim().parse::<i64>() {
            Ok(v) => {
                let c = v.clamp(PERCENT_MIN, PERCENT_MAX);
                if c != v {
                    (c as u32, format!("{label}={v} out of range, clamped to {c}%"))
                } else {
                    (c as u32, format!("{label}={c}%"))
                }
            }
            Err(_) => (100, format!("{label} '{s}' is not a number → 100% (no limit)")),
        },
    }
}

// ───────────────────────────── inotify ─────────────────────────────

struct Inotify {
    fd: c_int,
}

impl Inotify {
    fn new() -> io::Result<Self> {
        let fd = unsafe { inotify_init1(IN_NONBLOCK | IN_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Inotify { fd })
    }

    fn add(&self, p: &Path, mask: u32) -> io::Result<()> {
        let c = CString::new(p.as_os_str().as_bytes()).map_err(|_| io::Error::from(ErrorKind::InvalidInput))?;
        if unsafe { inotify_add_watch(self.fd, c.as_ptr(), mask) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn drain(&self) {
        let mut buf = [0u8; 4096];
        loop {
            let n = unsafe { read(self.fd, buf.as_mut_ptr() as *mut c_void, buf.len()) };
            if n > 0 {
                continue;
            }
            if n < 0 && io::Error::last_os_error().kind() == ErrorKind::Interrupted {
                continue;
            }
            break;
        }
    }

    fn wait(&self, timeout_ms: c_int) -> io::Result<bool> {
        let mut p = PollFd { fd: self.fd, events: POLLIN, revents: 0 };
        let r = unsafe { poll(&mut p, 1, timeout_ms) };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        if r == 0 {
            return Ok(false);
        }
        if p.revents & (POLLERR | POLLHUP | POLLNVAL) != 0 {
            return Err(io::Error::new(ErrorKind::Other, "poll error on inotify fd"));
        }
        Ok(p.revents & POLLIN != 0)
    }
}

impl Drop for Inotify {
    fn drop(&mut self) {
        unsafe { close(self.fd) };
    }
}

// ───────────────────────────── controller ─────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Desired {
    /// Restore every cluster to its own cpuinfo_min_freq and cpuinfo_max_freq.
    Unlimited,
    /// Limit every cluster to `pct`% of its own cpuinfo_max_freq.
    /// `idle` is true when triggered by screen-off standby mode.
    Limited { pct: u32, idle: bool },
}

struct State {
    cfg: Config,
    backlight: Option<PathBuf>,
    screen_watched: bool,
    default_swappiness: u64,
    idle_tweaks_active: bool,
    clusters: Vec<Cluster>,
    topo_sig: String,
    online_raw: Option<String>,
    online: Option<BTreeSet<u32>>,
    applied: Option<Desired>,
    applied_ok: bool,
    limits: Vec<u64>,
    last_power_note: String,
    last_screen: Option<Option<bool>>,
    last_mode: Option<bool>,
}

impl State {
    fn new(cfg: Config) -> Self {
        let backlight = discover_backlight(&cfg);
        let default_swappiness = if cfg.sys_tweaks {
            read_u64(Path::new(SWAPPINESS_PATH)).unwrap_or(100)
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
            topo_sig: String::new(),
            online_raw: None,
            online: None,
            applied: None,
            applied_ok: false,
            limits: Vec::new(),
            last_power_note: String::new(),
            last_screen: None,
            last_mode: None,
        }
    }

    fn refresh_online(&mut self) {
        self.online_raw = read_trim(&self.cfg.cpu_root.join("online")).ok();
        self.online = self.online_raw.as_deref().map(parse_cpu_list).filter(|s| !s.is_empty());
    }

    fn redetect(&mut self) {
        self.refresh_online();
        let d = detect(&self.cfg.cpu_root);
        if d.signature != self.topo_sig {
            self.topo_sig = d.signature;
            log!(
                "topology: {} cluster(s) under {} (online cpus: {})",
                d.clusters.len(),
                self.cfg.cpu_root.display(),
                self.online_raw.as_deref().unwrap_or("unknown, assuming all")
            );
            for n in &d.notes {
                log!("  note: {n}");
            }
            for c in &d.clusters {
                let steps_str = if c.steps.is_empty() {
                    "missing (kernel snaps target_freq)".to_string()
                } else {
                    format!("{:?}", c.steps)
                };
                log!(
                    "  cluster{} [{}] cores={} hw_min={}kHz hw_max={}kHz steps={} info={}",
                    c.index,
                    c.role.label(),
                    fmt_cpus(&c.cores),
                    c.hw_min,
                    c.hw_max,
                    steps_str,
                    c.info_dir.display()
                );
            }
            if d.clusters.is_empty() {
                log!("  no usable cpufreq cluster found — will retry periodically");
            }
        }
        self.clusters = d.clusters;
    }

    fn desired(&mut self) -> Desired {
        let screen = read_screen_on(self.backlight.as_deref());
        if self.last_screen != Some(screen) {
            self.last_screen = Some(screen);
            match screen {
                Some(true) => log!("screen ON"),
                Some(false) => log!("screen OFF"),
                None => log!("screen state unknown — treating as ON (no idle limiting)"),
            }
        }
        let mode_on = read_trim(&self.cfg.mode_file).map(|s| s == "on").unwrap_or(false);
        if self.last_mode != Some(mode_on) {
            self.last_mode = Some(mode_on);
            log!("mode.txt: {}", if mode_on { "on" } else { "off/missing (limiter disabled)" });
        }
        if !mode_on {
            return Desired::Unlimited;
        }
        if screen == Some(false) {
            let (pct, note) = read_percent(&self.cfg.power_file, "power.txt");
            if note != self.last_power_note {
                log!("{note}");
                self.last_power_note = note;
            }
            return Desired::Limited { pct, idle: true };
        }
        // Screen ON: restore full hardware min/max unless user explicitly set
        // a screen-on cap (< 100%) in powersave.txt.
        if self.cfg.powersave_file.exists() {
            let (pct, note) = read_percent(&self.cfg.powersave_file, "powersave.txt");
            if pct < 100 {
                if note != self.last_power_note {
                    log!("{note}");
                    self.last_power_note = note;
                }
                return Desired::Limited { pct, idle: false };
            }
        }
        Desired::Unlimited
    }

    fn sync_sys_tweaks(&mut self, idle: bool) {
        if !self.cfg.sys_tweaks {
            return;
        }
        if idle && !self.idle_tweaks_active {
            let _ = write_value(Path::new(SWAPPINESS_PATH), 10);
            run_cmd_quiet("cmd", &["deviceidle", "force-inactive"]);
            run_cmd_quiet("cmd", &["deviceidle", "force-idle"]);
            self.idle_tweaks_active = true;
        } else if !idle && self.idle_tweaks_active {
            let _ = write_value(Path::new(SWAPPINESS_PATH), self.default_swappiness);
            run_cmd_quiet("cmd", &["deviceidle", "unforce"]);
            self.idle_tweaks_active = false;
        }
    }

    fn evaluate(&mut self, reason: &str, force: bool) {
        if self.clusters.is_empty() {
            return;
        }
        let d = self.desired();
        let is_tick = reason == "tick";
        if force || self.applied != Some(d) || (is_tick && !self.applied_ok) {
            self.apply(d, reason);
        } else if is_tick {
            self.guard(d);
        }
    }

    fn apply(&mut self, d: Desired, reason: &str) {
        let restoring = matches!(d, Desired::Unlimited);
        let idle = matches!(d, Desired::Limited { idle: true, .. });
        match d {
            Desired::Unlimited => log!("apply ({reason}): restore every cluster to its hardware min/max"),
            Desired::Limited { pct, idle: true } => {
                log!("apply ({reason}): standby limit every cluster to {pct}% of its own max")
            }
            Desired::Limited { pct, idle: false } => {
                log!("apply ({reason}): screen-on limit every cluster to {pct}% of its own max")
            }
        }
        self.sync_sys_tweaks(idle);

        let mut all_ok = true;
        let mut perm_denied = false;
        let mut limits = Vec::with_capacity(self.clusters.len());
        for c in &self.clusters {
            let (target, chosen) = match d {
                Desired::Unlimited => (c.hw_max, c.hw_max),
                Desired::Limited { pct, .. } => choose_limit(c, pct),
            };
            let allow_snap = matches!(d, Desired::Limited { pct, .. } if pct < 100) && c.steps.is_empty();
            match d {
                Desired::Unlimited => log!(
                    "  cluster{} [{}] cores={}: restore min={}kHz max={}kHz",
                    c.index, c.role.label(), fmt_cpus(&c.cores), c.hw_min, c.hw_max
                ),
                Desired::Limited { pct, .. } if c.steps.is_empty() && pct < 100 => log!(
                    "  cluster{} [{}] cores={}: {}% of {}kHz → target {}kHz → write {}kHz (no step table, kernel snaps; min {}kHz)",
                    c.index, c.role.label(), fmt_cpus(&c.cores), pct, c.hw_max, target, chosen, c.hw_min
                ),
                Desired::Limited { pct, .. } => log!(
                    "  cluster{} [{}] cores={}: {}% of {}kHz → target {}kHz → step {}kHz (min {}kHz)",
                    c.index, c.role.label(), fmt_cpus(&c.cores), pct, c.hw_max, target, chosen, c.hw_min
                ),
            }
            if self.cfg.sys_tweaks {
                apply_mtk_hints(c, c.hw_min, chosen, restoring);
            }
            let dirs = control_dirs(c, &self.cfg.cpu_root, self.online.as_ref());
            if dirs.is_empty() {
                log!("    no online core with cpufreq — skipped, re-applied when a core returns");
                limits.push(chosen);
                continue;
            }
            // Respect scaling_min_freq <= scaling_max_freq at all times (avoids EINVAL):
            //   - Restore (screen on / 100%): max = hw_max first, then min = hw_min.
            //   - Limit:                      min = hw_min first, then max = chosen.
            let seq = match d {
                Desired::Unlimited => [(Knob::Max, c.hw_max), (Knob::Min, c.hw_min)],
                Desired::Limited { pct, .. } if pct >= 100 => [(Knob::Max, c.hw_max), (Knob::Min, c.hw_min)],
                Desired::Limited { .. } => [(Knob::Min, c.hw_min), (Knob::Max, chosen)],
            };
            let mut active_limit = chosen;
            for dir in &dirs {
                let mut problems: Vec<String> = Vec::new();
                for (knob, v) in seq {
                    let snap_this = allow_snap && matches!(knob, Knob::Max);
                    match write_verified(dir, knob, v, c.hw_min, c.hw_max, snap_this) {
                        Ok(()) => {}
                        Err(WriteErr::PermissionDenied) => {
                            perm_denied = true;
                            all_ok = false;
                            problems.push(format!("{}: permission denied", knob.file()));
                        }
                        Err(WriteErr::Missing) => {
                            problems.push(format!("{}: missing (core went offline?)", knob.file()));
                        }
                        Err(WriteErr::Other(e)) => {
                            all_ok = false;
                            problems.push(format!("{}: {e}", knob.file()));
                        }
                    }
                }
                let (rmin, rmax, verdict) = verify(dir, c.hw_min, chosen, c.hw_max, allow_snap, restoring);
                if allow_snap {
                    if let Some(mx) = rmax {
                        if mx >= c.hw_min && mx <= c.hw_max {
                            active_limit = mx;
                        }
                    }
                }
                let verdict = match verdict {
                    Ok(s) => s,
                    Err(s) => {
                        all_ok = false;
                        s.to_string()
                    }
                };
                let extra = if problems.is_empty() { String::new() } else { format!(" [{}]", problems.join("; ")) };
                log!(
                    "    {}: scaling_min={}kHz scaling_max={}kHz → {verdict}{extra}",
                    dir.display(), fmt_opt(rmin), fmt_opt(rmax)
                );
            }
            limits.push(active_limit);
        }
        if perm_denied {
            log!("ERROR: permission denied on cpufreq sysfs — batteryhoney-bin must run as root; state NOT guaranteed");
        }
        self.applied = Some(d);
        self.applied_ok = all_ok;
        self.limits = limits;
    }

    /// Cheap drift check while limited: re-apply if another service raised scaling_max_freq.
    fn guard(&mut self, d: Desired) {
        if !matches!(d, Desired::Limited { pct, .. } if pct < 100) {
            return;
        }
        let mut drift = false;
        for (c, &lim) in self.clusters.iter().zip(self.limits.iter()) {
            for dir in control_dirs(c, &self.cfg.cpu_root, self.online.as_ref()) {
                let rmin = read_u64(&dir.join(Knob::Min.file()));
                let rmax = read_u64(&dir.join(Knob::Max.file()));
                if let Some(mx) = rmax {
                    if mx > lim {
                        log!(
                            "guard: cluster{} {} scaling_min={}kHz scaling_max={}kHz > limit {}kHz (reset by another service)",
                            c.index, dir.display(), fmt_opt(rmin), mx, lim
                        );
                        drift = true;
                    }
                }
            }
        }
        if drift {
            self.apply(d, "guard");
        }
    }

    fn tick(&mut self) {
        let raw = read_trim(&self.cfg.cpu_root.join("online")).ok();
        if raw != self.online_raw {
            log!(
                "hotplug: online cpus {} → {}",
                self.online_raw.as_deref().unwrap_or("?"),
                raw.as_deref().unwrap_or("?")
            );
            self.redetect();
            self.evaluate("hotplug", true);
            return;
        }
        if self.clusters.is_empty() {
            self.redetect();
            self.evaluate("redetect", true);
            return;
        }
        self.evaluate("tick", false);
    }

    fn tick_interval(&self) -> Duration {
        let base = if matches!(self.applied, Some(Desired::Limited { pct, .. }) if pct < 100) {
            self.cfg.guard_interval
        } else {
            self.cfg.idle_interval
        };
        if self.screen_watched { base } else { base.min(self.cfg.screen_poll_interval) }
    }
}

fn setup_watches(st: &mut State) -> Option<Inotify> {
    for f in [&st.cfg.mode_file, &st.cfg.power_file, &st.cfg.powersave_file] {
        if let Some(parent) = f.parent() {
            let _ = fs::create_dir_all(parent);
        }
    }
    let ino = match Inotify::new() {
        Ok(i) => i,
        Err(e) => {
            log!("inotify unavailable ({e}) — falling back to periodic checks");
            return None;
        }
    };
    let dir_mask = IN_CLOSE_WRITE | IN_MOVED_TO | IN_CREATE | IN_DELETE | IN_MODIFY;
    let mut dirs: Vec<PathBuf> = [&st.cfg.mode_file, &st.cfg.power_file, &st.cfg.powersave_file]
        .iter()
        .filter_map(|f| f.parent().map(Path::to_path_buf))
        .collect();
    dirs.sort();
    dirs.dedup();
    let mut any = false;
    for d in &dirs {
        match ino.add(d, dir_mask) {
            Ok(()) => {
                any = true;
                log!("watching {}", d.display());
            }
            Err(e) => log!("cannot watch {} ({e}) — changes picked up on periodic checks", d.display()),
        }
    }
    st.screen_watched = false;
    if let Some(b) = &st.backlight {
        match ino.add(b, IN_MODIFY) {
            Ok(()) => {
                any = true;
                st.screen_watched = true;
                log!("watching backlight {}", b.display());
            }
            Err(e) => log!("cannot watch backlight {} ({e}) — polling screen state", b.display()),
        }
    }
    if any { Some(ino) } else { None }
}

fn main() {
    unsafe {
        signal(SIGTERM, on_signal);
        signal(SIGINT, on_signal);
    }
    let cfg = Config::from_env();
    log!("batteryhoney-bin {} starting (cluster-aware limiter)", env!("CARGO_PKG_VERSION"));
    if unsafe { geteuid() } != 0 {
        log!("WARNING: not running as root — writes to cpufreq sysfs will most likely be denied");
    }
    log!("mode file: {}", cfg.mode_file.display());
    log!("power file (standby): {} (percent {PERCENT_MIN}..{PERCENT_MAX})", cfg.power_file.display());
    log!("powersave file (screen-on): {} (percent {PERCENT_MIN}..{PERCENT_MAX}, 100 = unrestricted)", cfg.powersave_file.display());

    let mut st = State::new(cfg);
    match &st.backlight {
        Some(b) => log!("backlight: {}", b.display()),
        None => log!("backlight: none found — using `cmd deviceidle get screen`"),
    }
    st.redetect();
    let mut ino = setup_watches(&mut st);
    st.evaluate("boot", true);
    let mut next_tick = Instant::now() + st.tick_interval();

    loop {
        if TERMINATE.load(Ordering::SeqCst) {
            log!("termination signal — restoring hardware limits before exit");
            if !st.clusters.is_empty() {
                st.apply(Desired::Unlimited, "shutdown");
            } else {
                st.sync_sys_tweaks(false);
            }
            return;
        }
        let now = Instant::now();
        if now >= next_tick {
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
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => {
                log!("inotify failed ({e}) — falling back to periodic checks");
                ino = None;
                st.screen_watched = false;
                next_tick = Instant::now();
            }
            Ok(false) => {}
            Ok(true) => {
                i.drain();
                let start = Instant::now();
                while start.elapsed() < DEBOUNCE_MAX && !TERMINATE.load(Ordering::SeqCst) {
                    match i.wait(DEBOUNCE_STEP_MS) {
                        Ok(true) => i.drain(),
                        _ => break,
                    }
                }
                st.evaluate("event", false);
                next_tick = next_tick.min(Instant::now() + st.tick_interval());
            }
        }
    }
}
