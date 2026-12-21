// SPDX-License-Identifier: GPL-2.0
//! Ferrinux jiffies core — the `kernel/time/timer.c` jiffies legs plus
//! the `include/linux/jiffies.h` comparison macros (pinned v7.3.9).
//!
//! Scope at F.7c (docs/design/f7c-first-live-irq-notes.md): the tick
//! era needs exactly `jiffies_64`, `do_timer()`, `jiffies_lock` /
//! `jiffies_seq` and the wrap-safe comparisons. The timer wheel
//! (`wheel.rs`) and `calc_global_load()` (`loadavg.rs`, the second
//! leg of `do_timer`) landed in the timer-wheel era; the
//! `get_jiffies_64`'s seqcount read loop landed below.
#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]

pub mod loadavg;
pub mod wheel;

/// `CONFIG_HZ` — the single workspace source is the clocksource crate
/// (pinned reference .config `CONFIG_HZ=1000`); re-exported so the
/// time layer follows upstream's Kconfig visibility.
pub use clocksource::CONFIG_HZ;

/// `INITIAL_JIFFIES` (include/linux/jiffies.h:316):
/// `((unsigned long)(unsigned int) (-300*HZ))`.
pub const INITIAL_JIFFIES: u64 = (-300i64 * CONFIG_HZ as i64) as u32 as u64;

/// `u64 jiffies_64` (timer.c:61). Upstream statically initializes it
/// to `INITIAL_JIFFIES`; the Ferrinux load image carries `.bss` zeros
/// and the payload executes the C link-time init once at the
/// `rust_main` head (the M-B.12d statics precedent — same contract as
/// the F.6d era's payload-side copy, which migrated here at F.7c).
///
/// `jiffies` on 64-bit is `jiffies_64` itself (jiffies.h:17-24).
///
/// # Concurrency
///
/// Writers hold `JIFFIES_LOCK` and bracket `jiffies_seq` exactly as
/// `tick_periodic()` does (tick-common.c:90-95); readers of the raw
/// field are the era-typical lockless `delay_with_tsc` spin
/// (io_apic.c:1489-1491) which C also performs unsynchronized.
pub static mut JIFFIES_64: u64 = 0;

/// `DEFINE_RAW_SPINLOCK(jiffies_lock)` (jiffies.c:49). Single
/// hardware-thread boot era: the lock models the C lock's held/free
/// state; taking it while held is a genuine state corruption and
/// returns `false` (the caller treats it as an explicit out-of-model
/// condition — never a silent double-take).
pub static mut JIFFIES_LOCK_HELD: bool = false;

/// `seqcount_raw_spinlock_t jiffies_seq` (jiffies.c:50). Raw
/// even/odd counter — write_seqcount_begin makes it odd,
/// write_seqcount_end even (seqlock.h). Read-side retry loops are a
/// later consumer (get_jiffies_64); the counter state itself is live
/// from F.7c because `tick_periodic()` writes it every tick.
pub static mut JIFFIES_SEQ: u32 = 0;

/// `raw_spin_lock(&jiffies_lock)`. Returns false if already held.
pub fn jiffies_lock() -> bool {
    // SAFETY: single hardware thread boot era; the state machine
    // below reproduces the C lock's acquire-fail semantics.
    unsafe {
        if JIFFIES_LOCK_HELD {
            return false;
        }
        JIFFIES_LOCK_HELD = true;
    }
    true
}

/// `raw_spin_unlock(&jiffies_lock)`.
pub fn jiffies_unlock() {
    // SAFETY: as above; the caller holds the lock.
    unsafe {
        JIFFIES_LOCK_HELD = false;
    }
}

/// `write_seqcount_begin(&jiffies_seq)` (seqlock.h:606-610: the
/// ` preempt`-write pairs are modeled by the ordered counter bump).
pub fn jiffies_seq_begin() {
    // SAFETY: writer holds jiffies_lock.
    unsafe {
        JIFFIES_SEQ = JIFFIES_SEQ.wrapping_add(1);
    }
}

/// `write_seqcount_end(&jiffies_seq)`.
pub fn jiffies_seq_end() {
    // SAFETY: writer holds jiffies_lock.
    unsafe {
        JIFFIES_SEQ = JIFFIES_SEQ.wrapping_add(1);
    }
}

/// `loadavg::LoadAvgState` (loadavg.c:60-62) — the payload's
/// `calc_load_tasks` / `calc_load_update` / `avenrun[3]`.
pub static mut LOADAVG: loadavg::LoadAvgState = loadavg::LoadAvgState::new();

/// `void do_timer(unsigned long ticks)` (timer.c:2838-2843):
/// `jiffies_64 += ticks; calc_global_load();`.
///
/// The caller holds `jiffies_lock` and brackets `jiffies_seq`
/// (documented "Must hold jiffies_lock", :2837). The
/// `calc_global_load()` leg rotates the load-average estimates
/// every LOAD_FREQ (loadavg.rs; the NO_HZ fold is the recorded
/// zero-delta seam until the scheduler idle era).
pub fn do_timer(ticks: u64) {
    // SAFETY: the lock discipline is the caller's, matching upstream.
    unsafe {
        JIFFIES_64 = JIFFIES_64.wrapping_add(ticks);
        if LOADAVG.calc_load_update == 0 {
            // `init_sched`'s `calc_load_update = jiffies +
            // LOAD_FREQ` (core.c:9197) — the boot slice's first
            // do_timer seeds it (the sched init era is later).
            LOADAVG.calc_load_update = JIFFIES_64.wrapping_add(loadavg::LOAD_FREQ);
        }
        loadavg::calc_global_load(&mut *core::ptr::addr_of_mut!(LOADAVG), JIFFIES_64, 0);
    }
}

/// `time_after(a, b)` (jiffies.h:402-405 via the `time_after` type
/// pair): `((long)(b) - (long)(a)) < 0` — the wrap-safe "is `a` past
/// `b`" test. The parameters are the C `(long)` casts (x86-64: the
/// bit-preserving `as i64` of the u64 jiffies values).
#[must_use]
pub const fn time_after(a: i64, b: i64) -> bool {
    b.wrapping_sub(a) < 0
}

/// `time_after_eq(a, b)` (jiffies.h:408-411).
#[must_use]
pub const fn time_after_eq(a: i64, b: i64) -> bool {
    b.wrapping_sub(a) <= 0
}

/// `time_before(a, b)` (jiffies.h:414-417).
#[must_use]
pub const fn time_before(a: i64, b: i64) -> bool {
    time_after(b, a)
}

/// `time_before_eq(a, b)` (jiffies.h:420-423) — the
/// `delay_with_tsc`/`delay_without_tsc` loop condition
/// (io_apic.c:1490).
#[must_use]
pub const fn time_before_eq(a: i64, b: i64) -> bool {
    time_after_eq(b, a)
}

/// `read_seqcount_begin(&jiffies_seq)` (seqlock.h: the value read +
/// odd-retry loop). The retry side is [`jiffies_seq_retry`].
#[must_use]
pub fn jiffies_seq_read_begin() -> u32 {
    // SAFETY: era-typical lockless read (the writers hold
    // jiffies_lock; single boot CPU makes the observation atomic).
    loop {
        let seq = unsafe { JIFFIES_SEQ };
        if seq & 1 == 0 {
            return seq;
        }
        core::hint::spin_loop();
    }
}

/// `read_seqcount_retry(&jiffies_seq, start)` (seqlock.h): odd
/// during the read, or the sequence moved.
#[must_use]
pub fn jiffies_seq_retry(start: u32) -> bool {
    // SAFETY: as above.
    let now = unsafe { JIFFIES_SEQ };
    (now & 1) != 0 || now != start
}


/// `get_jiffies_64()` (jiffies.c:47-57): the seqcount retry
/// loop — read the sequence, read `jiffies_64`, retry while
/// the sequence moved (odd = writer mid-update). The reader
/// is a parameter so host cells can script a writer
/// interleaving; production passes the volatile read.
pub fn get_jiffies_64_from(mut read: impl FnMut() -> u64) -> u64 {
    loop {
        let seq = jiffies_seq_read_begin();
        let ret = read();
        if !jiffies_seq_retry(seq) {
            return ret;
        }
    }
}

/// `get_jiffies_64()` (jiffies.c:47-57) over the live
/// `JIFFIES_64`.
#[must_use]
pub fn get_jiffies_64() -> u64 {
    get_jiffies_64_from(|| {
        // SAFETY: lockless era read (jiffies_seq guards the
        // coherence; the writers hold jiffies_lock).
        unsafe { core::ptr::read_volatile(core::ptr::addr_of!(JIFFIES_64)) }
    })
}
