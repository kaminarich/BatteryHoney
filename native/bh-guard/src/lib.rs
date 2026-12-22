//! libbhguard.so — JNI bridge into Amice LLVM-20 obfuscated bh-core.
//! Exposes only 5 opaque single-letter JNI methods on `battery.honey.a.a`.
//! Holds all sensitive paths, config filenames, root launch scripts, and asset names
//! encrypted with `obfstr` + zeroized on drop so `classes.dex` contains zero secrets.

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
        extra_tz: *const u8,
        extra_tz_len: usize,
        cert_sha_ptr: *const u8,
        dex_sha_ptr: *const u8,
        k_install_ptr: *const u8,
        bin_id: u8,
        out_ts: *mut u64,
        out_token: *mut u8,
    ) -> i32;
    fn bh_op_05(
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
    ) -> i32;
    fn bh_op_07(
        extra_tz: *const u8,
        extra_tz_len: usize,
        blob_ptr: *const u8,
        blob_len: usize,
        bin_id: u8,
        cert_sha_ptr: *const u8,
        out_ptr: *mut u8,
        out_cap: usize,
    ) -> usize;
    fn bh_op_20(path_nul: *const u8, path_len: usize, mode: u32) -> i32;
}

struct ZStr(String);
impl ZStr {
    fn as_str(&self) -> &str { &self.0 }
}
impl Drop for ZStr {
    fn drop(&mut self) { self.0.zeroize(); }
}

macro_rules! zs {
    ($lit:literal) => {
        ZStr(obfstr::obfstring!($lit))
    };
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

fn random_bytes(out: &mut [u8]) -> bool {
    let p = zs!("/dev/urandom");
    if let Ok(mut f) = fs::File::open(p.as_str()) {
        f.read_exact(out).is_ok()
    } else {
        false
    }
}

fn ensure_install_key(files_dir: &[u8]) -> Option<[u8; 32]> {
    let dir_str = std::str::from_utf8(files_dir).ok()?;
    let kname = zs!(".bh_k");
    let path = PathBuf::from(dir_str).join(kname.as_str());

    if let Ok(mut f) = fs::File::open(&path) {
        let mut buf = [0u8; 32];
        if f.read_exact(&mut buf).is_ok() && buf.iter().any(|&b| b != 0) {
            return Some(buf);
        }
        buf.zeroize();
    }

    let mut key = [0u8; 32];
    if !random_bytes(&mut key) {
        key.zeroize();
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

fn config_name_for_id(cfg_id: i32) -> Option<ZStr> {
    match cfg_id {
        1 => Some(zs!("mode.txt")),
        2 => Some(zs!("power.txt")),
        3 => Some(zs!("powersave.txt")),
        4 => Some(zs!("autocut.txt")),
        5 => Some(zs!("bypass.txt")),
        _ => None,
    }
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

/// Signs config (cfgId 1..=5, value) and returns ready-to-run root shell write command
/// (zero config filenames or /data/local/tmp paths in classes.dex).
#[no_mangle]
pub unsafe extern "system" fn Java_battery_honey_a_a_b(
    env: *mut JNIEnv,
    _cls: jclass,
    tz: jstring,
    files_dir: jstring,
    cfg_id: jint,
    value: jstring,
) -> jstring {
    bh_hash::anchor();
    let mut tz_b = jstr_to_vec(env, tz);
    let mut dir_b = jstr_to_vec(env, files_dir);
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
        if let (Some(fname), Some(mut k)) = (config_name_for_id(cfg_id), ensure_install_key(&dir_b)) {
            let mut tag = [0u8; 16];
            let nb = fname.as_str().as_bytes();
            if bh_op_05(
                tz_b.as_ptr(),
                tz_b.len(),
                cert.as_ptr(),
                dex.as_ptr(),
                k.as_ptr(),
                nb.as_ptr(),
                nb.len(),
                val_b.as_ptr(),
                val_b.len(),
                tag.as_mut_ptr(),
            ) == 0
            {
                let mut hex = hex_encode(&tag);
                let val_clean: String = val_b
                    .iter()
                    .copied()
                    .filter(|&b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                    .map(|b| b as char)
                    .collect();
                let hex_str = std::str::from_utf8(&hex).unwrap_or("");
                let txt_dir = zs!("/data/local/tmp/BatteryHoney/txt");
                let c_mk = zs!("mkdir -p ");
                let c_pr = zs!(" && printf '%s\\n' '");
                let c_gt = zs!("' > ");
                let c_ch = zs!(" && chmod 644 ");
                let mut cmd = format!(
                    "{mk}{d}{pr}{v}.{h}{gt}{d}/{f}{ch}{d}/{f}",
                    mk = c_mk.as_str(),
                    d = txt_dir.as_str(),
                    pr = c_pr.as_str(),
                    v = val_clean,
                    h = hex_str,
                    gt = c_gt.as_str(),
                    f = fname.as_str(),
                    ch = c_ch.as_str(),
                );
                ret = bytes_to_jstr(env, cmd.as_bytes());
                cmd.zeroize();
                hex.zeroize();
            }
            tag.zeroize();
            k.zeroize();
        }
    }
    tz_b.zeroize();
    dir_b.zeroize();
    val_b.zeroize();
    apk_buf.zeroize();
    cert.zeroize();
    dex.zeroize();
    ret
}

/// Builds ephemeral self-unlinking root launch script for daemon `bin_id` (1..=3):
/// copies staged decrypted bytes to randomized path under /data/local/tmp/BatteryHoney/bin/.<rand>,
/// deletes staged file immediately, starts daemon with stdin handshake (daemon unlinks .<rand>
/// itself right after verify_self_seal()!).
#[no_mangle]
pub unsafe extern "system" fn Java_battery_honey_a_a_c(
    env: *mut JNIEnv,
    _cls: jclass,
    tz: jstring,
    files_dir: jstring,
    staged_path: jstring,
    bin_id: jint,
) -> jstring {
    bh_hash::anchor();
    let mut tz_b = jstr_to_vec(env, tz);
    let mut dir_b = jstr_to_vec(env, files_dir);
    let mut stg_b = jstr_to_vec(env, staged_path);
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
    if st == 0 && apk_len > 0 && !stg_b.is_empty() && (1..=3).contains(&bin_id) {
        if let Some(mut k) = ensure_install_key(&dir_b) {
            let mut ts: u64 = 0;
            let mut tok = [0u8; 32];
            if bh_op_04(
                tz_b.as_ptr(),
                tz_b.len(),
                cert.as_ptr(),
                dex.as_ptr(),
                k.as_ptr(),
                bin_id as u8,
                &mut ts,
                tok.as_mut_ptr(),
            ) == 0
            {
                let mut rnd = [0u8; 8];
                let _ = random_bytes(&mut rnd);
                let mut rhex = hex_encode(&rnd);
                let mut thex = hex_encode(&tok);
                let r_str = std::str::from_utf8(&rhex).unwrap_or("0");
                let t_str = std::str::from_utf8(&thex).unwrap_or("");
                let apk_str = std::str::from_utf8(&apk_buf[..apk_len]).unwrap_or("");
                let dir_str = std::str::from_utf8(&dir_b).unwrap_or("");
                let stg_str = std::str::from_utf8(&stg_b).unwrap_or("");

                let base = zs!("/data/local/tmp/BatteryHoney");
                let bdir = zs!("/data/local/tmp/BatteryHoney/bin");
                let tdir = zs!("/data/local/tmp/BatteryHoney/txt");
                let bndir = zs!("/data/local/tmp/BatteryHoney/banner");
                let ldir = zs!("/data/local/tmp/BatteryHoney/logs");
                let delim = zs!("__H9__");

                let mut script = format!(
                    "mkdir -p {b} {t} {bn} {l}\nchmod 700 {b}\nchmod 755 {t} {bn} {l}\ncat '{stg}' > {b}/.{r}\nrm -f '{stg}'\nchmod 700 {b}/.{r}\nnohup {b}/.{r} >{l}/d{id}.log 2>&1 <<'{dl}' &\n{apk}\n{dir}\n{ts}\n{tok}\n{dl}\n",
                    b = bdir.as_str(),
                    t = tdir.as_str(),
                    bn = bndir.as_str(),
                    l = ldir.as_str(),
                    stg = stg_str,
                    r = r_str,
                    id = bin_id,
                    dl = delim.as_str(),
                    apk = apk_str,
                    dir = dir_str,
                    ts = ts,
                    tok = t_str,
                );
                let _ = base.as_str();
                ret = bytes_to_jstr(env, script.as_bytes());
                script.zeroize();
                rhex.zeroize();
                thex.zeroize();
                rnd.zeroize();
            }
            tok.zeroize();
            k.zeroize();
        }
    }
    tz_b.zeroize();
    dir_b.zeroize();
    stg_b.zeroize();
    apk_buf.zeroize();
    cert.zeroize();
    dex.zeroize();
    ret
}

/// Decrypts & authenticates an encrypted assets/bin/b{1,2,3} blob. Returns null on gate/region/MAC failure.
#[no_mangle]
pub unsafe extern "system" fn Java_battery_honey_a_a_d(
    env: *mut JNIEnv,
    _cls: jclass,
    tz: jstring,
    blob: jbyteArray,
    bin_id: jint,
) -> jbyteArray {
    bh_hash::anchor();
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
    apk_buf.zeroize();
    dex.zeroize();
    if st != 0 {
        tz_b.zeroize();
        cert.zeroize();
        return std::ptr::null_mut();
    }

    let funcs = *env;
    let get_len = match (*funcs).GetArrayLength { Some(f) => f, None => { tz_b.zeroize(); cert.zeroize(); return std::ptr::null_mut(); } };
    let get_el = match (*funcs).GetByteArrayElements { Some(f) => f, None => { tz_b.zeroize(); cert.zeroize(); return std::ptr::null_mut(); } };
    let rel_el = (*funcs).ReleaseByteArrayElements;
    let new_arr = match (*funcs).NewByteArray { Some(f) => f, None => { tz_b.zeroize(); cert.zeroize(); return std::ptr::null_mut(); } };
    let set_reg = match (*funcs).SetByteArrayRegion { Some(f) => f, None => { tz_b.zeroize(); cert.zeroize(); return std::ptr::null_mut(); } };

    let blen = get_len(env, blob);
    if blen <= 56 {
        tz_b.zeroize();
        cert.zeroize();
        return std::ptr::null_mut();
    }
    let ptr = get_el(env, blob, std::ptr::null_mut());
    if ptr.is_null() {
        tz_b.zeroize();
        cert.zeroize();
        return std::ptr::null_mut();
    }
    let slice = std::slice::from_raw_parts(ptr as *const u8, blen as usize);
    let mut out_vec = vec![0u8; slice.len()];
    let pt_len = bh_op_07(
        tz_b.as_ptr(),
        tz_b.len(),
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
    tz_b.zeroize();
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

/// Returns obfuscated root shell commands / paths so classes.dex holds zero sensitive strings.
/// op:
///   0 -> "su"
///   1 -> stop all daemons (SIGTERM via .p1/.p2/.p3 + cleanup bin dir)
///   2 -> check if daemon `arg` (1..=3) is running (prints "1" if alive)
///   3 -> check if banner exists (prints "1" if exists)
///   4 -> install default banner from staged path `arg`
///   5 -> update banner from staged path `arg`
///   6 -> banner display path
///   7 -> asset relative path for bin_id `arg` ("bin/b1", "bin/b2", "bin/b3")
#[no_mangle]
pub unsafe extern "system" fn Java_battery_honey_a_a_e(
    env: *mut JNIEnv,
    _cls: jclass,
    op: jint,
    arg: jstring,
) -> jstring {
    bh_hash::anchor();
    let mut arg_b = jstr_to_vec(env, arg);
    let arg_s = std::str::from_utf8(&arg_b).unwrap_or("");

    let mut out = match op {
        0 => zs!("su").as_str().to_string(),
        1 => {
            let l = zs!("/data/local/tmp/BatteryHoney/logs");
            let b = zs!("/data/local/tmp/BatteryHoney/bin");
            format!(
                "for p in {l}/.p1 {l}/.p2 {l}/.p3; do [ -f \"$p\" ] && kill -TERM \"$(cat \"$p\")\" 2>/dev/null; rm -f \"$p\"; done; rm -rf {b}/.* 2>/dev/null",
                l = l.as_str(),
                b = b.as_str()
            )
        }
        2 => {
            let l = zs!("/data/local/tmp/BatteryHoney/logs");
            let id = arg_s.chars().next().filter(|c| matches!(c, '1' | '2' | '3')).unwrap_or('1');
            format!(
                "P=$(cat {l}/.p{id} 2>/dev/null); [ -n \"$P\" ] && kill -0 \"$P\" 2>/dev/null && echo 1",
                l = l.as_str(),
                id = id
            )
        }
        3 => {
            let bn = zs!("/data/local/tmp/BatteryHoney/banner/default.webp");
            format!("[ -f {} ] && echo 1", bn.as_str())
        }
        4 => {
            let bdir = zs!("/data/local/tmp/BatteryHoney/banner");
            format!(
                "mkdir -p {d} && cat '{src}' > {d}/default.webp && chmod 644 {d}/default.webp",
                d = bdir.as_str(),
                src = arg_s
            )
        }
        5 => {
            let bdir = zs!("/data/local/tmp/BatteryHoney/banner");
            format!(
                "mkdir -p {d} && mv {d}/default.webp {d}/backup.webp 2>/dev/null; cat '{src}' > {d}/default.webp && chmod 644 {d}/default.webp",
                d = bdir.as_str(),
                src = arg_s
            )
        }
        6 => zs!("/data/local/tmp/BatteryHoney/banner/default.webp").as_str().to_string(),
        7 => match arg_s {
            "1" => zs!("bin/b1").as_str().to_string(),
            "2" => zs!("bin/b2").as_str().to_string(),
            "3" => zs!("bin/b3").as_str().to_string(),
            _ => String::new(),
        },
        _ => String::new(),
    };

    let ret = if out.is_empty() {
        std::ptr::null_mut()
    } else {
        bytes_to_jstr(env, out.as_bytes())
    };
    out.zeroize();
    arg_b.zeroize();
    ret
}
