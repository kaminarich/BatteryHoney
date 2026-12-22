//! Shared thin glue for hardened daemons: zeroizing per-string decryption,
//! dynamic dlsym resolution, stdin launch handshake, HMAC-authenticated config
//! reader, and FFI wrappers to LLVM-obfuscated `libbh_core_obf.a`.

use std::ffi::CString;
use std::fs;
use std::io::{self, Write};
use std::ops::Deref;
use std::os::raw::{c_char, c_int, c_short, c_void};
use std::os::unix::ffi::OsStrExt;
#[cfg(all(target_os = "android", not(feature = "test_harness")))]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use zeroize::Zeroize;

pub use obfstr;

pub mod d_byp;
pub mod d_cpu;
pub mod d_cut;

#[cfg(target_os = "android")]
pub type NfdsT = u32;
#[cfg(not(target_os = "android"))]
pub type NfdsT = std::os::raw::c_ulong;

#[repr(C)]
pub struct PollFd {
    pub fd: c_int,
    pub events: c_short,
    pub revents: c_short,
}

pub const IN_NONBLOCK: c_int = 0o4000;
pub const IN_CLOEXEC: c_int = 0o2000000;
pub const IN_MODIFY: u32 = 0x0000_0002;
pub const IN_CLOSE_WRITE: u32 = 0x0000_0008;
pub const IN_MOVED_TO: u32 = 0x0000_0080;
pub const IN_CREATE: u32 = 0x0000_0100;
pub const IN_DELETE: u32 = 0x0000_0200;

pub const POLLIN: c_short = 0x001;
pub const POLLERR: c_short = 0x008;
pub const POLLHUP: c_short = 0x010;
pub const POLLNVAL: c_short = 0x020;

pub const SIGINT: c_int = 2;
pub const SIGTERM: c_int = 15;

pub const BIN_ID_CPU: u8 = 1;
pub const BIN_ID_AUTOCUT: u8 = 2;
pub const BIN_ID_BYPASS: u8 = 3;

pub const EXIT_REGION_LOCKED: i32 = 77;
pub const EXIT_SECURITY_REFUSED: i32 = 78;

extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;

    fn bh_op_01(
        bin_id: u8,
        apk_path_nul: *const u8,
        apk_path_len: usize,
        k_install_ptr: *const u8,
        ts_secs: u64,
        token_ptr: *const u8,
        out_cfg_key: *mut u8,
    ) -> i32;
    fn bh_op_02(extra_tz: *const u8, extra_tz_len: usize) -> i32;
    fn bh_op_06(
        cfg_key_ptr: *const u8,
        name_ptr: *const u8,
        name_len: usize,
        val_ptr: *const u8,
        val_len: usize,
        tag16_ptr: *const u8,
    ) -> i32;
    fn bh_op_10(raw: i64) -> u32;
    fn bh_op_11(
        hw_min: u64,
        hw_max: u64,
        steps_ptr: *const u64,
        steps_len: usize,
        pct: u32,
        out_target: *mut u64,
        out_chosen: *mut u64,
    );
    fn bh_op_12(hw_max: u64, lowest: u64, highest: u64, tier_count: usize) -> u8;
    fn bh_op_13(
        restoring: u8,
        pct: u32,
        hw_min: u64,
        hw_max: u64,
        chosen: u64,
        out_k0: *mut u8,
        out_v0: *mut u64,
        out_k1: *mut u8,
        out_v1: *mut u64,
    );
    fn bh_op_14(
        has_min: u8,
        rmin: u64,
        has_max: u8,
        rmax: u64,
        want_min: u64,
        want_max: u64,
        hw_max: u64,
        allow_snap: u8,
        restoring: u8,
    ) -> u8;
    fn bh_op_15(
        mode_on: u8,
        screen_state: u8,
        standby_pct: u32,
        screen_on_pct: u32,
        has_screen_on: u8,
    ) -> u64;
    fn bh_op_16(target: u32, capacity: u32, currently_cut: u8) -> u64;
    fn bh_op_17(abs_ua: i64) -> u8;
    fn bh_op_18(path_ptr: *const u8, path_len: usize) -> u8;
    fn bh_op_19(kind: u32) -> u64;
    fn bh_op_20(path_nul: *const u8, path_len: usize, mode: u32) -> i32;
    fn bh_op_21() -> u32;
    fn bh_op_22() -> i32;
}

/// Decrypted string that volatile-zeroizes its backing allocation on Drop.
pub struct ZeroStr(String);

impl ZeroStr {
    #[inline(always)]
    pub fn new(s: String) -> Self {
        Self(s)
    }

    #[inline(always)]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Deref for ZeroStr {
    type Target = str;
    #[inline(always)]
    fn deref(&self) -> &str {
        &self.0
    }
}

impl AsRef<Path> for ZeroStr {
    #[inline(always)]
    fn as_ref(&self) -> &Path {
        Path::new(&self.0)
    }
}

impl Drop for ZeroStr {
    #[inline(never)]
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// Decrypts a string literal at point of use with a unique per-site compile-time key
/// and automatically zeroizes the buffer when it drops.
#[macro_export]
macro_rules! zs {
    ($lit:literal) => {
        $crate::ZeroStr::new($crate::obfstr::obfstring!($lit))
    };
}

/// Emits an opaque minimal numeric status code (zero human-readable banners/paths).
#[inline(never)]
pub fn emit_code(code: u8, detail: u64) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{:02x}:{:x}", code, detail);
}

#[inline(never)]
unsafe fn resolve_sym(name_nul: &[u8]) -> *mut c_void {
    dlsym(std::ptr::null_mut(), name_nul.as_ptr() as *const c_char)
}

#[inline(never)]
pub fn dyn_signal(signum: c_int, handler: extern "C" fn(c_int)) {
    let mut sym = *obfstr::obfbytes!(b"signal\0");
    unsafe {
        let ptr = resolve_sym(&sym);
        sym.zeroize();
        if !ptr.is_null() {
            let f: extern "C" fn(c_int, extern "C" fn(c_int)) -> usize = std::mem::transmute(ptr);
            f(signum, handler);
        }
    }
}

#[inline(never)]
pub fn dyn_inotify_init1(flags: c_int) -> c_int {
    let mut sym = *obfstr::obfbytes!(b"inotify_init1\0");
    unsafe {
        let ptr = resolve_sym(&sym);
        sym.zeroize();
        if ptr.is_null() {
            return -1;
        }
        let f: extern "C" fn(c_int) -> c_int = std::mem::transmute(ptr);
        f(flags)
    }
}

#[inline(never)]
pub fn dyn_inotify_add_watch(fd: c_int, path: &Path, mask: u32) -> c_int {
    let Ok(c) = CString::new(path.as_os_str().as_bytes()) else {
        return -1;
    };
    let mut sym = *obfstr::obfbytes!(b"inotify_add_watch\0");
    unsafe {
        let ptr = resolve_sym(&sym);
        sym.zeroize();
        if ptr.is_null() {
            return -1;
        }
        let f: extern "C" fn(c_int, *const c_char, u32) -> c_int = std::mem::transmute(ptr);
        f(fd, c.as_ptr(), mask)
    }
}

#[inline(never)]
pub fn dyn_poll(fds: *mut PollFd, nfds: NfdsT, timeout: c_int) -> c_int {
    let mut sym = *obfstr::obfbytes!(b"poll\0");
    unsafe {
        let ptr = resolve_sym(&sym);
        sym.zeroize();
        if ptr.is_null() {
            return -1;
        }
        let f: extern "C" fn(*mut PollFd, NfdsT, c_int) -> c_int = std::mem::transmute(ptr);
        f(fds, nfds, timeout)
    }
}

#[inline(never)]
pub fn dyn_read(fd: c_int, buf: &mut [u8]) -> isize {
    let mut sym = *obfstr::obfbytes!(b"read\0");
    unsafe {
        let ptr = resolve_sym(&sym);
        sym.zeroize();
        if ptr.is_null() {
            return -1;
        }
        let f: extern "C" fn(c_int, *mut c_void, usize) -> isize = std::mem::transmute(ptr);
        f(fd, buf.as_mut_ptr() as *mut c_void, buf.len())
    }
}

#[inline(never)]
pub fn dyn_close(fd: c_int) {
    let mut sym = *obfstr::obfbytes!(b"close\0");
    unsafe {
        let ptr = resolve_sym(&sym);
        sym.zeroize();
        if !ptr.is_null() {
            let f: extern "C" fn(c_int) -> c_int = std::mem::transmute(ptr);
            f(fd);
        }
    }
}

#[inline(never)]
pub fn chmod_path(p: &Path, mode: u32) {
    let mut bytes = p.as_os_str().as_bytes().to_vec();
    bytes.push(0);
    unsafe { bh_op_20(bytes.as_ptr(), bytes.len(), mode) };
    bytes.zeroize();
}

#[inline(never)]
pub fn geteuid() -> u32 {
    unsafe { bh_op_21() }
}

fn hex_decode(hex: &[u8], out: &mut [u8]) -> bool {
    if hex.len() != out.len() * 2 {
        return false;
    }
    let val = |b: u8| -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    };
    for i in 0..out.len() {
        let Some(hi) = val(hex[i * 2]) else { return false };
        let Some(lo) = val(hex[i * 2 + 1]) else { return false };
        out[i] = (hi << 4) | lo;
    }
    true
}

/// Reads the 4-line launch handshake from stdin (with 1500ms timeout) so an
/// extracted binary run standalone immediately refuses and exits.
fn read_handshake_stdin() -> Option<String> {
    let mut pfd = PollFd { fd: 0, events: POLLIN, revents: 0 };
    let r = dyn_poll(&mut pfd, 1, 1500);
    if r <= 0 || (pfd.revents & POLLIN) == 0 {
        return None;
    }
    let mut buf = [0u8; 1024];
    let mut acc = Vec::with_capacity(512);
    let mut newlines = 0usize;
    for _ in 0..16 {
        let n = dyn_read(0, &mut buf);
        if n <= 0 {
            break;
        }
        let slice = &buf[..n as usize];
        acc.extend_from_slice(slice);
        newlines += slice.iter().filter(|&&b| b == b'\n').count();
        if newlines >= 4 || acc.len() >= 1024 {
            break;
        }
        let r2 = dyn_poll(&mut pfd, 1, 200);
        if r2 <= 0 {
            break;
        }
    }
    buf.zeroize();
    dyn_close(0);
    let s = String::from_utf8(acc).ok()?;
    Some(s)
}

/// Daemon startup gate: authenticates launch handshake, self ELF .text seal,
/// anti-debug/Frida, region lock, and APK signing cert + DEX integrity.
/// Returns 32-byte derived config authentication key on success.
#[inline(never)]
pub fn startup_gate(bin_id: u8) -> Result<[u8; 32], i32> {
    bh_hash::anchor();
    #[cfg(feature = "test_harness")]
    {
        if std::env::var("BH_TEST_BYPASS_GATE").ok().as_deref() == Some("1") {
            let st = check_periodic_gate();
            if st != 0 {
                return Err(st);
            }
            return Ok([0x5Au8; 32]);
        }
    }

    // Check region & anti-debug early before reading stdin
    let pre = check_periodic_gate();
    if pre != 0 {
        return Err(pre);
    }

    let mut raw = read_handshake_stdin().ok_or(5)?;
    let mut lines = raw.lines();
    let apk_path = lines.next().unwrap_or("").trim().to_string();
    let files_dir = lines.next().unwrap_or("").trim().to_string();
    let ts_str = lines.next().unwrap_or("").trim().to_string();
    let tok_hex = lines.next().unwrap_or("").trim().to_string();
    raw.zeroize();

    if apk_path.is_empty() || files_dir.is_empty() || ts_str.is_empty() || tok_hex.len() != 64 {
        return Err(5);
    }
    let ts: u64 = ts_str.parse().map_err(|_| 5)?;
    let mut token = [0u8; 32];
    if !hex_decode(tok_hex.as_bytes(), &mut token) {
        return Err(5);
    }

    // Read per-install secret K_install from app-private files_dir/.bh_k
    let kfile = PathBuf::from(&files_dir).join(zs!(".bh_k").as_str());
    #[cfg(all(target_os = "android", not(feature = "test_harness")))]
    {
        // Verify .bh_k is not world-readable and is owned by the same UID as files_dir
        let meta_dir = fs::metadata(&files_dir).map_err(|_| 5)?;
        let meta_key = fs::metadata(&kfile).map_err(|_| 5)?;
        if meta_dir.uid() != meta_key.uid() || (meta_key.mode() & 0o077) != 0 {
            token.zeroize();
            return Err(5);
        }
    }
    let mut k_bytes = fs::read(&kfile).map_err(|_| 5)?;
    if k_bytes.len() != 32 {
        k_bytes.zeroize();
        token.zeroize();
        return Err(5);
    }
    let mut k_inst = [0u8; 32];
    k_inst.copy_from_slice(&k_bytes);
    k_bytes.zeroize();

    let mut apk_nul = apk_path.into_bytes();
    apk_nul.push(0);
    let mut cfg_key = [0u8; 32];
    let rc = unsafe {
        bh_op_01(
            bin_id,
            apk_nul.as_ptr(),
            apk_nul.len(),
            k_inst.as_ptr(),
            ts,
            token.as_ptr(),
            cfg_key.as_mut_ptr(),
        )
    };
    apk_nul.zeroize();
    k_inst.zeroize();
    token.zeroize();

    if rc == 0 {
        #[cfg(all(target_os = "android", not(feature = "test_harness")))]
        {
            // Immediately unlink ephemeral binary from /data/local/tmp/BatteryHoney/bin/
            // so zero plaintext ELF stays on disk while the daemon runs.
            let _ = unsafe { bh_op_22() };
            write_pid(bin_id);
        }
        Ok(cfg_key)
    } else {
        cfg_key.zeroize();
        Err(rc)
    }
}

#[cfg(all(target_os = "android", not(feature = "test_harness")))]
#[inline(never)]
fn pid_file_path(bin_id: u8) -> PathBuf {
    let dir = zs!("/data/local/tmp/BatteryHoney/logs");
    let mut name = String::from(".p");
    name.push_str(&bin_id.to_string());
    PathBuf::from(dir.as_str()).join(name)
}

#[cfg(all(target_os = "android", not(feature = "test_harness")))]
#[inline(never)]
fn write_pid(bin_id: u8) {
    let p = pid_file_path(bin_id);
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(&p, std::process::id().to_string());
}

#[inline(never)]
pub fn clear_pid(_bin_id: u8) {
    #[cfg(all(target_os = "android", not(feature = "test_harness")))]
    {
        let _ = fs::remove_file(pid_file_path(_bin_id));
    }
}

/// Periodic runtime gate: returns 0 if OK, 1 if region-locked, 2 if debug/Frida detected.
#[inline(never)]
pub fn check_periodic_gate() -> i32 {
    unsafe { bh_op_02(std::ptr::null(), 0) }
}

/// Reads and verifies an HMAC-authenticated config file (`<value>.<32-hex-hmac>`).
/// Returns None if file is missing, unreadable, malformed, or fails HMAC verification.
#[inline(never)]
pub fn read_auth_config(cfg_key: &[u8; 32], path: &Path, name: &str) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();

    #[cfg(feature = "test_harness")]
    {
        if std::env::var("BH_TEST_UNSIGNED").ok().as_deref() == Some("1") {
            return Some(trimmed.to_string());
        }
    }

    let (val, hex_tag) = trimmed.rsplit_once('.')?;
    if hex_tag.len() != 32 {
        return None;
    }
    let mut tag = [0u8; 16];
    if !hex_decode(hex_tag.as_bytes(), &mut tag) {
        return None;
    }
    let ok = unsafe {
        bh_op_06(
            cfg_key.as_ptr(),
            name.as_ptr(),
            name.len(),
            val.as_ptr(),
            val.len(),
            tag.as_ptr(),
        )
    };
    tag.zeroize();
    if ok == 1 {
        Some(val.to_string())
    } else {
        None
    }
}

// ── Obfuscated core engine wrappers ──────────────────────────────────────

pub fn clamp_percent(raw: i64) -> u32 {
    unsafe { bh_op_10(raw) }
}

pub fn choose_limit(hw_min: u64, hw_max: u64, steps: &[u64], pct: u32) -> (u64, u64) {
    let mut target = 0u64;
    let mut chosen = 0u64;
    unsafe {
        bh_op_11(hw_min, hw_max, steps.as_ptr(), steps.len(), pct, &mut target, &mut chosen);
    }
    (target, chosen)
}

pub fn classify_role(hw_max: u64, lowest: u64, highest: u64, tier_count: usize) -> u8 {
    unsafe { bh_op_12(hw_max, lowest, highest, tier_count) }
}

pub fn write_order(restoring: bool, pct: u32, hw_min: u64, hw_max: u64, chosen: u64) -> [(u8, u64); 2] {
    let (mut k0, mut v0, mut k1, mut v1) = (0u8, 0u64, 0u8, 0u64);
    unsafe {
        bh_op_13(if restoring { 1 } else { 0 }, pct, hw_min, hw_max, chosen, &mut k0, &mut v0, &mut k1, &mut v1);
    }
    [(k0, v0), (k1, v1)]
}

pub fn judge_verify(
    rmin: Option<u64>,
    rmax: Option<u64>,
    want_min: u64,
    want_max: u64,
    hw_max: u64,
    allow_snap: bool,
    restoring: bool,
) -> u8 {
    unsafe {
        bh_op_14(
            if rmin.is_some() { 1 } else { 0 },
            rmin.unwrap_or(0),
            if rmax.is_some() { 1 } else { 0 },
            rmax.unwrap_or(0),
            want_min,
            want_max,
            hw_max,
            if allow_snap { 1 } else { 0 },
            if restoring { 1 } else { 0 },
        )
    }
}

pub fn decide_cpu_mode(mode_on: bool, screen: Option<bool>, standby_pct: u32, screen_on_pct: u32, has_screen_on: bool) -> (u8, u32) {
    let ss = match screen {
        Some(false) => 0u8,
        Some(true) => 1u8,
        None => 2u8,
    };
    let packed = unsafe {
        bh_op_15(if mode_on { 1 } else { 0 }, ss, standby_pct, screen_on_pct, if has_screen_on { 1 } else { 0 })
    };
    ((packed & 0x3) as u8, ((packed >> 8) & 0xFF) as u32)
}

pub fn decide_autocut(target: u32, capacity: u32, currently_cut: bool) -> (u8, c_int) {
    let packed = unsafe { bh_op_16(target, capacity, if currently_cut { 1 } else { 0 }) };
    ((packed & 0x3) as u8, ((packed >> 8) & 0xFF_FFFF) as c_int)
}

pub fn is_current_stopped(abs_ua: i64) -> bool {
    unsafe { bh_op_17(abs_ua) != 0 }
}

pub fn classify_charge_path(path: &str) -> u8 {
    unsafe { bh_op_18(path.as_ptr(), path.len()) }
}

pub fn runtime_const(kind: u32) -> u64 {
    unsafe { bh_op_19(kind) }
}
