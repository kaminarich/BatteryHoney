//! Lightweight no_std SHA-256 and HMAC-SHA256 backed by un-obfuscated `_bh_c0` block compression.
//! All streaming/HMAC/padding state transitions stay inside Amice-obfuscated `bh-core`,
//! while raw 64-byte SHA-256 rounds run at native speed without CFF/BCF overhead.

use zeroize::Zeroize;

extern "C" {
    fn _bh_c0(state: *mut u32, blocks: *const u8, count: usize);
}

const IV: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
    0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

pub struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

impl Sha256 {
    pub fn new() -> Self {
        Self {
            state: IV,
            buf: [0u8; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);

        if self.buf_len > 0 {
            let need = 64 - self.buf_len;
            let take = data.len().min(need);
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                unsafe { _bh_c0(self.state.as_mut_ptr(), self.buf.as_ptr(), 1) };
                self.buf_len = 0;
            }
        }

        let full_blocks = data.len() / 64;
        if full_blocks > 0 {
            unsafe { _bh_c0(self.state.as_mut_ptr(), data.as_ptr(), full_blocks) };
            data = &data[full_blocks * 64..];
        }

        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_len.wrapping_mul(8);
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;

        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            unsafe { _bh_c0(self.state.as_mut_ptr(), self.buf.as_ptr(), 1) };
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        unsafe { _bh_c0(self.state.as_mut_ptr(), self.buf.as_ptr(), 1) };

        let mut out = [0u8; 32];
        for (i, w) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        self.state.zeroize();
        self.buf.zeroize();
        out
    }
}

pub struct HmacSha256 {
    inner: Sha256,
    opad_key: [u8; 64],
}

impl HmacSha256 {
    pub fn new(key: &[u8]) -> Self {
        let mut kblk = [0u8; 64];
        if key.len() > 64 {
            let mut kh = Sha256::new();
            kh.update(key);
            let digest = kh.finalize();
            kblk[..32].copy_from_slice(&digest);
        } else {
            kblk[..key.len()].copy_from_slice(key);
        }
        let mut ipad = [0u8; 64];
        let mut opad = [0u8; 64];
        for i in 0..64 {
            ipad[i] = kblk[i] ^ 0x36;
            opad[i] = kblk[i] ^ 0x5c;
        }
        kblk.zeroize();

        let mut inner = Sha256::new();
        inner.update(&ipad);
        ipad.zeroize();

        Self {
            inner,
            opad_key: opad,
        }
    }

    pub fn update(&mut self, data: &[u8]) {
        self.inner.update(data);
    }

    pub fn finalize(mut self) -> [u8; 32] {
        let mut inner_hash = self.inner.finalize();
        let mut outer = Sha256::new();
        outer.update(&self.opad_key);
        outer.update(&inner_hash);
        self.opad_key.zeroize();
        inner_hash.zeroize();
        outer.finalize()
    }
}
