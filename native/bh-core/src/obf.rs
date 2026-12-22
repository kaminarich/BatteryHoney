//! Obfuscated constants, split key material, and zeroizing string helpers.

use core::ptr;
use zeroize::Zeroize;

/// Prevents LLVM from constant-folding obfuscated constants before Amice MBA runs.
#[inline(never)]
pub fn opaque_u64(v: u64) -> u64 {
    unsafe { ptr::read_volatile(&v) }
}

/// Decodes a runtime u64 constant from mixed inputs so recognizable immediates
/// do not sit directly in disassembly.
#[inline(always)]
pub fn k64(a: u64, b: u64, c: u64) -> u64 {
    (opaque_u64(a) ^ opaque_u64(b)).wrapping_sub(opaque_u64(c))
}

#[inline(always)]
pub fn k32(a: u32, b: u32, c: u32) -> u32 {
    k64(a as u64, b as u64, c as u64) as u32
}

/// Constant-time 32-byte equality comparison.
#[inline(never)]
pub fn ct_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff: u8 = 0;
    let mut i = 0;
    while i < 32 {
        diff |= a[i] ^ b[i];
        i += 1;
    }
    opaque_u64(diff as u64) == 0
}

/// Constant-time slice equality comparison.
#[inline(never)]
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    let mut i = 0;
    while i < a.len() {
        diff |= a[i] ^ b[i];
        i += 1;
    }
    opaque_u64(diff as u64) == 0
}

/// Stack-allocated decrypted byte buffer that deterministically zeroizes on drop.
pub struct ZBuf<const N: usize> {
    buf: [u8; N],
}

impl<const N: usize> ZBuf<N> {
    #[inline(always)]
    pub fn new(raw: [u8; N]) -> Self {
        Self { buf: raw }
    }

    #[inline(always)]
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }

    #[inline(always)]
    pub fn as_ptr(&self) -> *const u8 {
        self.buf.as_ptr()
    }
}

impl<const N: usize> Drop for ZBuf<N> {
    #[inline(never)]
    fn drop(&mut self) {
        self.buf.zeroize();
    }
}

/// Decrypts a byte literal via obfstr (unique per-site compile-time key) into a
/// stack buffer that is volatile-zeroized automatically when it leaves scope.
#[macro_export]
macro_rules! zbytes {
    ($lit:literal) => {
        $crate::obf::ZBuf::new(*::obfstr::obfbytes!($lit))
    };
}

/// Reconstructs the pinned release signing certificate SHA-256 digest
/// (CN=kaminarich) from 4 split masked 64-bit chunks into a zeroizable buffer.
/// Target hex: 054042c4c08331dcc69b623b47308a2e23846597448e0e1a9c7aac9211d68a65
#[inline(never)]
pub fn pinned_cert_sha256() -> ZBuf<32> {
    let mut out = [0u8; 32];
    let c0 = k64(0x9E752C9913AC69F1, 0x9B356E5DD32F5BFC, 0x0000000000000031).to_be_bytes();
    let c1 = k64(0x41D219842A7CD3EE, 0x87497BBF6D4C596F, 0x0000000000000053).to_be_bytes();
    let c2 = k64(0xB4193E427F61924D, 0x979D5BD53BEF9CDE, 0x0000000000000079).to_be_bytes();
    let c3 = k64(0x2F41D3886C1454D4, 0xB33B7F1A7DC2DFD4, 0x000000000000009B).to_be_bytes();
    out[0..8].copy_from_slice(&c0);
    out[8..16].copy_from_slice(&c1);
    out[16..24].copy_from_slice(&c2);
    out[24..32].copy_from_slice(&c3);
    ZBuf::new(out)
}

/// Reconstructs the 32-byte application binding pepper (split & masked).
#[inline(never)]
pub fn app_pepper() -> ZBuf<32> {
    let mut out = [0u8; 32];
    let p0 = k64(0xA7C3_519E_28D4_6F11, 0x518A_C412_9E31_D2A4, 0x0000_0000_0000_0037).to_be_bytes();
    let p1 = k64(0x3B91_E27F_80C5_14AA, 0xC620_7A1B_44E9_83F1, 0x0000_0000_0000_0059).to_be_bytes();
    let p2 = k64(0xD408_9F33_1C72_AB55, 0x7E41_2D88_A905_3C1E, 0x0000_0000_0000_007B).to_be_bytes();
    let p3 = k64(0x61F4_83BC_59E0_274D, 0x9B12_E740_126A_D590, 0x0000_0000_0000_009D).to_be_bytes();
    out[0..8].copy_from_slice(&p0);
    out[8..16].copy_from_slice(&p1);
    out[16..24].copy_from_slice(&p2);
    out[24..32].copy_from_slice(&p3);
    ZBuf::new(out)
}

/// Reconstructs the 32-byte asset decryption pepper (split & masked).
#[inline(never)]
pub fn asset_pepper() -> ZBuf<32> {
    let mut out = [0u8; 32];
    let p0 = k64(0x8842_F19A_30E7_5B1C, 0x1D94_662B_7780_CA31, 0x0000_0000_0000_0019).to_be_bytes();
    let p1 = k64(0x4E19_C873_B520_916D, 0xA2F0_55C1_684E_37B2, 0x0000_0000_0000_0043).to_be_bytes();
    let p2 = k64(0xC3A7_095E_F412_886B, 0x3518_B2C4_89E7_1140, 0x0000_0000_0000_0061).to_be_bytes();
    let p3 = k64(0x79D0_44A1_E268_3F94, 0xE182_9C37_4B51_A026, 0x0000_0000_0000_0085).to_be_bytes();
    out[0..8].copy_from_slice(&p0);
    out[8..16].copy_from_slice(&p1);
    out[16..24].copy_from_slice(&p2);
    out[24..32].copy_from_slice(&p3);
    ZBuf::new(out)
}

/// Reconstructs the 32-byte self-ELF seal mask (split & masked).
#[inline(never)]
pub fn seal_mask() -> ZBuf<32> {
    let mut out = [0u8; 32];
    let m0 = k64(0x52E1_9A7C_403B_D815, 0xB827_3F14_E692_45C3, 0x0000_0000_0000_0023).to_be_bytes();
    let m1 = k64(0x9C44_17E8_63B9_20F1, 0x41A3_88D5_2E70_9C64, 0x0000_0000_0000_0047).to_be_bytes();
    let m2 = k64(0x1F86_C350_A94E_7B22, 0xD4E9_516A_38C1_0F79, 0x0000_0000_0000_006D).to_be_bytes();
    let m3 = k64(0xE039_74B2_15D6_8C4A, 0x6A71_29E8_83F4_B21D, 0x0000_0000_0000_0089).to_be_bytes();
    out[0..8].copy_from_slice(&m0);
    out[8..16].copy_from_slice(&m1);
    out[16..24].copy_from_slice(&m2);
    out[24..32].copy_from_slice(&m3);
    ZBuf::new(out)
}
