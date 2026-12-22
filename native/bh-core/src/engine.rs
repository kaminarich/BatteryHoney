//! Core CPU cluster limiting, write-order, verification, and charging decision
//! logic — compiled through Amice LLVM CFF/BCF/MBA/Indirect-Branch passes.

use crate::obf::{k32, k64, opaque_u64};

macro_rules! enc32 {
    ($v:expr, $m:expr, $o:expr) => {
        k32((($v as u32).wrapping_add($o as u32)) ^ ($m as u32), $m as u32, $o as u32)
    };
}

macro_rules! enc64 {
    ($v:expr, $m:expr, $o:expr) => {
        k64((($v as u64).wrapping_add($o as u64)) ^ ($m as u64), $m as u64, $o as u64)
    };
}

/// Clamps raw user percentage into [30, 100] using runtime-decoded bounds.
#[inline(never)]
pub fn clamp_percent(raw: i64) -> u32 {
    let lo = enc64!(30, 0x91A4_5217, 0x1D) as i64;
    let hi = enc64!(100, 0x4E32_88C1, 0x2F) as i64;
    let mut v = raw;
    if v < lo {
        v = lo;
    }
    if v > hi {
        v = hi;
    }
    v as u32
}

/// Computes (target_freq_khz, chosen_step_khz) for a cluster at `pct`%.
/// * pct >= 100 -> (hw_max, hw_max)
/// * steps non-empty -> largest step <= target (or steps[0] if below min step)
/// * steps empty -> target clamped to [hw_min, hw_max] (kernel snaps)
#[inline(never)]
pub fn choose_limit_core(
    hw_min: u64,
    hw_max: u64,
    steps: &[u64],
    pct: u32,
) -> (u64, u64) {
    let full = enc32!(100, 0x73B1_229A, 0x13);
    let denom = enc64!(100, 0x29F4_61C8, 0x25);
    let lo_pct = enc32!(30, 0x55E0_19B3, 0x37);

    // Independent entangled region guard (defeats single-branch startup patching)
    if crate::region::is_region_locked(None) {
        return (hw_max, hw_max);
    }

    // Opaque state machine with decoy transition
    let mut state = opaque_u64(1);
    let mut target = hw_max;
    let mut chosen = hw_max;
    let clamped_pct = if pct < lo_pct { lo_pct } else { pct };

    loop {
        match state {
            1 => {
                if clamped_pct >= full {
                    target = hw_max;
                    chosen = hw_max;
                    state = opaque_u64(4);
                } else {
                    target = hw_max.saturating_mul(clamped_pct as u64) / denom;
                    state = opaque_u64(2);
                }
            }
            2 => {
                if steps.is_empty() {
                    chosen = if target < hw_min {
                        hw_min
                    } else if target > hw_max {
                        hw_max
                    } else {
                        target
                    };
                    state = opaque_u64(4);
                } else {
                    chosen = steps[0];
                    let mut found = false;
                    for &s in steps {
                        if s <= target && (!found || s > chosen) {
                            chosen = s;
                            found = true;
                        }
                    }
                    state = opaque_u64(4);
                }
            }
            // Decoy branch
            3 => {
                chosen = hw_min ^ hw_max;
                state = opaque_u64(4);
            }
            _ => break,
        }
    }
    (target, chosen)
}

/// Assigns cluster role ID:
/// 0 = Single, 1 = Efficiency, 2 = Mid, 3 = Performance, 4 = Prime
#[inline(never)]
pub fn classify_role_core(hw_max: u64, lowest: u64, highest: u64, tier_count: usize) -> u8 {
    let one = enc64!(1, 0x1A2B_3C4D, 0x11) as usize;
    let three = enc64!(3, 0x5E6F_7A8B, 0x23) as usize;
    if tier_count <= one {
        0
    } else if hw_max == lowest {
        1
    } else if hw_max == highest {
        if tier_count >= three { 4 } else { 3 }
    } else {
        2
    }
}

/// Computes strict kernel write order to guarantee `scaling_min_freq <= scaling_max_freq`:
/// Returns (first_knob, first_val, second_knob, second_val) where knob 0 = Min, 1 = Max.
/// * Restore / 100%: Max = hw_max FIRST, then Min = hw_min.
/// * Limit (< 100%): Min = hw_min FIRST, then Max = chosen.
#[inline(never)]
pub fn write_order_core(
    restoring: bool,
    pct: u32,
    hw_min: u64,
    hw_max: u64,
    chosen: u64,
) -> (u8, u64, u8, u64) {
    let full = enc32!(100, 0x62C9_4410, 0x1B);
    let k_min = enc32!(0, 0x3311_2244, 0x07) as u8;
    let k_max = enc32!(1, 0x7755_8866, 0x0D) as u8;
    if restoring || pct >= full {
        (k_max, hw_max, k_min, hw_min)
    } else {
        (k_min, hw_min, k_max, chosen)
    }
}

/// Read-back verification verdict code:
/// 0 = exact OK
/// 1 = OK (kernel snapped)
/// 2 = OK (held tighter by thermal/perf constraint while limiting)
/// 3 = MISMATCH (restored held tighter)
/// 4 = MISMATCH (max above intended)
/// 5 = MISMATCH (min below intended)
/// 6 = FAILED (unreadable)
#[inline(never)]
pub fn judge_verify_core(
    has_min: bool,
    rmin: u64,
    has_max: bool,
    rmax: u64,
    want_min: u64,
    want_max: u64,
    hw_max: u64,
    allow_snap: bool,
    restoring: bool,
) -> u8 {
    if !has_min || !has_max {
        return 6;
    }
    if rmin == want_min && rmax == want_max {
        return 0;
    }
    if allow_snap && rmin >= want_min && rmin <= rmax && rmax <= hw_max {
        return 1;
    }
    if !restoring && rmax <= want_max && rmin >= want_min && rmin <= rmax {
        return 2;
    }
    if restoring && rmax <= want_max && rmin >= want_min && rmin <= rmax {
        return 3;
    }
    if rmax > want_max {
        return 4;
    }
    if rmin < want_min {
        return 5;
    }
    4
}

/// Decides target CPU limiter state from mode, screen state, standby %, and screen-on %.
/// Screen state: 0 = OFF, 1 = ON, 2 = UNKNOWN (treated as ON).
/// Packed return u64:
///   bits 0..=1: kind (0 = Unlimited, 1 = StandbyLimited, 2 = ScreenOnLimited)
///   bits 8..=15: clamped percentage (30..=100)
#[inline(never)]
pub fn decide_cpu_mode_core(
    mode_on: bool,
    screen_state: u8,
    standby_pct: u32,
    screen_on_pct: u32,
    has_screen_on: bool,
) -> u64 {
    let full = enc32!(100, 0x8A15_39F0, 0x19);
    if !mode_on {
        return (full as u64) << 8;
    }
    if screen_state == 0 {
        let p = clamp_percent(standby_pct as i64);
        return 1u64 | ((p as u64) << 8);
    }
    if has_screen_on {
        let p = clamp_percent(screen_on_pct as i64);
        if p < full {
            return 2u64 | ((p as u64) << 8);
        }
    }
    (full as u64) << 8
}

/// Decides autocut action and sleep duration.
/// Packed return u64:
///   bits 0..=1: action (0 = none, 1 = cut, 2 = restore)
///   bits 8..=31: wait_ms (3000 or 10000)
#[inline(never)]
pub fn decide_autocut_core(target: u32, capacity: u32, currently_cut: bool) -> u64 {
    let fast_ms = enc64!(3000, 0x41F2_8C10, 0x2B);
    let slow_ms = enc64!(10000, 0x9E05_11A4, 0x3D);
    if target == 0 || crate::region::is_region_locked(None) {
        let act = if currently_cut { 2u64 } else { 0u64 };
        return act | (slow_ms << 8);
    }
    if capacity >= target {
        let act = if !currently_cut { 1u64 } else { 0u64 };
        return act | (fast_ms << 8);
    }
    if capacity > 0 && currently_cut {
        return 2u64 | (slow_ms << 8);
    }
    let w = if currently_cut { fast_ms } else { slow_ms };
    w << 8
}

/// Evaluates current_now threshold (50_000 uA) using runtime-decoded constant.
#[inline(never)]
pub fn is_current_stopped_core(abs_ua: i64) -> bool {
    let thresh = enc64!(50_000, 0x3A81_D504, 0x4F) as i64;
    abs_ua < thresh
}

/// Classifies a candidate charging sysfs/procfs path with encrypted substring checks:
/// bit 0 (1): unsafe node (never touch)
/// bit 1 (2): inverted polarity (write 1 to disable, 0 to enable)
/// bit 2 (4): mtk current_cmd special format ("0 0\n" / "1 0\n")
/// bit 3 (8): constant_charge_current_max special format ("3000000\n" / "0\n")
#[inline(never)]
pub fn classify_charge_path_core(path: &[u8]) -> u8 {
    let mut flags: u8 = 0;

    let contains = |hay: &[u8], needle: &[u8]| -> bool {
        if needle.is_empty() || needle.len() > hay.len() {
            return false;
        }
        let mut i = 0;
        while i + needle.len() <= hay.len() {
            if &hay[i..i + needle.len()] == needle {
                return true;
            }
            i += 1;
        }
        false
    };

    // Unsafe checks (zeroized per check)
    let u0 = crate::zbytes!(b"battery/suspend");
    let u1 = crate::zbytes!(b"gauge");
    let u2 = crate::zbytes!(b"temp");
    let u3 = crate::zbytes!(b"status");
    let u4 = crate::zbytes!(b"current_now");
    let u5 = crate::zbytes!(b"voltage");
    let u6 = crate::zbytes!(b"current_avg");
    let u7 = crate::zbytes!(b"capacity");
    if contains(path, u0.as_bytes())
        || contains(path, u1.as_bytes())
        || contains(path, u2.as_bytes())
        || contains(path, u3.as_bytes())
        || contains(path, u4.as_bytes())
        || contains(path, u5.as_bytes())
        || contains(path, u6.as_bytes())
        || contains(path, u7.as_bytes())
    {
        flags |= 1;
    }

    // Inverted polarity checks
    let i0 = crate::zbytes!(b"disable");
    let i1 = crate::zbytes!(b"suspend");
    let i2 = crate::zbytes!(b"bypass");
    let i3 = crate::zbytes!(b"tran_");
    if contains(path, i0.as_bytes())
        || contains(path, i1.as_bytes())
        || contains(path, i2.as_bytes())
        || contains(path, i3.as_bytes())
    {
        flags |= 2;
    }

    // MTK current_cmd check
    let m0 = crate::zbytes!(b"/proc/mtk_battery_cmd/current_cmd");
    if path == m0.as_bytes() {
        flags |= 4;
    }

    // constant_charge_current_max check
    let c0 = crate::zbytes!(b"constant_charge_current_max");
    if contains(path, c0.as_bytes()) {
        flags |= 8;
    }

    flags
}

/// Decodes common file modes / charge current constants at runtime.
/// kind: 0 = 0o644, 1 = 0o444, 2 = 3_000_000, 3 = 10 (swappiness idle), 4 = 15 (guard secs), 5 = 60 (idle secs)
#[inline(never)]
pub fn runtime_const_core(kind: u32) -> u64 {
    match kind {
        0 => enc64!(0o644, 0x714B_2298, 0x15),
        1 => enc64!(0o444, 0x5219_88A3, 0x29),
        2 => enc64!(3_000_000, 0xA4F0_31C7, 0x3B),
        3 => enc64!(10, 0x19C2_64E0, 0x4D),
        4 => enc64!(15, 0x83D5_110F, 0x57),
        5 => enc64!(60, 0xC610_48B2, 0x63),
        _ => enc64!(100, 0x4482_9E31, 0x71),
    }
}
