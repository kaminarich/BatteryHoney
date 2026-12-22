//! Direct raw Linux/Android syscalls (aarch64 `svc #0` / x86_64 `syscall`) +
//! dynamic symbol lookup for Android Bionic `__system_property_get`.

use core::arch::asm;
use core::ffi::c_void;
use crate::obf::k64;

macro_rules! enc64 {
    ($v:expr, $m:expr, $o:expr) => {
        k64((($v as u64).wrapping_add($o as u64)) ^ ($m as u64), $m as u64, $o as u64)
    };
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn sc0(nr: u64) -> isize {
    let ret: isize;
    asm!("svc #0", in("x8") nr, lateout("x0") ret, options(nostack));
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn sc1(nr: u64, a0: u64) -> isize {
    let ret: isize;
    asm!("svc #0", in("x8") nr, inout("x0") a0 => ret, options(nostack));
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn sc2(nr: u64, a0: u64, a1: u64) -> isize {
    let ret: isize;
    asm!("svc #0", in("x8") nr, inout("x0") a0 => ret, in("x1") a1, options(nostack));
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn sc3(nr: u64, a0: u64, a1: u64, a2: u64) -> isize {
    let ret: isize;
    asm!("svc #0", in("x8") nr, inout("x0") a0 => ret, in("x1") a1, in("x2") a2, options(nostack));
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn sc4(nr: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> isize {
    let ret: isize;
    asm!(
        "svc #0",
        in("x8") nr,
        inout("x0") a0 => ret,
        in("x1") a1,
        in("x2") a2,
        in("x3") a3,
        options(nostack)
    );
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sc0(nr: u64) -> isize {
    let ret: isize;
    asm!("syscall", inout("rax") nr => ret, out("rcx") _, out("r11") _, options(nostack));
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sc1(nr: u64, a0: u64) -> isize {
    let ret: isize;
    asm!("syscall", inout("rax") nr => ret, in("rdi") a0, out("rcx") _, out("r11") _, options(nostack));
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sc2(nr: u64, a0: u64, a1: u64) -> isize {
    let ret: isize;
    asm!("syscall", inout("rax") nr => ret, in("rdi") a0, in("rsi") a1, out("rcx") _, out("r11") _, options(nostack));
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sc3(nr: u64, a0: u64, a1: u64, a2: u64) -> isize {
    let ret: isize;
    asm!(
        "syscall",
        inout("rax") nr => ret,
        in("rdi") a0,
        in("rsi") a1,
        in("rdx") a2,
        out("rcx") _,
        out("r11") _,
        options(nostack)
    );
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sc4(nr: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> isize {
    let ret: isize;
    asm!(
        "syscall",
        inout("rax") nr => ret,
        in("rdi") a0,
        in("rsi") a1,
        in("rdx") a2,
        in("r10") a3,
        out("rcx") _,
        out("r11") _,
        options(nostack)
    );
    ret
}

#[cfg(target_arch = "aarch64")]
mod nr {
    pub const FCHMODAT: u64 = 53;
    pub const OPENAT: u64 = 56;
    pub const UNLINKAT: u64 = 35;
    pub const CLOSE: u64 = 57;
    pub const GETDENTS64: u64 = 61;
    pub const LSEEK: u64 = 62;
    pub const READ: u64 = 63;
    pub const READLINKAT: u64 = 78;
    pub const FSTAT: u64 = 80;
    pub const CLOCK_GETTIME: u64 = 113;
    pub const GETEUID: u64 = 175;
}

#[cfg(target_arch = "x86_64")]
mod nr {
    pub const READ: u64 = 0;
    pub const CLOSE: u64 = 3;
    pub const FSTAT: u64 = 5;
    pub const LSEEK: u64 = 8;
    pub const GETEUID: u64 = 107;
    pub const GETDENTS64: u64 = 217;
    pub const CLOCK_GETTIME: u64 = 228;
    pub const OPENAT: u64 = 257;
    pub const UNLINKAT: u64 = 263;
    pub const READLINKAT: u64 = 267;
    pub const FCHMODAT: u64 = 268;
}

pub const AT_FDCWD: i64 = -100;
pub const O_RDONLY: u64 = 0;
pub const O_CLOEXEC: u64 = 0o2000000;
pub const SEEK_SET: u64 = 0;
pub const SEEK_END: u64 = 2;
pub const CLOCK_REALTIME: u64 = 0;
pub const CLOCK_MONOTONIC: u64 = 1;

#[repr(C)]
pub struct Timespec {
    pub tv_sec: i64,
    pub tv_nsec: i64,
}

#[cfg(target_arch = "aarch64")]
#[repr(C)]
pub struct KernelStat {
    pub st_dev: u64,
    pub st_ino: u64,
    pub st_mode: u32,
    pub st_nlink: u32,
    pub st_uid: u32,
    pub st_gid: u32,
    pub st_rdev: u64,
    pub __pad1: u64,
    pub st_size: i64,
    pub st_blksize: i32,
    pub __pad2: i32,
    pub st_blocks: i64,
    pub st_atime: i64,
    pub st_atime_nsec: i64,
    pub st_mtime: i64,
    pub st_mtime_nsec: i64,
    pub st_ctime: i64,
    pub st_ctime_nsec: i64,
    pub __unused: [i32; 2],
}

#[cfg(target_arch = "x86_64")]
#[repr(C)]
pub struct KernelStat {
    pub st_dev: u64,
    pub st_ino: u64,
    pub st_nlink: u64,
    pub st_mode: u32,
    pub st_uid: u32,
    pub st_gid: u32,
    pub __pad0: i32,
    pub st_rdev: u64,
    pub st_size: i64,
    pub st_blksize: i64,
    pub st_blocks: i64,
    pub st_atime: i64,
    pub st_atime_nsec: i64,
    pub st_mtime: i64,
    pub st_mtime_nsec: i64,
    pub st_ctime: i64,
    pub st_ctime_nsec: i64,
    pub __unused: [i64; 3],
}

#[inline(never)]
pub fn open_ro(path_nul: &[u8]) -> isize {
    let flags = enc64!(O_RDONLY | O_CLOEXEC, 0x31A7_2091, 0x45);
    let num = enc64!(nr::OPENAT, 0x7E41_9023, 0x19);
    unsafe { sc4(num, AT_FDCWD as u64, path_nul.as_ptr() as u64, flags, 0) }
}

#[inline(never)]
pub fn close_fd(fd: isize) {
    if fd >= 0 {
        let num = enc64!(nr::CLOSE, 0x2B95_6610, 0x27);
        unsafe { sc1(num, fd as u64) };
    }
}

#[inline(never)]
pub fn read_fd(fd: isize, buf: &mut [u8]) -> isize {
    let num = enc64!(nr::READ, 0x8F12_44C9, 0x33);
    unsafe { sc3(num, fd as u64, buf.as_mut_ptr() as u64, buf.len() as u64) }
}

#[inline(never)]
pub fn lseek_fd(fd: isize, offset: i64, whence: u64) -> isize {
    let num = enc64!(nr::LSEEK, 0x5C80_11E7, 0x41);
    unsafe { sc3(num, fd as u64, offset as u64, whence) }
}

#[inline(never)]
pub fn fstat_fd(fd: isize, st: &mut KernelStat) -> isize {
    let num = enc64!(nr::FSTAT, 0x91D3_5288, 0x55);
    unsafe { sc2(num, fd as u64, st as *mut KernelStat as u64) }
}

#[inline(never)]
pub fn getdents64_fd(fd: isize, buf: &mut [u8]) -> isize {
    let num = enc64!(nr::GETDENTS64, 0x44A9_83F1, 0x67);
    unsafe { sc3(num, fd as u64, buf.as_mut_ptr() as u64, buf.len() as u64) }
}

#[inline(never)]
pub fn readlink_path(path_nul: &[u8], out: &mut [u8]) -> isize {
    let num = enc64!(nr::READLINKAT, 0x6D04_A2B5, 0x73);
    unsafe { sc4(num, AT_FDCWD as u64, path_nul.as_ptr() as u64, out.as_mut_ptr() as u64, out.len() as u64) }
}

#[inline(never)]
pub fn chmod_raw(path_nul: &[u8], mode: u32) -> isize {
    let num = enc64!(nr::FCHMODAT, 0x3F22_C910, 0x81);
    unsafe { sc4(num, AT_FDCWD as u64, path_nul.as_ptr() as u64, mode as u64, 0) }
}

#[inline(never)]
pub fn clock_ns(clk_id: u64) -> Option<u64> {
    let mut ts = Timespec { tv_sec: 0, tv_nsec: 0 };
    let num = enc64!(nr::CLOCK_GETTIME, 0xA817_553E, 0x91);
    let r = unsafe { sc2(num, clk_id, &mut ts as *mut Timespec as u64) };
    if r == 0 && ts.tv_sec >= 0 {
        Some((ts.tv_sec as u64).saturating_mul(1_000_000_000).saturating_add(ts.tv_nsec.max(0) as u64))
    } else {
        None
    }
}

#[inline(never)]
pub fn clock_secs() -> u64 {
    let mut ts = Timespec { tv_sec: 0, tv_nsec: 0 };
    let num = enc64!(nr::CLOCK_GETTIME, 0xA817_553E, 0x91);
    let r = unsafe { sc2(num, CLOCK_REALTIME, &mut ts as *mut Timespec as u64) };
    if r == 0 && ts.tv_sec > 0 { ts.tv_sec as u64 } else { 0 }
}

#[inline(never)]
pub fn geteuid_raw() -> u32 {
    let num = enc64!(nr::GETEUID, 0x1E65_B49C, 0xA3);
    unsafe { sc0(num) as u32 }
}

#[inline(never)]
pub fn unlink_raw(path_nul: &[u8]) -> isize {
    let num = enc64!(nr::UNLINKAT, 0x4C81_73D2, 0xB5);
    unsafe { sc3(num, AT_FDCWD as u64, path_nul.as_ptr() as u64, 0) }
}

/// Immediately unlinks this process's own executable from disk after self-seal verification
/// so no plaintext ELF remains readable in /data/local/tmp while the daemon runs.
#[inline(never)]
pub fn unlink_self_exe() -> i32 {
    let p_exe = crate::zbytes!(b"/proc/self/exe\0");
    let mut path = [0u8; 256];
    let n = readlink_path(p_exe.as_bytes(), &mut path[..255]);
    let mut rc = -1i32;
    if n > 0 && (n as usize) < 255 {
        path[n as usize] = 0;
        rc = unlink_raw(&path[..n as usize + 1]) as i32;
    }
    use zeroize::Zeroize;
    path.zeroize();
    rc
}

/// Reads an entire small file (up to `buf.len()`) via raw openat/read/close.
#[inline(never)]
pub fn read_small_file(path_nul: &[u8], buf: &mut [u8]) -> Option<usize> {
    let fd = open_ro(path_nul);
    if fd < 0 {
        return None;
    }
    let mut total = 0usize;
    while total < buf.len() {
        let n = read_fd(fd, &mut buf[total..]);
        if n <= 0 {
            break;
        }
        total += n as usize;
    }
    close_fd(fd);
    Some(total)
}

/// Reads a single environment variable from `/proc/self/environ` via raw syscalls.
#[inline(never)]
pub fn read_proc_env(key: &[u8], out: &mut [u8]) -> Option<usize> {
    let p = crate::zbytes!(b"/proc/self/environ\0");
    let fd = open_ro(p.as_bytes());
    if fd < 0 {
        return None;
    }
    let mut chunk = [0u8; 4096];
    let mut entry = [0u8; 256];
    let mut elen = 0usize;
    let mut found: Option<usize> = None;

    'outer: loop {
        let n = read_fd(fd, &mut chunk);
        if n <= 0 {
            break;
        }
        for &b in &chunk[..n as usize] {
            if b == 0 {
                if elen > key.len() && &entry[..key.len()] == key && entry[key.len()] == b'=' {
                    let vlen = (elen - key.len() - 1).min(out.len());
                    out[..vlen].copy_from_slice(&entry[key.len() + 1..key.len() + 1 + vlen]);
                    found = Some(vlen);
                    break 'outer;
                }
                elen = 0;
            } else if elen < entry.len() {
                entry[elen] = b;
                elen += 1;
            }
        }
    }
    close_fd(fd);
    use zeroize::Zeroize;
    chunk.zeroize();
    entry.zeroize();
    found
}

#[cfg(target_os = "android")]
extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const u8) -> *mut c_void;
}

/// Dynamically resolves Android Bionic `__system_property_get` via `dlsym`
/// with an encrypted symbol name (zero plaintext import in ELF PLT).
#[cfg(target_os = "android")]
#[inline(never)]
pub fn android_prop_get(name_nul: &[u8], out: &mut [u8; 96]) -> usize {
    let sym = crate::zbytes!(b"__system_property_get\0");
    // RTLD_DEFAULT on Android aarch64 bionic is 0 (NULL).
    let ptr = unsafe { dlsym(core::ptr::null_mut(), sym.as_ptr()) };
    if ptr.is_null() {
        return 0;
    }
    let func: extern "C" fn(*const u8, *mut u8) -> i32 = unsafe { core::mem::transmute(ptr) };
    let n = func(name_nul.as_ptr(), out.as_mut_ptr());
    if n > 0 { (n as usize).min(out.len()) } else { 0 }
}

#[cfg(not(target_os = "android"))]
#[inline(never)]
pub fn android_prop_get(_name_nul: &[u8], _out: &mut [u8; 96]) -> usize {
    let _ = core::ptr::null::<c_void>();
    0
}
