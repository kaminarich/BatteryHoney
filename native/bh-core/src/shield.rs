//! Anti-debug, anti-Frida, self ELF .text seal, pure-Rust APK v2/v3 signing cert
//! & DEX verifier, app<->daemon launch handshake, HMAC config auth, and non-UPX
//! asset decryption — all compiled through Amice LLVM obfuscation passes.

use crate::hash::{HmacSha256, Sha256};
use zeroize::Zeroize;

extern "C" {
    fn _bh_c1(key: *const u8, nonce: *const u8, ct: *const u8, out: *mut u8, len: usize);
}

use crate::obf::{app_pepper, asset_pepper, ct_eq, ct_eq_32, k64, opaque_u64, pinned_cert_sha256, seal_mask, ZBuf};
use crate::sys;

pub const STATUS_OK: i32 = 0;
pub const STATUS_REGION_LOCKED: i32 = 1;
pub const STATUS_DEBUG_DETECTED: i32 = 2;
pub const STATUS_TAMPER_SELF: i32 = 3;
pub const STATUS_TAMPER_APK: i32 = 4;
pub const STATUS_AUTH_FAILED: i32 = 5;

/// 40-byte seal slot placed strictly in `.data` (non-executable PT_LOAD segment)
/// so hashing all PF_X segments never overlaps this slot.
/// Bytes 0..8: opaque marker located by post-build sealer.
/// Bytes 8..40: XOR-masked SHA-256 of all PF_X segments.
#[link_section = ".data"]
#[used]
#[no_mangle]
pub static mut BH_SEAL_SLOT: [u8; 40] = [
    0xB7, 0x4E, 0x91, 0x2C, 0x63, 0xA8, 0x55, 0xDF,
    0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,
];

#[inline(never)]
fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

#[inline(never)]
fn contains_ascii_ci(hay: &[u8], needle_lower: &[u8]) -> bool {
    if needle_lower.is_empty() || needle_lower.len() > hay.len() {
        return false;
    }
    let mut i = 0;
    while i + needle_lower.len() <= hay.len() {
        let mut ok = true;
        let mut j = 0;
        while j < needle_lower.len() {
            let mut b = hay[i + j];
            if b >= b'A' && b <= b'Z' {
                b += 32;
            }
            if b != needle_lower[j] {
                ok = false;
                break;
            }
            j += 1;
        }
        if ok {
            return true;
        }
        i += 1;
    }
    false
}

/// Anti-debug & anti-Frida runtime check.
/// NEVER checks for root / su / Magisk / KernelSU because Battery Honey requires root.
#[inline(never)]
pub fn check_anti_debug() -> bool {
    // 1. Check /proc/self/status for non-zero TracerPid
    let status_path = crate::zbytes!(b"/proc/self/status\0");
    let mut buf = [0u8; 4096];
    if let Some(n) = sys::read_small_file(status_path.as_bytes(), &mut buf) {
        let key = crate::zbytes!(b"TracerPid:");
        if let Some(pos) = find_subslice(&buf[..n], key.as_bytes()) {
            let mut idx = pos + key.as_bytes().len();
            while idx < n && (buf[idx] == b' ' || buf[idx] == b'\t') {
                idx += 1;
            }
            let mut pid: u64 = 0;
            while idx < n && buf[idx] >= b'0' && buf[idx] <= b'9' {
                pid = pid.saturating_mul(10).saturating_add((buf[idx] - b'0') as u64);
                idx += 1;
            }
            if opaque_u64(pid) != 0 {
                buf.zeroize();
                return false;
            }
        }
    }
    buf.zeroize();

    // 2. Scan /proc/self/maps for Frida injection artifacts (streaming 4 KB chunks)
    let maps_path = crate::zbytes!(b"/proc/self/maps\0");
    let fd = sys::open_ro(maps_path.as_bytes());
    if fd >= 0 {
        let f0 = crate::zbytes!(b"frida-agent");
        let f1 = crate::zbytes!(b"frida-gadget");
        let f2 = crate::zbytes!(b"gum-js-loop");
        let f3 = crate::zbytes!(b"linjector");
        let f4 = crate::zbytes!(b"re.frida.server");

        let mut chunk = [0u8; 4096];
        let mut tail = [0u8; 64];
        let mut tail_len = 0usize;
        let mut window = [0u8; 4160];
        let mut hit = false;

        loop {
            let n = sys::read_fd(fd, &mut chunk);
            if n <= 0 {
                break;
            }
            let nu = n as usize;
            window[..tail_len].copy_from_slice(&tail[..tail_len]);
            window[tail_len..tail_len + nu].copy_from_slice(&chunk[..nu]);
            let total = tail_len + nu;
            let slice = &window[..total];
            if contains_ascii_ci(slice, f0.as_bytes())
                || contains_ascii_ci(slice, f1.as_bytes())
                || contains_ascii_ci(slice, f2.as_bytes())
                || contains_ascii_ci(slice, f3.as_bytes())
                || contains_ascii_ci(slice, f4.as_bytes())
            {
                hit = true;
                break;
            }
            let keep = total.min(tail.len());
            tail[..keep].copy_from_slice(&window[total - keep..total]);
            tail_len = keep;
        }
        sys::close_fd(fd);
        chunk.zeroize();
        tail.zeroize();
        window.zeroize();
        if hit {
            return false;
        }
    }

    // 3. Scan /proc/self/task/*/comm for Frida thread names
    let task_dir = crate::zbytes!(b"/proc/self/task\0");
    let tfd = sys::open_ro(task_dir.as_bytes());
    if tfd >= 0 {
        let t0 = crate::zbytes!(b"gum-js-loop");
        let t1 = crate::zbytes!(b"pool-frida");
        let t2 = crate::zbytes!(b"frida-helper");
        let mut dents = [0u8; 2048];
        let mut pbuf = [0u8; 96];
        let mut cbuf = [0u8; 64];
        let mut hit = false;

        'dents_loop: loop {
            let n = sys::getdents64_fd(tfd, &mut dents);
            if n <= 0 {
                break;
            }
            let mut off = 0usize;
            let nu = n as usize;
            while off + 19 < nu {
                let reclen = u16::from_le_bytes([dents[off + 16], dents[off + 17]]) as usize;
                if reclen == 0 || off + reclen > nu {
                    break;
                }
                let name_start = off + 19;
                let mut name_end = name_start;
                while name_end < off + reclen && dents[name_end] != 0 {
                    name_end += 1;
                }
                let name = &dents[name_start..name_end];
                if !name.is_empty() && name.iter().all(|&b| b >= b'0' && b <= b'9') {
                    // Build /proc/self/task/<tid>/comm\0
                    let pref = crate::zbytes!(b"/proc/self/task/");
                    let suff = crate::zbytes!(b"/comm\0");
                    let plen = pref.as_bytes().len();
                    let slen = suff.as_bytes().len();
                    if plen + name.len() + slen <= pbuf.len() {
                        pbuf[..plen].copy_from_slice(pref.as_bytes());
                        pbuf[plen..plen + name.len()].copy_from_slice(name);
                        pbuf[plen + name.len()..plen + name.len() + slen].copy_from_slice(suff.as_bytes());
                        if let Some(cn) = sys::read_small_file(&pbuf[..plen + name.len() + slen], &mut cbuf) {
                            let cs = &cbuf[..cn];
                            if contains_ascii_ci(cs, t0.as_bytes())
                                || contains_ascii_ci(cs, t1.as_bytes())
                                || contains_ascii_ci(cs, t2.as_bytes())
                            {
                                hit = true;
                                break 'dents_loop;
                            }
                        }
                    }
                }
                off += reclen;
            }
        }
        sys::close_fd(tfd);
        dents.zeroize();
        pbuf.zeroize();
        cbuf.zeroize();
        if hit {
            return false;
        }
    }

    // 4. Coarse timing check against single-stepping (300 ms ceiling — zero false positive on slow cores)
    if let Some(t_start) = sys::clock_ns(sys::CLOCK_MONOTONIC) {
        let mut acc = opaque_u64(0x9E37_79B9_7F4A_7C15);
        let mut i = 0u32;
        while i < 256 {
            acc = acc.wrapping_mul(0x517C_C1B7_2722_0A95).rotate_left(13) ^ (i as u64);
            i += 1;
        }
        let _ = opaque_u64(acc);
        if let Some(t_end) = sys::clock_ns(sys::CLOCK_MONOTONIC) {
            let max_ns = k64((300_000_000u64 + 0x29) ^ 0x5A71_9920, 0x5A71_9920, 0x29);
            if t_end.saturating_sub(t_start) > max_ns {
                return false;
            }
        }
    }

    true
}

/// Verifies SHA-256 of this binary's own executable PT_LOAD (PF_X) ELF segments
/// against the post-build sealed digest stored in `BH_SEAL_SLOT`.
#[inline(never)]
pub fn verify_self_seal() -> bool {
    let slot = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(BH_SEAL_SLOT)) };
    let mut expected = [0u8; 32];
    let mut all_zero = true;
    let mask = seal_mask();
    let mut i = 0;
    while i < 32 {
        let raw = slot[8 + i];
        if raw != 0 {
            all_zero = false;
        }
        expected[i] = raw ^ mask.as_bytes()[i];
        i += 1;
    }

    if all_zero {
        expected.zeroize();
        #[cfg(feature = "test_harness")]
        {
            return true;
        }
        #[cfg(not(feature = "test_harness"))]
        {
            return false;
        }
    }

    let exe = crate::zbytes!(b"/proc/self/exe\0");
    let fd = sys::open_ro(exe.as_bytes());
    if fd < 0 {
        expected.zeroize();
        return false;
    }

    let mut ehdr = [0u8; 64];
    if sys::read_fd(fd, &mut ehdr) != 64 {
        sys::close_fd(fd);
        expected.zeroize();
        return false;
    }
    // Check ELF64 little-endian magic (0x7f, 'E', 'L', 'F', class=2, data=1)
    if ehdr[0] != 0x7F || ehdr[1] != b'E' || ehdr[2] != b'L' || ehdr[3] != b'F' || ehdr[4] != 2 || ehdr[5] != 1 {
        sys::close_fd(fd);
        expected.zeroize();
        return false;
    }

    let e_phoff = u64::from_le_bytes([ehdr[32], ehdr[33], ehdr[34], ehdr[35], ehdr[36], ehdr[37], ehdr[38], ehdr[39]]);
    let e_phentsize = u16::from_le_bytes([ehdr[54], ehdr[55]]) as usize;
    let e_phnum = u16::from_le_bytes([ehdr[56], ehdr[57]]) as usize;

    if e_phentsize < 56 || e_phnum == 0 || e_phnum > 64 {
        sys::close_fd(fd);
        expected.zeroize();
        return false;
    }

    let mut hasher = Sha256::new();
    let mut hashed_any = false;
    let mut ph_buf = [0u8; 64];
    let mut chunk = [0u8; 4096];

    let mut p = 0usize;
    while p < e_phnum {
        let ph_pos = e_phoff.saturating_add((p * e_phentsize) as u64);
        if sys::lseek_fd(fd, ph_pos as i64, sys::SEEK_SET) < 0 {
            break;
        }
        if sys::read_fd(fd, &mut ph_buf[..56]) != 56 {
            break;
        }
        let p_type = u32::from_le_bytes([ph_buf[0], ph_buf[1], ph_buf[2], ph_buf[3]]);
        let p_flags = u32::from_le_bytes([ph_buf[4], ph_buf[5], ph_buf[6], ph_buf[7]]);
        let p_offset = u64::from_le_bytes([ph_buf[8], ph_buf[9], ph_buf[10], ph_buf[11], ph_buf[12], ph_buf[13], ph_buf[14], ph_buf[15]]);
        let p_filesz = u64::from_le_bytes([ph_buf[32], ph_buf[33], ph_buf[34], ph_buf[35], ph_buf[36], ph_buf[37], ph_buf[38], ph_buf[39]]);

        // PT_LOAD == 1, PF_X == 1
        if p_type == 1 && (p_flags & 1) != 0 && p_filesz > 0 {
            if sys::lseek_fd(fd, p_offset as i64, sys::SEEK_SET) >= 0 {
                let mut rem = p_filesz as usize;
                while rem > 0 {
                    let take = rem.min(chunk.len());
                    let n = sys::read_fd(fd, &mut chunk[..take]);
                    if n <= 0 {
                        break;
                    }
                    hasher.update(&chunk[..n as usize]);
                    rem -= n as usize;
                    hashed_any = true;
                }
            }
        }
        p += 1;
    }

    sys::close_fd(fd);
    chunk.zeroize();

    let digest_raw = hasher.finalize();
    let mut actual = [0u8; 32];
    actual.copy_from_slice(&digest_raw);
    let ok = hashed_any && ct_eq_32(&actual, &expected);
    actual.zeroize();
    expected.zeroize();
    ok
}

#[inline(always)]
fn read_exact_at(fd: isize, off: u64, dst: &mut [u8]) -> bool {
    if sys::lseek_fd(fd, off as i64, sys::SEEK_SET) < 0 {
        return false;
    }
    let mut pos = 0usize;
    while pos < dst.len() {
        let n = sys::read_fd(fd, &mut dst[pos..]);
        if n <= 0 {
            return false;
        }
        pos += n as usize;
    }
    true
}

#[inline(always)]
fn read_u32_le(fd: isize, off: u64) -> Option<u32> {
    let mut b = [0u8; 4];
    if read_exact_at(fd, off, &mut b) {
        Some(u32::from_le_bytes(b))
    } else {
        None
    }
}

#[inline(always)]
fn read_u64_le(fd: isize, off: u64) -> Option<u64> {
    let mut b = [0u8; 8];
    if read_exact_at(fd, off, &mut b) {
        Some(u64::from_le_bytes(b))
    } else {
        None
    }
}

/// Parses an APK's APK Signature Scheme v2/v3 block directly via raw syscalls,
/// verifies the signing certificate SHA-256 matches the pinned CN=kaminarich cert,
/// and computes a deterministic integrity digest over all `classes*.dex` ZIP entries.
#[inline(never)]
pub fn verify_apk_and_dex(
    apk_path_nul: &[u8],
    out_cert_sha: &mut [u8; 32],
    out_dex_sha: &mut [u8; 32],
) -> bool {
    // Enforce canonical Android install path in production builds
    #[cfg(all(target_os = "android", not(feature = "test_harness")))]
    {
        let p_data_app = crate::zbytes!(b"/data/app/");
        let p_pkg = crate::zbytes!(b"battery.honey");
        let p_apk = crate::zbytes!(b".apk");
        let clean_len = apk_path_nul.iter().position(|&b| b == 0).unwrap_or(apk_path_nul.len());
        let p = &apk_path_nul[..clean_len];
        if !p.starts_with(p_data_app.as_bytes())
            || find_subslice(p, p_pkg.as_bytes()).is_none()
            || !p.ends_with(p_apk.as_bytes())
        {
            return false;
        }
    }

    let fd = sys::open_ro(apk_path_nul);
    if fd < 0 {
        return false;
    }

    let file_size = sys::lseek_fd(fd, 0, sys::SEEK_END);
    if file_size < 64 {
        sys::close_fd(fd);
        return false;
    }
    let fsz = file_size as u64;

    // 1. Locate ZIP EOCD (PK\x05\x06) in the last 4096 bytes
    let tail_sz = fsz.min(4096) as usize;
    let tail_off = fsz - tail_sz as u64;
    let mut tail = [0u8; 4096];
    if !read_exact_at(fd, tail_off, &mut tail[..tail_sz]) {
        sys::close_fd(fd);
        return false;
    }

    let mut eocd_rel: Option<usize> = None;
    let mut i = tail_sz.saturating_sub(22);
    loop {
        if tail[i] == 0x50 && tail[i + 1] == 0x4B && tail[i + 2] == 0x05 && tail[i + 3] == 0x06 {
            let comment_len = u16::from_le_bytes([tail[i + 20], tail[i + 21]]) as usize;
            if i + 22 + comment_len == tail_sz {
                eocd_rel = Some(i);
                break;
            }
        }
        if i == 0 {
            break;
        }
        i -= 1;
    }

    let Some(er) = eocd_rel else {
        sys::close_fd(fd);
        return false;
    };
    let cd_size = u32::from_le_bytes([tail[er + 12], tail[er + 13], tail[er + 14], tail[er + 15]]) as u64;
    let cd_offset = u32::from_le_bytes([tail[er + 16], tail[er + 17], tail[er + 18], tail[er + 19]]) as u64;
    if cd_offset < 32 || cd_offset + cd_size > fsz {
        sys::close_fd(fd);
        return false;
    }

    // 2. Parse APK Signing Block immediately preceding Central Directory
    let mut footer = [0u8; 24];
    if !read_exact_at(fd, cd_offset - 24, &mut footer) {
        sys::close_fd(fd);
        return false;
    }
    let sig_magic = crate::zbytes!(b"APK Sig Block 42");
    if !ct_eq(&footer[8..24], sig_magic.as_bytes()) {
        sys::close_fd(fd);
        return false;
    }
    let block_size = u64::from_le_bytes([
        footer[0], footer[1], footer[2], footer[3],
        footer[4], footer[5], footer[6], footer[7],
    ]);
    if block_size < 32 || block_size + 8 > cd_offset {
        sys::close_fd(fd);
        return false;
    }
    let block_start = cd_offset - block_size - 8;
    let Some(header_size) = read_u64_le(fd, block_start) else {
        sys::close_fd(fd);
        return false;
    };
    if header_size != block_size {
        sys::close_fd(fd);
        return false;
    }

    // Walk ID-value pairs looking for v2 (0x7109871a) or v3 (0xf05368c0)
    let id_v2 = k64((0x7109_871Au64 + 0x11) ^ 0x3344_5566, 0x3344_5566, 0x11) as u32;
    let id_v3 = k64((0xF053_68C0u64 + 0x22) ^ 0x7788_99AA, 0x7788_99AA, 0x22) as u32;
    let expected_cert = pinned_cert_sha256();
    let mut cert_verified = false;
    let mut cur = block_start + 8;
    let pairs_end = cd_offset - 24;

    while cur + 12 <= pairs_end {
        let Some(pair_len) = read_u64_le(fd, cur) else { break };
        if pair_len < 4 || cur + 8 + pair_len > pairs_end {
            break;
        }
        let Some(pair_id) = read_u32_le(fd, cur + 8) else { break };
        let val_off = cur + 12;
        let val_end = cur + 8 + pair_len;

        if pair_id == id_v2 || pair_id == id_v3 {
            // Structure: signers_len(4) -> signer0_len(4) -> signed_data_len(4) -> digests_len(4) -> [digests] -> certs_len(4) -> cert0_len(4) -> cert0_bytes
            if let Some(signers_len) = read_u32_le(fd, val_off) {
                let s0_off = val_off + 4;
                if s0_off + (signers_len as u64) <= val_end {
                    if let Some(_signer_len) = read_u32_le(fd, s0_off) {
                        if let Some(_sd_len) = read_u32_le(fd, s0_off + 4) {
                            if let Some(digests_len) = read_u32_le(fd, s0_off + 8) {
                                let certs_hdr_off = s0_off + 12 + digests_len as u64;
                                if let Some(_certs_len) = read_u32_le(fd, certs_hdr_off) {
                                    if let Some(cert0_len) = read_u32_le(fd, certs_hdr_off + 4) {
                                        let cert0_off = certs_hdr_off + 8;
                                        if cert0_len > 64 && cert0_off + cert0_len as u64 <= val_end {
                                            let mut ch = Sha256::new();
                                            let mut rem = cert0_len as usize;
                                            let mut pos = cert0_off;
                                            let mut cbuf = [0u8; 512];
                                            let mut read_ok = true;
                                            while rem > 0 {
                                                let take = rem.min(cbuf.len());
                                                if !read_exact_at(fd, pos, &mut cbuf[..take]) {
                                                    read_ok = false;
                                                    break;
                                                }
                                                ch.update(&cbuf[..take]);
                                                pos += take as u64;
                                                rem -= take;
                                            }
                                            cbuf.zeroize();
                                            if read_ok {
                                                let d = ch.finalize();
                                                let mut got = [0u8; 32];
                                                got.copy_from_slice(&d);
                                                if ct_eq_32(&got, expected_cert.as_bytes().try_into().unwrap_or(&[0u8; 32])) {
                                                    out_cert_sha.copy_from_slice(&got);
                                                    cert_verified = true;
                                                }
                                                got.zeroize();
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        cur = val_end;
        if cert_verified {
            break;
        }
    }

    if !cert_verified {
        sys::close_fd(fd);
        return false;
    }

    // 3. Walk ZIP Central Directory and hash classes*.dex metadata + boundary bytes
    let pref_cls = crate::zbytes!(b"classes");
    let suff_dex = crate::zbytes!(b".dex");
    let mut dex_hasher = Sha256::new();
    let mut dex_count = 0u32;
    let mut cd_cur = cd_offset;
    let cd_end = cd_offset + cd_size;
    let mut hdr = [0u8; 46];
    let mut name_buf = [0u8; 128];
    let mut sample_buf = [0u8; 2048];

    while cd_cur + 46 <= cd_end {
        if !read_exact_at(fd, cd_cur, &mut hdr) {
            break;
        }
        if hdr[0] != 0x50 || hdr[1] != 0x4B || hdr[2] != 0x01 || hdr[3] != 0x02 {
            break;
        }
        let crc32 = u32::from_le_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]);
        let comp_sz = u32::from_le_bytes([hdr[20], hdr[21], hdr[22], hdr[23]]);
        let uncomp_sz = u32::from_le_bytes([hdr[24], hdr[25], hdr[26], hdr[27]]);
        let name_len = u16::from_le_bytes([hdr[28], hdr[29]]) as usize;
        let extra_len = u16::from_le_bytes([hdr[30], hdr[31]]) as usize;
        let comment_len = u16::from_le_bytes([hdr[32], hdr[33]]) as usize;
        let local_off = u32::from_le_bytes([hdr[42], hdr[43], hdr[44], hdr[45]]) as u64;

        if name_len > 0 && name_len <= name_buf.len() && cd_cur + 46 + name_len as u64 <= cd_end {
            if read_exact_at(fd, cd_cur + 46, &mut name_buf[..name_len]) {
                let nm = &name_buf[..name_len];
                if nm.starts_with(pref_cls.as_bytes()) && nm.ends_with(suff_dex.as_bytes()) {
                    dex_hasher.update(nm);
                    dex_hasher.update(&crc32.to_le_bytes());
                    dex_hasher.update(&comp_sz.to_le_bytes());
                    dex_hasher.update(&uncomp_sz.to_le_bytes());
                    // Also hash first 2 KB of local entry data to bind payload bytes
                    let mut lhdr = [0u8; 30];
                    if read_exact_at(fd, local_off, &mut lhdr) {
                        let ln = u16::from_le_bytes([lhdr[26], lhdr[27]]) as u64;
                        let le = u16::from_le_bytes([lhdr[28], lhdr[29]]) as u64;
                        let data_off = local_off + 30 + ln + le;
                        let take = (comp_sz as usize).min(sample_buf.len());
                        if take > 0 && read_exact_at(fd, data_off, &mut sample_buf[..take]) {
                            dex_hasher.update(&sample_buf[..take]);
                        }
                    }
                    dex_count += 1;
                }
            }
        }
        cd_cur += 46 + name_len as u64 + extra_len as u64 + comment_len as u64;
    }

    sys::close_fd(fd);
    sample_buf.zeroize();
    name_buf.zeroize();

    if dex_count == 0 {
        return false;
    }
    let dd = dex_hasher.finalize();
    out_dex_sha.copy_from_slice(&dd);
    true
}

/// Locates this process's own `base.apk` path by scanning `/proc/self/maps` via raw syscalls.
/// Used inside `libbhguard.so` so a repacked APK cannot spoof its own APK path.
#[inline(never)]
pub fn find_self_apk_path(out_nul: &mut [u8; 256]) -> usize {
    let maps = crate::zbytes!(b"/proc/self/maps\0");
    let pkg = crate::zbytes!(b"battery.honey");
    let base_suff = crate::zbytes!(b"/base.apk");
    let suff = crate::zbytes!(b".apk");
    let fd = sys::open_ro(maps.as_bytes());
    if fd < 0 {
        return 0;
    }

    let mut chunk = [0u8; 4096];
    let mut line = [0u8; 512];
    let mut llen = 0usize;
    let mut found = 0usize;

    'outer: loop {
        let n = sys::read_fd(fd, &mut chunk);
        if n <= 0 {
            break;
        }
        for &b in &chunk[..n as usize] {
            if b == b'\n' {
                if let Some(slash) = line[..llen].iter().position(|&c| c == b'/') {
                    let path = &line[slash..llen];
                    if find_subslice(path, pkg.as_bytes()).is_some()
                        && path.len() + 1 <= out_nul.len()
                    {
                        if path.ends_with(base_suff.as_bytes()) {
                            out_nul[..path.len()].copy_from_slice(path);
                            out_nul[path.len()] = 0;
                            found = path.len();
                            break 'outer;
                        } else if found == 0 && path.ends_with(suff.as_bytes()) {
                            out_nul[..path.len()].copy_from_slice(path);
                            out_nul[path.len()] = 0;
                            found = path.len();
                        }
                    }
                }
                llen = 0;
            } else if llen < line.len() {
                line[llen] = b;
                llen += 1;
            }
        }
    }

    sys::close_fd(fd);
    chunk.zeroize();
    line.zeroize();
    found
}

/// Derives 32-byte master session key from app pepper, verified APK cert hash,
/// verified DEX hash, per-install secret `K_install`, and region binding digest `R_mix`.
#[inline(never)]
pub fn derive_master_key(
    cert_sha: &[u8; 32],
    dex_sha: &[u8; 32],
    k_install: &[u8; 32],
    r_mix: &[u8; 32],
) -> ZBuf<32> {
    let pep = app_pepper();
    let mut mac = HmacSha256::new(pep.as_bytes());
    let dom = crate::zbytes!(b"bh:m:v2");
    mac.update(dom.as_bytes());
    mac.update(cert_sha);
    mac.update(dex_sha);
    mac.update(k_install);
    mac.update(r_mix);
    ZBuf::new(mac.finalize())
}

/// Derives 32-byte config authentication key from master key + K_install.
#[inline(never)]
pub fn derive_cfg_key(master: &[u8; 32], k_install: &[u8; 32]) -> ZBuf<32> {
    let mut mac = HmacSha256::new(master);
    let dom = crate::zbytes!(b"bh:c:v1");
    mac.update(dom.as_bytes());
    mac.update(k_install);
    ZBuf::new(mac.finalize())
}

/// Computes 32-byte launch authentication token bound to (bin_id, timestamp).
#[inline(never)]
pub fn compute_launch_token(master: &[u8; 32], bin_id: u8, ts_secs: u64) -> [u8; 32] {
    let mut mac = HmacSha256::new(master);
    let dom = crate::zbytes!(b"bh:l:v1");
    mac.update(dom.as_bytes());
    mac.update(&[bin_id]);
    mac.update(&ts_secs.to_le_bytes());
    mac.finalize()
}

/// Verifies launch token authenticity & timestamp freshness (<= 180s skew).
#[inline(never)]
pub fn verify_launch_token(master: &[u8; 32], bin_id: u8, ts_secs: u64, token: &[u8; 32]) -> bool {
    let now = sys::clock_secs();
    let max_skew = k64((180u64 + 0x17) ^ 0x41B2_3088, 0x41B2_3088, 0x17);
    if now > 0 {
        let diff = if now >= ts_secs { now - ts_secs } else { ts_secs - now };
        if diff > max_skew {
            return false;
        }
    }
    let mut expected = compute_launch_token(master, bin_id, ts_secs);
    let ok = ct_eq_32(&expected, token);
    expected.zeroize();
    ok
}

/// Computes 16-byte HMAC-SHA256 authentication tag for a config file (filename + value).
#[inline(never)]
pub fn compute_config_tag(cfg_key: &[u8; 32], name: &[u8], value: &[u8]) -> [u8; 16] {
    let mut mac = HmacSha256::new(cfg_key);
    mac.update(name);
    mac.update(&[0u8]);
    mac.update(value);
    let raw = mac.finalize();
    let mut out = [0u8; 16];
    out.copy_from_slice(&raw[..16]);
    out
}

/// Verifies 16-byte config HMAC tag in constant time.
#[inline(never)]
pub fn verify_config_tag(cfg_key: &[u8; 32], name: &[u8], value: &[u8], tag: &[u8; 16]) -> bool {
    let mut expected = compute_config_tag(cfg_key, name, value);
    let ok = ct_eq(&expected, tag);
    expected.zeroize();
    ok
}

/// Non-UPX encrypted asset format:
///   [0..4]        opaque magic [0x48, 0xB3, 0x19, 0xE2]
///   [4..20]       16-byte nonce
///   [20..24]      u32 LE plaintext length
///   [24..24+len]  SHA-256-CTR ciphertext
///   [24+len..56+len] 32-byte HMAC-SHA256 tag over [0..24+len]
/// Key = HMAC-SHA256(asset_pepper, cert_sha256 || r_mix || bin_id || nonce).
/// Returns decrypted length on success, or 0 on auth/format/region failure.
#[inline(never)]
pub fn decrypt_asset(
    blob: &[u8],
    bin_id: u8,
    cert_sha: &[u8; 32],
    r_mix: &[u8; 32],
    out: &mut [u8],
) -> usize {
    if blob.len() < 56 {
        return 0;
    }
    if blob[0] != 0x48 || blob[1] != 0xB3 || blob[2] != 0x19 || blob[3] != 0xE2 {
        return 0;
    }
    let nonce = &blob[4..20];
    let pt_len = u32::from_le_bytes([blob[20], blob[21], blob[22], blob[23]]) as usize;
    if 24 + pt_len + 32 != blob.len() || pt_len > out.len() {
        return 0;
    }

    let apep = asset_pepper();
    let mut kmac = HmacSha256::new(apep.as_bytes());
    kmac.update(cert_sha);
    kmac.update(r_mix);
    kmac.update(&[bin_id]);
    kmac.update(nonce);
    let mut key = kmac.finalize();

    // Encrypt-then-MAC verify BEFORE decrypting a single byte
    let mut tmac = HmacSha256::new(&key);
    tmac.update(&blob[..24 + pt_len]);
    let mut expected_tag = tmac.finalize();
    let mut got_tag = [0u8; 32];
    got_tag.copy_from_slice(&blob[24 + pt_len..24 + pt_len + 32]);
    let ok = ct_eq_32(&expected_tag, &got_tag);
    expected_tag.zeroize();
    got_tag.zeroize();
    if !ok {
        key.zeroize();
        return 0;
    }

    // Native-speed SHA-256-CTR stream decrypt (only reached after MAC passes)
    let ct = &blob[24..24 + pt_len];
    unsafe { _bh_c1(key.as_ptr(), nonce.as_ptr(), ct.as_ptr(), out.as_mut_ptr(), pt_len) };
    key.zeroize();
    pt_len
}
