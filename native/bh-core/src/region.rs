//! Hardened Philippines region lock (compiled through Amice LLVM obfuscation).
//!
//! Primary trigger: system timezone == Asia/Manila (no GPS, no location perm, no network).
//! Supporting signal: Philippine locale/country when timezone is absent or generic UTC+8.
//! Zero plaintext timezone/region strings in the binary — comparisons use salted SHA-256.

use crate::hash::Sha256;
use zeroize::Zeroize;

use crate::obf::{ct_eq_32, opaque_u64};
use crate::sys;

const TZ_SALT: [u8; 16] = [
    0x7A, 0x4E, 0x19, 0xC2, 0x08, 0xF5, 0x3B, 0x61,
    0xD0, 0xA4, 0x82, 0xE7, 0x5C, 0x91, 0xF3, 0x06,
];

// Precomputed salted SHA-256 digests (no plaintext "Asia/Manila", "Manila", "Philippines", "PH")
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
const H_COUNTRY: [u8; 32] = [
    0x26, 0xA5, 0xCC, 0xE1, 0xA1, 0xF4, 0x7A, 0x41,
    0xCB, 0x63, 0x38, 0xDB, 0x15, 0xBC, 0x06, 0xCB,
    0x4D, 0xF8, 0xDC, 0xA2, 0x8D, 0xCF, 0x82, 0xA6,
    0x36, 0xE4, 0xF4, 0x39, 0xF5, 0x94, 0x8F, 0x05,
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
    h.update(input);
    let raw = h.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&raw);
    out
}

#[inline(never)]
fn normalize_lower(src: &[u8], dst: &mut [u8]) -> usize {
    let mut s = 0usize;
    let mut e = src.len();
    while s < e && (src[s] <= b' ' || src[s] == b':') {
        s += 1;
    }
    while e > s && src[e - 1] <= b' ' {
        e -= 1;
    }
    let len = (e - s).min(dst.len());
    let mut i = 0;
    while i < len {
        let b = src[s + i];
        dst[i] = if b >= b'A' && b <= b'Z' { b + 32 } else { b };
        i += 1;
    }
    len
}

#[inline(never)]
fn read_system_tz(out: &mut [u8; 96]) -> usize {
    // 1. Android system property persist.sys.timezone (primary on Android)
    let prop = crate::zbytes!(b"persist.sys.timezone\0");
    let n = sys::android_prop_get(prop.as_bytes(), out);
    if n > 0 {
        return n;
    }
    // 2. Process TZ environment variable
    let tz_key = crate::zbytes!(b"TZ");
    if let Some(n) = sys::read_proc_env(tz_key.as_bytes(), out) {
        if n > 0 {
            return n;
        }
    }
    // 3. /etc/timezone
    let etc_tz = crate::zbytes!(b"/etc/timezone\0");
    if let Some(n) = sys::read_small_file(etc_tz.as_bytes(), out) {
        if n > 0 {
            return n;
        }
    }
    // 4. /etc/localtime symlink target (e.g. /usr/share/zoneinfo/Asia/Manila)
    let localtime = crate::zbytes!(b"/etc/localtime\0");
    let n = sys::readlink_path(localtime.as_bytes(), out);
    if n > 0 {
        return (n as usize).min(out.len());
    }
    0
}

#[inline(never)]
fn locale_is_restricted_country() -> bool {
    let mut buf = [0u8; 96];
    let mut norm = [0u8; 96];
    let mut matched = false;

    let props: [&[u8]; 3] = [
        &*obfstr::obfbytes!(b"persist.sys.country\0"),
        &*obfstr::obfbytes!(b"persist.sys.locale\0"),
        &*obfstr::obfbytes!(b"ro.product.locale\0"),
    ];

    for p in props {
        buf.zeroize();
        let n = sys::android_prop_get(p, &mut buf);
        if n > 0 && check_locale_bytes(&buf[..n], &mut norm) {
            matched = true;
            break;
        }
    }

    if !matched {
        let keys: [&[u8]; 2] = [
            &*obfstr::obfbytes!(b"LC_ALL"),
            &*obfstr::obfbytes!(b"LANG"),
        ];
        for k in keys {
            buf.zeroize();
            if let Some(n) = sys::read_proc_env(k, &mut buf) {
                if n > 0 && check_locale_bytes(&buf[..n], &mut norm) {
                    matched = true;
                    break;
                }
            }
        }
    }

    buf.zeroize();
    norm.zeroize();
    matched
}

#[inline(never)]
fn check_locale_bytes(raw: &[u8], norm: &mut [u8; 96]) -> bool {
    // Strip encoding suffix (.UTF-8) if present
    let mut cut = raw.len();
    for (i, &b) in raw.iter().enumerate() {
        if b == b'.' || b == b'@' {
            cut = i;
            break;
        }
    }
    let len = normalize_lower(&raw[..cut], norm);
    if len == 0 {
        return false;
    }
    // Either bare 2-letter country ("ph") or trailing segment after '-' / '_' ("en-ph", "fil_ph")
    let seg = if let Some(pos) = norm[..len].iter().rposition(|&b| b == b'-' || b == b'_') {
        &norm[pos + 1..len]
    } else {
        &norm[..len]
    };
    let mut d = salted_digest(seg);
    let eq = ct_eq_32(&d, &H_COUNTRY);
    d.zeroize();
    eq
}

/// Returns `true` if the device is in the restricted region (Philippines).
/// Accepts optional caller-supplied timezone override (used when Kotlin passes
/// `TimeZone.getDefault().id` into JNI, still cross-checked against native props).
#[inline(never)]
pub fn is_region_locked(extra_tz: Option<&[u8]>) -> bool {
    let mut raw = [0u8; 96];
    let mut norm = [0u8; 96];

    let n = read_system_tz(&mut raw);
    let locked = if n > 0 {
        eval_tz_bytes(&raw[..n], &mut norm)
    } else if let Some(ext) = extra_tz {
        if !ext.is_empty() {
            eval_tz_bytes(ext, &mut norm)
        } else {
            locale_is_restricted_country()
        }
    } else {
        locale_is_restricted_country()
    };

    // Also evaluate caller-supplied TZ if provided so neither source can be bypassed
    let extra_locked = match extra_tz {
        Some(ext) if !ext.is_empty() => eval_tz_bytes(ext, &mut norm),
        _ => false,
    };

    raw.zeroize();
    norm.zeroize();

    let state = (opaque_u64(locked as u64) | opaque_u64(extra_locked as u64)) & 1;
    state != 0
}

#[inline(never)]
fn eval_tz_bytes(raw: &[u8], norm: &mut [u8; 96]) -> bool {
    let len = normalize_lower(raw, norm);
    if len == 0 {
        return locale_is_restricted_country();
    }
    let s = &norm[..len];

    // Check full normalized string against asia/manila & philippines
    let mut full_d = salted_digest(s);
    let direct = ct_eq_32(&full_d, &H_PRIMARY_TZ) || ct_eq_32(&full_d, &H_ALT_NAME);
    let generic_utc8 = ct_eq_32(&full_d, &H_GEN_GMT8_A)
        || ct_eq_32(&full_d, &H_GEN_GMT8_B)
        || ct_eq_32(&full_d, &H_GEN_GMT8_C);
    full_d.zeroize();

    if direct {
        return true;
    }

    // Check last path component (handles /usr/share/zoneinfo/Asia/Manila)
    if let Some(pos) = s.iter().rposition(|&b| b == b'/') {
        let mut tail_d = salted_digest(&s[pos + 1..]);
        let tail_hit = ct_eq_32(&tail_d, &H_CITY_SUFFIX);
        tail_d.zeroize();
        if tail_hit {
            return true;
        }
    }

    // Generic UTC+8 without city: use locale as supporting signal
    if generic_utc8 {
        return locale_is_restricted_country();
    }

    false
}
