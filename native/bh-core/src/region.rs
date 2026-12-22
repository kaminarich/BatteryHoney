//! Multi-signal, cryptographically entangled Philippines region lock
//! (compiled through Amice LLVM-20 CFF/BCF/MBA/Indirect-Branch passes).
//!
//! Signals (all offline, zero GPS, zero location permission, zero network):
//!   1. Primary timezone: extra_tz, persist.sys.timezone, TZ, /etc/timezone,
//!      /etc/localtime symlink target, and /etc/localtime TZif v2 footer (PST-8).
//!   2. Live cell tower anti-spoof: gsm.operator.numeric (MCC 515) and
//!      gsm.operator.iso-country (ph) — blocks timezone spoofing while physically in PH.
//!   3. Installed SIM anti-airplane-spoof: gsm.sim.operator.numeric (515) and
//!      gsm.sim.operator.iso-country (ph) when not roaming on a foreign tower.
//!   4. Supporting locale: persist.sys.locale / ro.product.locale / ro.csc.countryiso_code /
//!      LC_ALL / LANG (PH / fil / tl) when TZ is missing or generic UTC+8.
//!
//! Zero plaintext target strings or property names in the binary.
//! Produces a 32-byte cryptographic binding digest (`R_mix`) entangled into key derivation
//! and asset decryption so patching a single `if locked` branch still fails MAC verification.

use crate::hash::Sha256;
use zeroize::Zeroize;

use crate::obf::{ct_eq_32, opaque_u64, ZBuf};
use crate::sys;

const TZ_SALT: [u8; 16] = [
    0x7A, 0x4E, 0x19, 0xC2, 0x08, 0xF5, 0x3B, 0x61,
    0xD0, 0xA4, 0x82, 0xE7, 0x5C, 0x91, 0xF3, 0x06,
];

const BIND_SALT: [u8; 16] = [
    0x31, 0xC9, 0x8E, 0x44, 0xA2, 0x17, 0xF0, 0x6B,
    0x59, 0xD3, 0x20, 0x7E, 0x94, 0x0C, 0xB6, 0x55,
];

// Precomputed salted SHA-256 digests (zero plaintext region/timezone/MCC strings)
const H_PRIMARY_TZ: [u8; 32] = [
    0x52, 0x0D, 0x7C, 0x09, 0x8F, 0x8A, 0x46, 0xD8,
    0x28, 0xD2, 0x6D, 0x55, 0x63, 0x02, 0x2D, 0xFE,
    0x0C, 0x45, 0xF8, 0x6E, 0x31, 0x5D, 0x5D, 0xAD,
    0x69, 0x2E, 0xD2, 0x07, 0xDB, 0xBA, 0x50, 0x20,
];
const H_CITY_SUFFIX: [u8; 32] = [
    0x08, 0x70, 0x7A, 0x2D, 0x58, 0xA7, 0x70, 0x7C,
    0xBD, 0x98, 0x9A, 0x09, 0x65, 0xB5, 0xFA, 0x91,
    0xF5, 0x4E, 0x15, 0x22, 0x87, 0xBE, 0x8B, 0x0D,
    0xC0, 0x63, 0x52, 0xA4, 0x97, 0x4F, 0xCF, 0x71,
];
const H_ALT_NAME: [u8; 32] = [
    0x3C, 0xDB, 0xE2, 0xC7, 0x18, 0x65, 0x6C, 0x59,
    0x02, 0xFC, 0x64, 0x0F, 0x87, 0x84, 0x32, 0x7C,
    0x69, 0x97, 0x94, 0x38, 0xBA, 0xA8, 0x06, 0x4E,
    0xDD, 0xCF, 0x33, 0x64, 0xFF, 0xA9, 0x0C, 0xF4,
];
const H_TZIF_MANILA: [u8; 32] = [
    0x2E, 0x29, 0xB6, 0x7D, 0xD9, 0xDA, 0x24, 0x45,
    0x5A, 0xB2, 0x2E, 0xE2, 0x45, 0xB0, 0xEA, 0x0D,
    0xE7, 0xFB, 0x39, 0x86, 0xC7, 0x03, 0x99, 0x0E,
    0x2B, 0xAE, 0x40, 0x2D, 0xA4, 0xA4, 0x8F, 0xC0,
];
const H_MCC_PH: [u8; 32] = [
    0x13, 0xA4, 0xAB, 0x4B, 0xD5, 0x03, 0x48, 0x63,
    0x2C, 0x0E, 0x94, 0x5D, 0x96, 0x26, 0x42, 0x50,
    0x8B, 0x56, 0x45, 0xD6, 0x9C, 0x74, 0x3A, 0xDA,
    0xEC, 0x69, 0x07, 0x6E, 0xCE, 0xF8, 0x87, 0x5E,
];
const H_COUNTRY: [u8; 32] = [
    0x26, 0xA5, 0xCC, 0xE1, 0xA1, 0xF4, 0x7A, 0x41,
    0xCB, 0x63, 0x38, 0xDB, 0x15, 0xBC, 0x06, 0xCB,
    0x4D, 0xF8, 0xDC, 0xA2, 0x8D, 0xCF, 0x82, 0xA6,
    0x36, 0xE4, 0xF4, 0x39, 0xF5, 0x94, 0x8F, 0x05,
];
const H_LANG_FIL: [u8; 32] = [
    0x45, 0x37, 0x29, 0x7E, 0x72, 0xF0, 0x08, 0x90,
    0xC3, 0xD6, 0x3F, 0x46, 0x98, 0x69, 0x25, 0x32,
    0xE3, 0x2C, 0xDC, 0x25, 0xFA, 0xAA, 0x8C, 0x79,
    0x2F, 0x42, 0x11, 0xA4, 0x73, 0x71, 0x1F, 0xCF,
];
const H_LANG_TL: [u8; 32] = [
    0x0D, 0x28, 0x89, 0xA2, 0x76, 0x0C, 0x40, 0x6A,
    0x8A, 0x4F, 0x7F, 0x43, 0x12, 0xEA, 0xF5, 0x93,
    0x73, 0x2E, 0x38, 0x8A, 0x98, 0x74, 0x12, 0xED,
    0xE1, 0x07, 0x1F, 0xED, 0xE8, 0x35, 0x3E, 0x1B,
];
const H_GEN_GMT8_A: [u8; 32] = [
    0xB0, 0xF0, 0xBC, 0x78, 0x34, 0x3A, 0xBA, 0x5F,
    0xC0, 0xC5, 0x62, 0x16, 0xAE, 0xA9, 0xEB, 0x02,
    0x3D, 0x66, 0x8B, 0x94, 0x9C, 0x72, 0x09, 0x53,
    0x6B, 0xD9, 0x11, 0x76, 0xFB, 0x32, 0x9A, 0x98,
];
const H_GEN_GMT8_B: [u8; 32] = [
    0x17, 0x4A, 0xA0, 0x28, 0x24, 0x8B, 0x70, 0x98,
    0xCD, 0x11, 0x18, 0xC3, 0x72, 0x57, 0xAC, 0x05,
    0x12, 0x0F, 0x43, 0xF1, 0x91, 0x68, 0x0D, 0x0B,
    0x85, 0xD7, 0xF6, 0xB3, 0xA8, 0x29, 0xAD, 0x0A,
];
const H_GEN_GMT8_C: [u8; 32] = [
    0xC9, 0x75, 0x6F, 0xC1, 0x63, 0xC9, 0x31, 0xA8,
    0xA7, 0x30, 0x3D, 0x1E, 0x93, 0x90, 0x81, 0x76,
    0xC7, 0x10, 0xAD, 0xBA, 0x10, 0x54, 0x4C, 0x95,
    0x9A, 0x92, 0xBA, 0xFF, 0x7E, 0xA2, 0x15, 0x91,
];

#[inline(never)]
fn salted_digest(input: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(&TZ_SALT);
    let mut norm = [0u8; 64];
    let mut len = 0usize;
    for &b in input {
        if b == 0 || b == b'\r' || b == b'\n' || b == b' ' || b == b'\t' {
            continue;
        }
        if len < norm.len() {
            let lb = if b >= b'A' && b <= b'Z' { b + 32 } else { b };
            norm[len] = lb;
            len += 1;
        }
    }
    h.update(&norm[..len]);
    norm.zeroize();
    h.finalize()
}

#[inline(never)]
fn trim_ascii(s: &[u8]) -> &[u8] {
    let mut a = 0;
    let mut b = s.len();
    while a < b && (s[a] == b' ' || s[a] == b'\t' || s[a] == b'\r' || s[a] == b'\n' || s[a] == 0) {
        a += 1;
    }
    while b > a && (s[b - 1] == b' ' || s[b - 1] == b'\t' || s[b - 1] == b'\r' || s[b - 1] == b'\n' || s[b - 1] == 0) {
        b -= 1;
    }
    &s[a..b]
}

#[inline(never)]
fn is_blocked_tz_str(raw: &[u8]) -> bool {
    let s = trim_ascii(raw);
    if s.is_empty() {
        return false;
    }
    let s = if s[0] == b':' { &s[1..] } else { s };
    let d_full = salted_digest(s);
    if ct_eq_32(&d_full, &H_PRIMARY_TZ) || ct_eq_32(&d_full, &H_ALT_NAME) {
        return true;
    }
    if let Some(pos) = s.iter().rposition(|&b| b == b'/') {
        let tail = &s[pos + 1..];
        let d_tail = salted_digest(tail);
        if ct_eq_32(&d_tail, &H_CITY_SUFFIX) || ct_eq_32(&d_tail, &H_ALT_NAME) {
            return true;
        }
        if let Some(p2) = s[..pos].iter().rposition(|&b| b == b'/') {
            let pair = &s[p2 + 1..];
            let d_pair = salted_digest(pair);
            if ct_eq_32(&d_pair, &H_PRIMARY_TZ) {
                return true;
            }
        }
    }
    false
}

#[inline(never)]
fn is_generic_utc8(raw: &[u8]) -> bool {
    let s = trim_ascii(raw);
    if s.is_empty() {
        return false;
    }
    let d = salted_digest(s);
    ct_eq_32(&d, &H_GEN_GMT8_A) || ct_eq_32(&d, &H_GEN_GMT8_B) || ct_eq_32(&d, &H_GEN_GMT8_C)
}

#[inline(never)]
fn is_ph_locale_str(raw: &[u8]) -> bool {
    let s = trim_ascii(raw);
    if s.is_empty() {
        return false;
    }
    // Strip encoding/modifier (.UTF-8, @...)
    let mut end = s.len();
    for (i, &b) in s.iter().enumerate() {
        if b == b'.' || b == b'@' {
            end = i;
            break;
        }
    }
    let core = &s[..end];
    if core.len() == 2 {
        let d = salted_digest(core);
        if ct_eq_32(&d, &H_COUNTRY) || ct_eq_32(&d, &H_LANG_TL) {
            return true;
        }
    }
    // Check language prefix (fil / tl) and region subtag (-PH / _PH)
    let mut start = 0usize;
    let mut seg_idx = 0usize;
    for i in 0..=core.len() {
        if i == core.len() || core[i] == b'-' || core[i] == b'_' {
            let seg = &core[start..i];
            if seg_idx == 0 && (seg.len() == 2 || seg.len() == 3) {
                let d = salted_digest(seg);
                if ct_eq_32(&d, &H_LANG_FIL) || ct_eq_32(&d, &H_LANG_TL) {
                    return true;
                }
            } else if seg_idx > 0 && seg.len() == 2 {
                let d = salted_digest(seg);
                if ct_eq_32(&d, &H_COUNTRY) {
                    return true;
                }
            }
            start = i + 1;
            seg_idx += 1;
        }
    }
    false
}

/// Checks comma-separated Android numeric operator list (e.g. "51502,51010").
/// Returns (has_any_valid_mcc, has_ph_mcc).
#[inline(never)]
fn scan_operator_numeric(raw: &[u8]) -> (bool, bool) {
    let mut has_any = false;
    let mut has_ph = false;
    let mut start = 0usize;
    for i in 0..=raw.len() {
        if i == raw.len() || raw[i] == b',' {
            let slot = trim_ascii(&raw[start..i]);
            if slot.len() >= 3 && slot[0].is_ascii_digit() && slot[1].is_ascii_digit() && slot[2].is_ascii_digit() {
                has_any = true;
                let d = salted_digest(&slot[..3]);
                if ct_eq_32(&d, &H_MCC_PH) {
                    has_ph = true;
                }
            }
            start = i + 1;
        }
    }
    (has_any, has_ph)
}

/// Checks comma-separated Android ISO country list (e.g. "ph," or "id,ph").
/// Returns (has_any_valid_iso, has_ph_iso).
#[inline(never)]
fn scan_operator_iso(raw: &[u8]) -> (bool, bool) {
    let mut has_any = false;
    let mut has_ph = false;
    let mut start = 0usize;
    for i in 0..=raw.len() {
        if i == raw.len() || raw[i] == b',' {
            let slot = trim_ascii(&raw[start..i]);
            if slot.len() == 2 && slot[0].is_ascii_alphabetic() && slot[1].is_ascii_alphabetic() {
                has_any = true;
                let d = salted_digest(slot);
                if ct_eq_32(&d, &H_COUNTRY) {
                    has_ph = true;
                }
            }
            start = i + 1;
        }
    }
    (has_any, has_ph)
}

#[inline(never)]
fn read_prop_or_test(prop_nul: &[u8], _test_env: &[u8], out: &mut [u8; 96]) -> usize {
    #[cfg(feature = "test_harness")]
    {
        if let Some(n) = sys::read_proc_env(_test_env, out) {
            if n > 0 {
                return n;
            }
        }
    }
    sys::android_prop_get(prop_nul, out)
}

/// Checks `/etc/localtime` TZif v2 trailing POSIX TZ string (`PST-8` for Manila).
#[inline(never)]
fn check_localtime_tzif() -> bool {
    let p_lt = crate::zbytes!(b"/etc/localtime\0");
    let fd = sys::open_ro(p_lt.as_bytes());
    if fd < 0 {
        return false;
    }
    let sz = sys::lseek_fd(fd, 0, sys::SEEK_END);
    if sz < 44 {
        sys::close_fd(fd);
        return false;
    }
    let read_off = if sz > 128 { (sz - 128) as i64 } else { 0 };
    let mut tail = [0u8; 128];
    let mut hit = false;
    if sys::lseek_fd(fd, read_off, sys::SEEK_SET) >= 0 {
        let n = sys::read_fd(fd, &mut tail);
        if n > 4 {
            let s = &tail[..n as usize];
            // Strip trailing newlines and grab last line (POSIX TZ footer in TZif v2/v3)
            let mut end = s.len();
            while end > 0 && (s[end - 1] == b'\n' || s[end - 1] == b'\r' || s[end - 1] == 0) {
                end -= 1;
            }
            let mut start = end;
            while start > 0 && s[start - 1] != b'\n' {
                start -= 1;
            }
            if end > start && (end - start) <= 24 {
                let d = salted_digest(&s[start..end]);
                if ct_eq_32(&d, &H_TZIF_MANILA) {
                    hit = true;
                }
            }
        }
    }
    sys::close_fd(fd);
    tail.zeroize();
    hit
}

#[inline(never)]
fn check_supporting_locale() -> bool {
    let mut buf = [0u8; 96];

    let p_loc = crate::zbytes!(b"persist.sys.locale\0");
    let n = sys::android_prop_get(p_loc.as_bytes(), &mut buf);
    if n > 0 && is_ph_locale_str(&buf[..n]) {
        buf.zeroize();
        return true;
    }

    let p_ploc = crate::zbytes!(b"ro.product.locale\0");
    let n = sys::android_prop_get(p_ploc.as_bytes(), &mut buf);
    if n > 0 && is_ph_locale_str(&buf[..n]) {
        buf.zeroize();
        return true;
    }

    let p_reg = crate::zbytes!(b"persist.sys.country\0");
    let n = sys::android_prop_get(p_reg.as_bytes(), &mut buf);
    if n > 0 && is_ph_locale_str(&buf[..n]) {
        buf.zeroize();
        return true;
    }

    let p_csc = crate::zbytes!(b"ro.csc.countryiso_code\0");
    let n = sys::android_prop_get(p_csc.as_bytes(), &mut buf);
    if n > 0 && is_ph_locale_str(&buf[..n]) {
        buf.zeroize();
        return true;
    }

    let k_lc = crate::zbytes!(b"LC_ALL");
    if let Some(n) = sys::read_proc_env(k_lc.as_bytes(), &mut buf) {
        if is_ph_locale_str(&buf[..n]) {
            buf.zeroize();
            return true;
        }
    }
    let k_lang = crate::zbytes!(b"LANG");
    if let Some(n) = sys::read_proc_env(k_lang.as_bytes(), &mut buf) {
        if is_ph_locale_str(&buf[..n]) {
            buf.zeroize();
            return true;
        }
    }

    buf.zeroize();
    false
}

/// Evaluates all region signals and returns `(is_locked, R_mix[32])`.
/// `R_mix` is cryptographically entangled into master key & asset decryption.
#[inline(never)]
pub fn region_binding(extra_tz: Option<&[u8]>) -> (bool, ZBuf<32>) {
    let mut trigger_mask: u8 = 0;
    let mut saw_any_tz = false;
    let mut saw_generic_utc8 = false;

    // 1. Caller-supplied Java timezone ID
    if let Some(tz) = extra_tz {
        if !trim_ascii(tz).is_empty() {
            saw_any_tz = true;
            if is_blocked_tz_str(tz) {
                trigger_mask |= 0x01;
            }
            if is_generic_utc8(tz) {
                saw_generic_utc8 = true;
            }
        }
    }

    // 2. Android system property persist.sys.timezone
    let mut prop = [0u8; 96];
    let p_tz = crate::zbytes!(b"persist.sys.timezone\0");
    let pn = sys::android_prop_get(p_tz.as_bytes(), &mut prop);
    if pn > 0 {
        saw_any_tz = true;
        if is_blocked_tz_str(&prop[..pn]) {
            trigger_mask |= 0x02;
        }
        if is_generic_utc8(&prop[..pn]) {
            saw_generic_utc8 = true;
        }
    }

    // 3. Process TZ environment variable
    let k_tz = crate::zbytes!(b"TZ");
    if let Some(en) = sys::read_proc_env(k_tz.as_bytes(), &mut prop) {
        if !trim_ascii(&prop[..en]).is_empty() {
            saw_any_tz = true;
            if is_blocked_tz_str(&prop[..en]) {
                trigger_mask |= 0x04;
            }
            if is_generic_utc8(&prop[..en]) {
                saw_generic_utc8 = true;
            }
        }
    }

    // 4. /etc/timezone
    let p_etctz = crate::zbytes!(b"/etc/timezone\0");
    if let Some(fn_len) = sys::read_small_file(p_etctz.as_bytes(), &mut prop) {
        if !trim_ascii(&prop[..fn_len]).is_empty() {
            saw_any_tz = true;
            if is_blocked_tz_str(&prop[..fn_len]) {
                trigger_mask |= 0x08;
            }
            if is_generic_utc8(&prop[..fn_len]) {
                saw_generic_utc8 = true;
            }
        }
    }

    // 5. /etc/localtime symlink target + TZif v2 POSIX footer (PST-8)
    let mut link_buf = [0u8; 160];
    let p_lt = crate::zbytes!(b"/etc/localtime\0");
    let ln = sys::readlink_path(p_lt.as_bytes(), &mut link_buf);
    if ln > 0 {
        let slice = &link_buf[..ln as usize];
        saw_any_tz = true;
        if is_blocked_tz_str(slice) {
            trigger_mask |= 0x10;
        }
    }
    if check_localtime_tzif() {
        trigger_mask |= 0x10;
    }
    link_buf.zeroize();

    // 6. Live cell tower anti-timezone-spoof (gsm.operator.numeric MCC 515 / iso-country ph)
    let mut has_live_tower = false;
    let p_op_num = crate::zbytes!(b"gsm.operator.numeric\0");
    let e_op_num = crate::zbytes!(b"BH_TEST_OP_NUM");
    let n_op = read_prop_or_test(p_op_num.as_bytes(), e_op_num.as_bytes(), &mut prop);
    if n_op > 0 {
        let (any_op, ph_op) = scan_operator_numeric(&prop[..n_op]);
        if any_op {
            has_live_tower = true;
        }
        if ph_op {
            trigger_mask |= 0x20;
        }
    }
    let p_op_iso = crate::zbytes!(b"gsm.operator.iso-country\0");
    let e_op_iso = crate::zbytes!(b"BH_TEST_OP_ISO");
    let n_oi = read_prop_or_test(p_op_iso.as_bytes(), e_op_iso.as_bytes(), &mut prop);
    if n_oi > 0 {
        let (any_iso, ph_iso) = scan_operator_iso(&prop[..n_oi]);
        if any_iso {
            has_live_tower = true;
        }
        if ph_iso {
            trigger_mask |= 0x20;
        }
    }

    // 7. Installed SIM anti-airplane-spoof: PH SIM locks whenever NOT connected to a foreign tower
    let mut has_ph_sim = false;
    let p_sim_num = crate::zbytes!(b"gsm.sim.operator.numeric\0");
    let e_sim_num = crate::zbytes!(b"BH_TEST_SIM_NUM");
    let n_sn = read_prop_or_test(p_sim_num.as_bytes(), e_sim_num.as_bytes(), &mut prop);
    if n_sn > 0 {
        let (_, ph_sim) = scan_operator_numeric(&prop[..n_sn]);
        if ph_sim {
            has_ph_sim = true;
        }
    }
    let p_sim_iso = crate::zbytes!(b"gsm.sim.operator.iso-country\0");
    let e_sim_iso = crate::zbytes!(b"BH_TEST_SIM_ISO");
    let n_si = read_prop_or_test(p_sim_iso.as_bytes(), e_sim_iso.as_bytes(), &mut prop);
    if n_si > 0 {
        let (_, ph_sim) = scan_operator_iso(&prop[..n_si]);
        if ph_sim {
            has_ph_sim = true;
        }
    }
    if has_ph_sim && (!has_live_tower || saw_generic_utc8) {
        trigger_mask |= 0x40;
    }

    prop.zeroize();

    // 8. Supporting locale signal (only when TZ is missing or generic UTC+8)
    if (!saw_any_tz || saw_generic_utc8) && check_supporting_locale() {
        trigger_mask |= 0x80;
    }

    let locked = opaque_u64(trigger_mask as u64) != 0;
    let state_tag: u8 = if locked { 0x99 } else { 0x42 };

    let mut h = Sha256::new();
    h.update(&BIND_SALT);
    h.update(&[state_tag, trigger_mask]);
    let digest = h.finalize();

    (locked, ZBuf::new(digest))
}

#[inline(never)]
pub fn is_region_locked(extra_tz: Option<&[u8]>) -> bool {
    let (locked, _mix) = region_binding(extra_tz);
    locked
}
