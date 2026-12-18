// SPDX-License-Identifier: GPL-2.0-only
//! F.6a — the jiffies clocksource family (`kernel/time/jiffies.c`).
//!
//! Frozen v7.3.9 `d88db0afbbce`:
//! - `clocksource_jiffies` (:32-40): name "jiffies", rating 1
//!   ("lowest valid rating"), `.read = jiffies_read` (the jiffies
//!   counter — the runtime counter object is the F.6c tick-era
//!   obligation), `.mask = CLOCKSOURCE_MASK(32)`, `.mult = TICK_NSEC
//!   << JIFFIES_SHIFT`, `.shift = JIFFIES_SHIFT`, `.max_cycles = 10`
//!   (the pre-registration placeholder — update_max_deferment
//!   overwrites); NO flags (not even CONTINUOUS — the watchdog
//!   eligibility gate the goldens prove: refined/jiffies never become
//!   the watchdog).
//! - `clocksource_default_clock` (:63-71): the LAZY registration
//!   (modeled on the framework `default_clock`).
//! - `register_refined_jiffies(cycles_per_second)` (:75-99): the
//!   jiffies COPY + name "refined-jiffies" + rating++ + the PIT
//!   frequency mult: cycles_per_tick = (cps + HZ/2)/HZ; shift_hz =
//!   (cps << 8) + cycles_per_tick/2, /= cycles_per_tick;
//!   nsec_per_tick = (NSEC_PER_SEC << 8) + shift_hz/2, /= shift_hz;
//!   mult = (u32)nsec_per_tick << JIFFIES_SHIFT. x86 caller:
//!   setup_arch -> register_refined_jiffies(PIT_TICK_RATE)
//!   (arch/x86/kernel/setup.c:1283; PIT_TICK_RATE 1193182 —
//!   asm/i8254.h).

use crate::framework::{Clocksource, CsName};
use crate::{jiffies_shift, tick_nsec, CONFIG_HZ, NSEC_PER_SEC};

/// `PIT_TICK_RATE` (asm/i8254.h — 1193182 Hz).
pub const PIT_TICK_RATE: u32 = 1_193_182;

/// The `clocksource_jiffies` static (pre-registration state — the
/// framework's update_freq_scale then re-derives maxadj/max_cycles/
/// max_idle_ns exactly like the existing golden-pinned
/// `register_jiffies_clocksource`).
pub const fn clocksource_jiffies() -> Clocksource {
    let shift = jiffies_shift(CONFIG_HZ);
    let mult = (tick_nsec(CONFIG_HZ) << shift) as u32;
    let mut cs = Clocksource::new(
        CsName::new(b"jiffies"),
        1,
        crate::clocksource_mask(32),
        0, // NO flags (frozen).
    );
    cs.mult = mult;
    cs.shift = shift;
    cs.max_cycles = 10;
    cs
}

/// The `register_refined_jiffies` mult leg (:86-96) at the pinned
/// `CONFIG_HZ` and `PIT_TICK_RATE`.
pub const fn refined_jiffies_mult(cps: u32) -> u32 {
    let hz = CONFIG_HZ as u64;
    let cps = cps as u64;
    // cycles_per_tick = (cycles_per_second + HZ/2)/HZ
    let cycles_per_tick = (cps + hz / 2) / hz;
    // shift_hz = (cps << 8) + cycles_per_tick/2; do_div(shift_hz,
    // cycles_per_tick)
    let mut shift_hz = (cps << 8) + cycles_per_tick / 2;
    shift_hz /= cycles_per_tick;
    // nsec_per_tick = (NSEC_PER_SEC << 8) + shift_hz/2;
    // do_div(nsec_per_tick, (u32)shift_hz)
    let mut nsec_per_tick = (NSEC_PER_SEC << 8) + shift_hz / 2;
    nsec_per_tick /= (shift_hz as u32) as u64;
    (nsec_per_tick as u32) << jiffies_shift(CONFIG_HZ)
}

/// The refined_jiffies static (the jiffies copy after the register
/// legs: name, rating++, PIT mult — the shift stays JIFFIES_SHIFT).
pub const fn clocksource_refined_jiffies() -> Clocksource {
    let mut cs = clocksource_jiffies();
    cs.name = CsName::new(b"refined-jiffies");
    cs.rating += 1; // "rating++" (:83)
    cs.mult = refined_jiffies_mult(PIT_TICK_RATE);
    cs
}
