//! libbhguard.so — JNI bridge into Amice LLVM-obfuscated bh-core.
//! Exposes only 4 opaque single-letter JNI methods on `battery.honey.a.a`.

use std::ffi::{CStr, CString};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::raw::{c_char, c_int};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

use jni_sys::{jbyte, jbyteArray, jclass, jint, jsize, jstring, JNIEnv, JNI_ABORT};
use zeroize::Zeroize;

extern "C" {
    fn bh_op_03(
        extra_tz: *const u8,
        extra_tz_len: usize,
        out_apk_path: *mut u8,
        out_apk_len: *mut usize,
        out_cert_sha: *mut u8,
        out_dex_sha: *mut u8,
    ) -> i32;
    fn bh_op_04(
        cert_sha_ptr: *const u8,
        dex_sha_ptr: *const u8,
        k_install_ptr: *const u8,
        bin_id: u8,
        out_ts: *mut u64,
        out_token: *mut u8,
    ) -> i32;
    fn bh_op_05(
        cert_sha_ptr: *const u8,
        dex_sha_ptr: *const u8,
        k_install_ptr: *const u8,
        name_ptr: *const u8,
        name_len: usize,
        val_ptr: *const u8,
        val_len: usize,
        out_tag16: *mut u8,
    ) -> i32;
    fn bh_op_07(
        blob_ptr: *const u8,
        blob_len: usize,
        bin_id: u8,
        cert_sha_ptr: *const u8,
        out_ptr: *mut u8,
        out_cap: usize,
    ) -> usize;
    fn bh_op_20(path_nul: *const u8, path_len: usize, mode: u32) -> i32;
}

unsafe fn jstr_to_vec(env: *mut JNIEnv, s: jstring) -> Vec<u8> {
    if env.is_null() || s.is_null() {
        return Vec::new();
    }
    let funcs = *env;
    let get = match (*funcs).GetStringUTFChars {
        Some(f) => f,
        None => return Vec::new(),
    };
    let rel = (*funcs).ReleaseStringUTFChars;
    let ptr = get(env, s, std::ptr::null_mut());
    if ptr.is_null() {
        return Vec::new();
    }
    let bytes = CStr::from_ptr(ptr).to_bytes().to_vec();
    if let Some(rf) = rel {
        rf(env, s, ptr);
    }
    bytes
}

unsafe fn bytes_to_jstr(env: *mut JNIEnv, data: &[u8]) -> jstring {
    if env.is_null() {
        return std::ptr::null_mut();
    }
    let funcs = *env;
    let new_fn = match (*funcs).NewStringUTF {
        Some(f) => f,
        None => return std::ptr::null_mut(),
    };
    match CString::new(data) {
        Ok(c) => new_fn(env, c.as_ptr() as *const c_char),
        Err(_) => std::ptr::null_mut(),
    }
}

fn hex_encode(src: &[u8]) -> Vec<u8> {
    const LUT: &[u8; 16] = b"0123456789abcdef";
    let mut out = Vec::with_capacity(src.len() * 2);
    for &b in src {
        out.push(LUT[(b >> 4) as usize]);
        out.push(LUT[(b & 0x0F) as usize]);
    }
    out
}

fn ensure_install_key(files_dir: &[u8]) -> Option<[u8; 32]> {
    let dir_str = std::str::from_utf8(files_dir).ok()?;
    let mut kname = *obfstr::obfbytes!(b".bh_k");
    let kname_str = std::str::from_utf8(&kname).ok()?.to_string();
    kname.zeroize();
    let path = PathBuf::from(dir_str).join(kname_str);

    if let Ok(mut f) = fs::File::open(&path) {
        let mut buf = [0u8; 32];
        if f.read_exact(&mut buf).is_ok() && buf.iter().any(|&b| b != 0) {
            return Some(buf);
        }
        buf.zeroize();
    }

    let mut urand_p = *obfstr::obfbytes!(b"/dev/urandom");
    let urand_s = std::str::from_utf8(&urand_p).ok()?.to_string();
    urand_p.zeroize();

    let mut key = [0u8; 32];
    if let Ok(mut rf) = fs::File::open(&urand_s) {
        if rf.read_exact(&mut key).is_err() {
            key.zeroize();
            return None;
        }
    } else {
        return None;
    }

    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut wf) = OpenOptions::new().create(true).write(true).truncate(true).open(&path) {
        if wf.write_all(&key).is_ok() {
            let mut pn = path.as_os_str().as_bytes().to_vec();
            pn.push(0);
            unsafe { bh_op_20(pn.as_ptr(), pn.len(), 0o600) };
            pn.zeroize();
            return Some(key);
        }
    }
    key.zeroize();
    None
}

/// Gate check: returns 0 = OK, 1 = region locked, 2 = debug, 4 = APK tamper.
#[no_mangle]
pub unsafe extern "system" fn Java_battery_honey_a_a_a(
    env: *mut JNIEnv,
    _cls: jclass,
    tz: jstring,
    files_dir: jstring,
) -> jint {
    bh_hash::anchor();
    let mut tz_b = jstr_to_vec(env, tz);
    let mut dir_b = jstr_to_vec(env, files_dir);
    let mut apk_buf = [0u8; 256];
    let mut apk_len: usize = 0;
    let mut cert = [0u8; 32];
    let mut dex = [0u8; 32];

    let st = bh_op_03(
        tz_b.as_ptr(),
        tz_b.len(),
        apk_buf.as_mut_ptr(),
        &mut apk_len,
        cert.as_mut_ptr(),
        dex.as_mut_ptr(),
    );
    if st == 0 && !dir_b.is_empty() {
        if let Some(mut k) = ensure_install_key(&dir_b) {
            k.zeroize();
        }
    }
    tz_b.zeroize();
    dir_b.zeroize();
    apk_buf.zeroize();
    cert.zeroize();
    dex.zeroize();
    st as jint
}

/// Signs config (name, value) -> "<value>.<32-hex-hmac>" or null on gate failure.
#[no_mangle]
pub unsafe extern "system" fn Java_battery_honey_a_a_b(
    env: *mut JNIEnv,
    _cls: jclass,
    tz: jstring,
    files_dir: jstring,
    name: jstring,
    value: jstring,
) -> jstring {
    let mut tz_b = jstr_to_vec(env, tz);
    let mut dir_b = jstr_to_vec(env, files_dir);
    let mut name_b = jstr_to_vec(env, name);
    let mut val_b = jstr_to_vec(env, value);
    let mut apk_buf = [0u8; 256];
    let mut apk_len: usize = 0;
    let mut cert = [0u8; 32];
    let mut dex = [0u8; 32];

    let st = bh_op_03(
        tz_b.as_ptr(),
        tz_b.len(),
        apk_buf.as_mut_ptr(),
        &mut apk_len,
        cert.as_mut_ptr(),
        dex.as_mut_ptr(),
    );
    let mut ret: jstring = std::ptr::null_mut();
    if st == 0 {
        if let Some(mut k) = ensure_install_key(&dir_b) {
            let mut tag = [0u8; 16];
            if bh_op_05(
                cert.as_ptr(),
                dex.as_ptr(),
                k.as_ptr(),
                name_b.as_ptr(),
                name_b.len(),
                val_b.as_ptr(),
                val_b.len(),
                tag.as_mut_ptr(),
            ) == 0
            {
                let mut hex = hex_encode(&tag);
                let mut line = Vec::with_capacity(val_b.len() + 1 + hex.len());
                line.extend_from_slice(&val_b);
                line.push(b'.');
                line.extend_from_slice(&hex);
                ret = bytes_to_jstr(env, &line);
                hex.zeroize();
                line.zeroize();
            }
            tag.zeroize();
            k.zeroize();
        }
    }
    tz_b.zeroize();
    dir_b.zeroize();
    name_b.zeroize();
    val_b.zeroize();
    apk_buf.zeroize();
    cert.zeroize();
    dex.zeroize();
    ret
}

/// Builds daemon launch handshake payload: "<apk_path>\n<files_dir>\n<ts>\n<64-hex-token>\n".
#[no_mangle]
pub unsafe extern "system" fn Java_battery_honey_a_a_c(
    env: *mut JNIEnv,
    _cls: jclass,
    tz: jstring,
    files_dir: jstring,
    bin_id: jint,
) -> jstring {
    let mut tz_b = jstr_to_vec(env, tz);
    let mut dir_b = jstr_to_vec(env, files_dir);
    let mut apk_buf = [0u8; 256];
    let mut apk_len: usize = 0;
    let mut cert = [0u8; 32];
    let mut dex = [0u8; 32];

    let st = bh_op_03(
        tz_b.as_ptr(),
        tz_b.len(),
        apk_buf.as_mut_ptr(),
        &mut apk_len,
        cert.as_mut_ptr(),
        dex.as_mut_ptr(),
    );
    let mut ret: jstring = std::ptr::null_mut();
    if st == 0 && apk_len > 0 {
        if let Some(mut k) = ensure_install_key(&dir_b) {
            let mut ts: u64 = 0;
            let mut tok = [0u8; 32];
            if bh_op_04(
                cert.as_ptr(),
                dex.as_ptr(),
                k.as_ptr(),
                bin_id as u8,
                &mut ts,
                tok.as_mut_ptr(),
            ) == 0
            {
                let mut hex = hex_encode(&tok);
                let ts_s = ts.to_string();
                let mut out = Vec::with_capacity(apk_len + dir_b.len() + ts_s.len() + hex.len() + 8);
                out.extend_from_slice(&apk_buf[..apk_len]);
                out.push(b'\n');
                out.extend_from_slice(&dir_b);
                out.push(b'\n');
                out.extend_from_slice(ts_s.as_bytes());
                out.push(b'\n');
                out.extend_from_slice(&hex);
                out.push(b'\n');
                ret = bytes_to_jstr(env, &out);
                hex.zeroize();
                out.zeroize();
            }
            tok.zeroize();
            k.zeroize();
        }
    }
    tz_b.zeroize();
    dir_b.zeroize();
    apk_buf.zeroize();
    cert.zeroize();
    dex.zeroize();
    ret
}

/// Decrypts & authenticates an encrypted assets/bin/<name> blob. Returns null on gate/MAC failure.
#[no_mangle]
pub unsafe extern "system" fn Java_battery_honey_a_a_d(
    env: *mut JNIEnv,
    _cls: jclass,
    tz: jstring,
    blob: jbyteArray,
    bin_id: jint,
) -> jbyteArray {
    if env.is_null() || blob.is_null() {
        return std::ptr::null_mut();
    }
    let mut tz_b = jstr_to_vec(env, tz);
    let mut apk_buf = [0u8; 256];
    let mut apk_len: usize = 0;
    let mut cert = [0u8; 32];
    let mut dex = [0u8; 32];

    let st = bh_op_03(
        tz_b.as_ptr(),
        tz_b.len(),
        apk_buf.as_mut_ptr(),
        &mut apk_len,
        cert.as_mut_ptr(),
        dex.as_mut_ptr(),
    );
    tz_b.zeroize();
    apk_buf.zeroize();
    dex.zeroize();
    if st != 0 {
        cert.zeroize();
        return std::ptr::null_mut();
    }

    let funcs = *env;
    let get_len = match (*funcs).GetArrayLength { Some(f) => f, None => { cert.zeroize(); return std::ptr::null_mut(); } };
    let get_el = match (*funcs).GetByteArrayElements { Some(f) => f, None => { cert.zeroize(); return std::ptr::null_mut(); } };
    let rel_el = (*funcs).ReleaseByteArrayElements;
    let new_arr = match (*funcs).NewByteArray { Some(f) => f, None => { cert.zeroize(); return std::ptr::null_mut(); } };
    let set_reg = match (*funcs).SetByteArrayRegion { Some(f) => f, None => { cert.zeroize(); return std::ptr::null_mut(); } };

    let blen = get_len(env, blob);
    if blen <= 56 {
        cert.zeroize();
        return std::ptr::null_mut();
    }
    let ptr = get_el(env, blob, std::ptr::null_mut());
    if ptr.is_null() {
        cert.zeroize();
        return std::ptr::null_mut();
    }
    let slice = std::slice::from_raw_parts(ptr as *const u8, blen as usize);
    let mut out_vec = vec![0u8; slice.len()];
    let pt_len = bh_op_07(
        slice.as_ptr(),
        slice.len(),
        bin_id as u8,
        cert.as_ptr(),
        out_vec.as_mut_ptr(),
        out_vec.len(),
    );
    if let Some(rf) = rel_el {
        rf(env, blob, ptr, JNI_ABORT as c_int);
    }
    cert.zeroize();

    if pt_len == 0 {
        out_vec.zeroize();
        return std::ptr::null_mut();
    }

    let jarr = new_arr(env, pt_len as jsize);
    if !jarr.is_null() {
        set_reg(env, jarr, 0, pt_len as jsize, out_vec.as_ptr() as *const jbyte);
    }
    out_vec.zeroize();
    jarr
}
