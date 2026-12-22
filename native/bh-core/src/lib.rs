#![no_std]

pub mod engine;
pub mod hash;
pub mod obf;
pub mod region;
pub mod shield;
pub mod sys;

use zeroize::Zeroize;

#[panic_handler]
fn on_panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

/// Opaque C-ABI exports consumed by the 3 hardened daemons and libbhguard.so.
/// All symbols are localized/stripped in final release artifacts.

/// Daemon startup gate: verifies self .text seal, anti-debug/Frida, region lock,
/// APK signing cert + DEX integrity, and launch token; outputs 32-byte derived config key.
/// Returns 0 on success, or opaque error status (1..=5).
#[no_mangle]
pub extern "C" fn bh_op_01(
    bin_id: u8,
    apk_path_nul: *const u8,
    apk_path_len: usize,
    k_install_ptr: *const u8,
    ts_secs: u64,
    token_ptr: *const u8,
    out_cfg_key: *mut u8,
) -> i32 {
    if !shield::verify_self_seal() {
        return shield::STATUS_TAMPER_SELF;
    }
    if !shield::check_anti_debug() {
        return shield::STATUS_DEBUG_DETECTED;
    }
    let (locked, r_mix) = region::region_binding(None);
    if locked {
        return shield::STATUS_REGION_LOCKED;
    }
    if apk_path_nul.is_null() || apk_path_len == 0 || k_install_ptr.is_null() || token_ptr.is_null() || out_cfg_key.is_null() {
        return shield::STATUS_AUTH_FAILED;
    }
    let path_slice = unsafe { core::slice::from_raw_parts(apk_path_nul, apk_path_len) };
    let mut cert_sha = [0u8; 32];
    let mut dex_sha = [0u8; 32];
    if !shield::verify_apk_and_dex(path_slice, &mut cert_sha, &mut dex_sha) {
        cert_sha.zeroize();
        dex_sha.zeroize();
        return shield::STATUS_TAMPER_APK;
    }
    let mut k_inst = [0u8; 32];
    let mut tok = [0u8; 32];
    unsafe {
        core::ptr::copy_nonoverlapping(k_install_ptr, k_inst.as_mut_ptr(), 32);
        core::ptr::copy_nonoverlapping(token_ptr, tok.as_mut_ptr(), 32);
    }
    let r_arr: &[u8; 32] = r_mix.as_bytes().try_into().unwrap_or(&[0u8; 32]);
    let master = shield::derive_master_key(&cert_sha, &dex_sha, &k_inst, r_arr);
    let m_arr: &[u8; 32] = master.as_bytes().try_into().unwrap_or(&[0u8; 32]);
    let ok = shield::verify_launch_token(m_arr, bin_id, ts_secs, &tok);
    if !ok {
        cert_sha.zeroize();
        dex_sha.zeroize();
        k_inst.zeroize();
        tok.zeroize();
        return shield::STATUS_AUTH_FAILED;
    }
    let cfg_k = shield::derive_cfg_key(m_arr, &k_inst);
    unsafe {
        core::ptr::copy_nonoverlapping(cfg_k.as_ptr(), out_cfg_key, 32);
    }
    cert_sha.zeroize();
    dex_sha.zeroize();
    k_inst.zeroize();
    tok.zeroize();
    shield::STATUS_OK
}

/// Periodic runtime gate: checks region lock + anti-debug. Returns 0 if OK.
#[no_mangle]
pub extern "C" fn bh_op_02(extra_tz: *const u8, extra_tz_len: usize) -> i32 {
    if !shield::check_anti_debug() {
        return shield::STATUS_DEBUG_DETECTED;
    }
    let tz_opt = if !extra_tz.is_null() && extra_tz_len > 0 {
        Some(unsafe { core::slice::from_raw_parts(extra_tz, extra_tz_len) })
    } else {
        None
    };
    if region::is_region_locked(tz_opt) {
        return shield::STATUS_REGION_LOCKED;
    }
    shield::STATUS_OK
}

/// App-side full gate for libbhguard.so: verifies region lock, anti-debug,
/// finds own mapped base.apk via /proc/self/maps, verifies pinned signing cert + DEX.
/// Outputs apk_path (NUL-terminated), cert_sha (32), dex_sha (32).
#[no_mangle]
pub extern "C" fn bh_op_03(
    extra_tz: *const u8,
    extra_tz_len: usize,
    out_apk_path: *mut u8,
    out_apk_len: *mut usize,
    out_cert_sha: *mut u8,
    out_dex_sha: *mut u8,
) -> i32 {
    let tz_opt = if !extra_tz.is_null() && extra_tz_len > 0 {
        Some(unsafe { core::slice::from_raw_parts(extra_tz, extra_tz_len) })
    } else {
        None
    };
    if region::is_region_locked(tz_opt) {
        return shield::STATUS_REGION_LOCKED;
    }
    if !shield::check_anti_debug() {
        return shield::STATUS_DEBUG_DETECTED;
    }
    let mut pbuf = [0u8; 256];
    let plen = shield::find_self_apk_path(&mut pbuf);
    if plen == 0 {
        return shield::STATUS_TAMPER_APK;
    }
    let mut cert_sha = [0u8; 32];
    let mut dex_sha = [0u8; 32];
    if !shield::verify_apk_and_dex(&pbuf[..plen + 1], &mut cert_sha, &mut dex_sha) {
        pbuf.zeroize();
        cert_sha.zeroize();
        dex_sha.zeroize();
        return shield::STATUS_TAMPER_APK;
    }
    unsafe {
        if !out_apk_path.is_null() && !out_apk_len.is_null() {
            core::ptr::copy_nonoverlapping(pbuf.as_ptr(), out_apk_path, plen + 1);
            *out_apk_len = plen;
        }
        if !out_cert_sha.is_null() {
            core::ptr::copy_nonoverlapping(cert_sha.as_ptr(), out_cert_sha, 32);
        }
        if !out_dex_sha.is_null() {
            core::ptr::copy_nonoverlapping(dex_sha.as_ptr(), out_dex_sha, 32);
        }
    }
    pbuf.zeroize();
    cert_sha.zeroize();
    dex_sha.zeroize();
    shield::STATUS_OK
}

/// Computes launch token (32 bytes) + current unix timestamp for app->daemon spawn.
/// Entangles live region_binding R_mix into master key derivation.
#[no_mangle]
pub extern "C" fn bh_op_04(
    extra_tz: *const u8,
    extra_tz_len: usize,
    cert_sha_ptr: *const u8,
    dex_sha_ptr: *const u8,
    k_install_ptr: *const u8,
    bin_id: u8,
    out_ts: *mut u64,
    out_token: *mut u8,
) -> i32 {
    if cert_sha_ptr.is_null() || dex_sha_ptr.is_null() || k_install_ptr.is_null() || out_ts.is_null() || out_token.is_null() {
        return shield::STATUS_AUTH_FAILED;
    }
    let tz_opt = if !extra_tz.is_null() && extra_tz_len > 0 {
        Some(unsafe { core::slice::from_raw_parts(extra_tz, extra_tz_len) })
    } else {
        None
    };
    let (locked, r_mix) = region::region_binding(tz_opt);
    if locked {
        return shield::STATUS_REGION_LOCKED;
    }
    let mut c = [0u8; 32];
    let mut d = [0u8; 32];
    let mut k = [0u8; 32];
    unsafe {
        core::ptr::copy_nonoverlapping(cert_sha_ptr, c.as_mut_ptr(), 32);
        core::ptr::copy_nonoverlapping(dex_sha_ptr, d.as_mut_ptr(), 32);
        core::ptr::copy_nonoverlapping(k_install_ptr, k.as_mut_ptr(), 32);
    }
    let r_arr: &[u8; 32] = r_mix.as_bytes().try_into().unwrap_or(&[0u8; 32]);
    let master = shield::derive_master_key(&c, &d, &k, r_arr);
    let m_arr: &[u8; 32] = master.as_bytes().try_into().unwrap_or(&[0u8; 32]);
    let ts = sys::clock_secs();
    let mut tok = shield::compute_launch_token(m_arr, bin_id, ts);
    unsafe {
        *out_ts = ts;
        core::ptr::copy_nonoverlapping(tok.as_ptr(), out_token, 32);
    }
    c.zeroize();
    d.zeroize();
    k.zeroize();
    tok.zeroize();
    shield::STATUS_OK
}

/// Signs a config file (filename + value) -> 16-byte HMAC tag.
/// Entangles live region_binding R_mix into master key derivation.
#[no_mangle]
pub extern "C" fn bh_op_05(
    extra_tz: *const u8,
    extra_tz_len: usize,
    cert_sha_ptr: *const u8,
    dex_sha_ptr: *const u8,
    k_install_ptr: *const u8,
    name_ptr: *const u8,
    name_len: usize,
    val_ptr: *const u8,
    val_len: usize,
    out_tag16: *mut u8,
) -> i32 {
    if cert_sha_ptr.is_null() || dex_sha_ptr.is_null() || k_install_ptr.is_null() || name_ptr.is_null() || val_ptr.is_null() || out_tag16.is_null() {
        return shield::STATUS_AUTH_FAILED;
    }
    let tz_opt = if !extra_tz.is_null() && extra_tz_len > 0 {
        Some(unsafe { core::slice::from_raw_parts(extra_tz, extra_tz_len) })
    } else {
        None
    };
    let (locked, r_mix) = region::region_binding(tz_opt);
    if locked {
        return shield::STATUS_REGION_LOCKED;
    }
    let mut c = [0u8; 32];
    let mut d = [0u8; 32];
    let mut k = [0u8; 32];
    unsafe {
        core::ptr::copy_nonoverlapping(cert_sha_ptr, c.as_mut_ptr(), 32);
        core::ptr::copy_nonoverlapping(dex_sha_ptr, d.as_mut_ptr(), 32);
        core::ptr::copy_nonoverlapping(k_install_ptr, k.as_mut_ptr(), 32);
    }
    let r_arr: &[u8; 32] = r_mix.as_bytes().try_into().unwrap_or(&[0u8; 32]);
    let master = shield::derive_master_key(&c, &d, &k, r_arr);
    let m_arr: &[u8; 32] = master.as_bytes().try_into().unwrap_or(&[0u8; 32]);
    let cfg_k = shield::derive_cfg_key(m_arr, &k);
    let ck_arr: &[u8; 32] = cfg_k.as_bytes().try_into().unwrap_or(&[0u8; 32]);
    let name = unsafe { core::slice::from_raw_parts(name_ptr, name_len) };
    let val = unsafe { core::slice::from_raw_parts(val_ptr, val_len) };
    let mut tag = shield::compute_config_tag(ck_arr, name, val);
    unsafe {
        core::ptr::copy_nonoverlapping(tag.as_ptr(), out_tag16, 16);
    }
    c.zeroize();
    d.zeroize();
    k.zeroize();
    tag.zeroize();
    shield::STATUS_OK
}

/// Verifies a config file's 16-byte HMAC tag using daemon's derived cfg_key. Returns 1 if valid, 0 if invalid.
#[no_mangle]
pub extern "C" fn bh_op_06(
    cfg_key_ptr: *const u8,
    name_ptr: *const u8,
    name_len: usize,
    val_ptr: *const u8,
    val_len: usize,
    tag16_ptr: *const u8,
) -> i32 {
    if cfg_key_ptr.is_null() || name_ptr.is_null() || val_ptr.is_null() || tag16_ptr.is_null() {
        return 0;
    }
    let mut ck = [0u8; 32];
    let mut tag = [0u8; 16];
    unsafe {
        core::ptr::copy_nonoverlapping(cfg_key_ptr, ck.as_mut_ptr(), 32);
        core::ptr::copy_nonoverlapping(tag16_ptr, tag.as_mut_ptr(), 16);
    }
    let name = unsafe { core::slice::from_raw_parts(name_ptr, name_len) };
    let val = unsafe { core::slice::from_raw_parts(val_ptr, val_len) };
    let ok = shield::verify_config_tag(&ck, name, val, &tag);
    ck.zeroize();
    tag.zeroize();
    if ok { 1 } else { 0 }
}

/// Decrypts & authenticates a non-UPX encrypted asset blob into `out_ptr`.
/// Entangles live region_binding R_mix into asset key derivation.
#[no_mangle]
pub extern "C" fn bh_op_07(
    extra_tz: *const u8,
    extra_tz_len: usize,
    blob_ptr: *const u8,
    blob_len: usize,
    bin_id: u8,
    cert_sha_ptr: *const u8,
    out_ptr: *mut u8,
    out_cap: usize,
) -> usize {
    if blob_ptr.is_null() || cert_sha_ptr.is_null() || out_ptr.is_null() {
        return 0;
    }
    let tz_opt = if !extra_tz.is_null() && extra_tz_len > 0 {
        Some(unsafe { core::slice::from_raw_parts(extra_tz, extra_tz_len) })
    } else {
        None
    };
    let (locked, r_mix) = region::region_binding(tz_opt);
    if locked {
        return 0;
    }
    let blob = unsafe { core::slice::from_raw_parts(blob_ptr, blob_len) };
    let mut cert = [0u8; 32];
    unsafe { core::ptr::copy_nonoverlapping(cert_sha_ptr, cert.as_mut_ptr(), 32) };
    let out = unsafe { core::slice::from_raw_parts_mut(out_ptr, out_cap) };
    let r_arr: &[u8; 32] = r_mix.as_bytes().try_into().unwrap_or(&[0u8; 32]);
    let n = shield::decrypt_asset(blob, bin_id, &cert, r_arr, out);
    cert.zeroize();
    n
}

// ── Obfuscated core CPU & charging engine exports ────────────────────────

#[no_mangle]
pub extern "C" fn bh_op_10(raw: i64) -> u32 {
    engine::clamp_percent(raw)
}

#[no_mangle]
pub extern "C" fn bh_op_11(
    hw_min: u64,
    hw_max: u64,
    steps_ptr: *const u64,
    steps_len: usize,
    pct: u32,
    out_target: *mut u64,
    out_chosen: *mut u64,
) {
    let steps = if steps_ptr.is_null() || steps_len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(steps_ptr, steps_len) }
    };
    let (t, c) = engine::choose_limit_core(hw_min, hw_max, steps, pct);
    unsafe {
        if !out_target.is_null() { *out_target = t; }
        if !out_chosen.is_null() { *out_chosen = c; }
    }
}

#[no_mangle]
pub extern "C" fn bh_op_12(hw_max: u64, lowest: u64, highest: u64, tier_count: usize) -> u8 {
    engine::classify_role_core(hw_max, lowest, highest, tier_count)
}

#[no_mangle]
pub extern "C" fn bh_op_13(
    restoring: u8,
    pct: u32,
    hw_min: u64,
    hw_max: u64,
    chosen: u64,
    out_k0: *mut u8,
    out_v0: *mut u64,
    out_k1: *mut u8,
    out_v1: *mut u64,
) {
    let (k0, v0, k1, v1) = engine::write_order_core(restoring != 0, pct, hw_min, hw_max, chosen);
    unsafe {
        if !out_k0.is_null() { *out_k0 = k0; }
        if !out_v0.is_null() { *out_v0 = v0; }
        if !out_k1.is_null() { *out_k1 = k1; }
        if !out_v1.is_null() { *out_v1 = v1; }
    }
}

#[no_mangle]
pub extern "C" fn bh_op_14(
    has_min: u8,
    rmin: u64,
    has_max: u8,
    rmax: u64,
    want_min: u64,
    want_max: u64,
    hw_max: u64,
    allow_snap: u8,
    restoring: u8,
) -> u8 {
    engine::judge_verify_core(
        has_min != 0, rmin, has_max != 0, rmax, want_min, want_max, hw_max, allow_snap != 0, restoring != 0,
    )
}

#[no_mangle]
pub extern "C" fn bh_op_15(
    mode_on: u8,
    screen_state: u8,
    standby_pct: u32,
    screen_on_pct: u32,
    has_screen_on: u8,
) -> u64 {
    engine::decide_cpu_mode_core(mode_on != 0, screen_state, standby_pct, screen_on_pct, has_screen_on != 0)
}

#[no_mangle]
pub extern "C" fn bh_op_16(target: u32, capacity: u32, currently_cut: u8) -> u64 {
    engine::decide_autocut_core(target, capacity, currently_cut != 0)
}

#[no_mangle]
pub extern "C" fn bh_op_17(abs_ua: i64) -> u8 {
    if engine::is_current_stopped_core(abs_ua) { 1 } else { 0 }
}

#[no_mangle]
pub extern "C" fn bh_op_18(path_ptr: *const u8, path_len: usize) -> u8 {
    if path_ptr.is_null() || path_len == 0 {
        return 1;
    }
    let p = unsafe { core::slice::from_raw_parts(path_ptr, path_len) };
    engine::classify_charge_path_core(p)
}

#[no_mangle]
pub extern "C" fn bh_op_19(kind: u32) -> u64 {
    engine::runtime_const_core(kind)
}

#[no_mangle]
pub extern "C" fn bh_op_20(path_nul: *const u8, path_len: usize, mode: u32) -> i32 {
    if path_nul.is_null() || path_len == 0 {
        return -1;
    }
    let p = unsafe { core::slice::from_raw_parts(path_nul, path_len) };
    sys::chmod_raw(p, mode) as i32
}

#[no_mangle]
pub extern "C" fn bh_op_21() -> u32 {
    sys::geteuid_raw()
}

#[no_mangle]
pub extern "C" fn bh_op_22() -> i32 {
    sys::unlink_self_exe()
}
