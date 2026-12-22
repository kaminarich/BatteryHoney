#![no_std]

use sha2::digest::generic_array::GenericArray;
use sha2::{Digest, Sha256};

/// Prevents LTO from dropping `_bh_c0` and `_bh_c1` before static archive resolution.
#[inline(never)]
pub fn anchor() {
    core::hint::black_box(_bh_c0 as usize);
    core::hint::black_box(_bh_c1 as usize);
}

/// Un-obfuscated NIST SHA-256 64-byte block compression (with ARMv8 SHA2 / x86 SHA-NI auto-dispatch).
#[no_mangle]
pub unsafe extern "C" fn _bh_c0(state: *mut u32, blocks: *const u8, count: usize) {
    if state.is_null() || blocks.is_null() || count == 0 {
        return;
    }
    let st = &mut *(state as *mut [u32; 8]);
    let mut i = 0usize;
    while i < count {
        let mut blk = [0u8; 64];
        core::ptr::copy_nonoverlapping(blocks.add(i * 64), blk.as_mut_ptr(), 64);
        let ga = [*GenericArray::from_slice(&blk)];
        sha2::compress256(st, &ga);
        i += 1;
    }
}

/// Un-obfuscated SHA-256-CTR stream XOR (called ONLY after Amice-obfuscated Encrypt-then-MAC succeeds).
#[no_mangle]
pub unsafe extern "C" fn _bh_c1(
    key: *const u8,
    nonce: *const u8,
    ct: *const u8,
    out: *mut u8,
    len: usize,
) {
    if key.is_null() || nonce.is_null() || ct.is_null() || out.is_null() || len == 0 {
        return;
    }
    let k = core::slice::from_raw_parts(key, 32);
    let n = core::slice::from_raw_parts(nonce, 16);
    let src = core::slice::from_raw_parts(ct, len);
    let dst = core::slice::from_raw_parts_mut(out, len);

    let mut offset = 0usize;
    let mut ctr = 0u32;
    while offset < len {
        let mut h = Sha256::new();
        h.update(k);
        h.update(n);
        h.update(ctr.to_le_bytes());
        let ks = h.finalize();
        let take = (len - offset).min(32);
        let mut j = 0;
        while j < take {
            dst[offset + j] = src[offset + j] ^ ks[j];
            j += 1;
        }
        offset += take;
        ctr = ctr.wrapping_add(1);
    }
}
