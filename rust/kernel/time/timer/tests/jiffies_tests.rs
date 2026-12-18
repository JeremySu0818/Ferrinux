//! Host cells for the F.7c jiffies core: the wrap-safe comparisons,
//! the `INITIAL_JIFFIES` pin and the `jiffies_lock`/`jiffies_seq`
//! state machine. All cells touching the crate statics run inside
//! the single `jiffies_state_machine` cell (the harness runs
//! separate `#[test]`s on separate threads; the statics have no
//! locking — same discipline as the other F.7c suites).
use time_timer::*;

#[test]
fn time_after_wrap_semantics() {
    // `time_after(a, b)`: `((long)(b) - (long)(a)) < 0` — plain
    // ordering away from the wrap.
    assert!(time_after(10, 5));
    assert!(!time_after(5, 10));
    assert!(!time_after(5, 5));
    assert!(time_after_eq(5, 5));
    assert!(!time_after_eq(4, 5));
    assert!(time_before(5, 10));
    assert!(time_before_eq(5, 5));
    assert!(!time_before_eq(6, 5));

    // The wrap: `a` has crossed 2^64 past `b` (b near i64::MAX,
    // a just past the wrap). `b - a` wraps to a negative
    // difference, so `a` is AFTER `b`.
    let b = i64::MAX - 5;
    let a = i64::MIN + 4;
    assert!(time_after(a, b), "wrapped a must be after b");
    assert!(time_before(b, a));
    assert!(!time_after(b, a));
    assert!(time_before_eq(b, a));

    // The F.7c use: `timer_irq_works`' receipt test
    // `time_after(jiffies, t1 + 4 * TICK)` in the
    // INITIAL_JIFFIES era — no wrap in the window, ordinary order.
    let t1 = INITIAL_JIFFIES as i64;
    assert!(!time_after(t1, t1 + 4));
    assert!(time_after(t1 + 5, t1 + 4));
    // `delay_with_tsc`'s loop condition (io_apic.c:1490):
    // `time_before_eq(jiffies, t1 + 4)` — equal counts as in-window.
    assert!(time_before_eq(t1 + 4, t1 + 4));
    assert!(!time_before_eq(t1 + 5, t1 + 4));
}

#[test]
fn initial_jiffies_pin() {
    // `((unsigned long)(unsigned int)(-300 * HZ))` with HZ=1000
    // (jiffies.h:316): -300_000 wrapped to u32.
    assert_eq!(INITIAL_JIFFIES, 4_294_667_296);
    // The CONFIG_HZ source is the clocksource pin.
    assert_eq!(CONFIG_HZ, 1000);
}

#[test]
fn jiffies_state_machine() {
    unsafe {
        JIFFIES_64 = INITIAL_JIFFIES;
        JIFFIES_LOCK_HELD = false;
        JIFFIES_SEQ = 0;
    }

    // The `raw_spin_lock` acquire-fail semantics.
    assert!(jiffies_lock());
    assert!(!jiffies_lock(), "a double take must report false");

    // `tick_periodic`'s write bracket.
    jiffies_seq_begin();
    assert_eq!(unsafe { JIFFIES_SEQ }, 1, "begin makes the seq odd");
    do_timer(1);
    assert_eq!(unsafe { JIFFIES_64 }, INITIAL_JIFFIES + 1);
    jiffies_seq_end();
    assert_eq!(unsafe { JIFFIES_SEQ }, 2, "end makes it even again");
    jiffies_unlock();
    assert!(jiffies_lock(), "the lock is re-takable after unlock");
    jiffies_unlock();

    // The read-side seqcount pair (seqlock.h). `jiffies_seq_read_begin`
    // spins while odd, so it is only entered at even values; the
    // odd-during-read case is caught by `jiffies_seq_retry`.
    let s = jiffies_seq_read_begin();
    assert_eq!(s, 2);
    assert!(!jiffies_seq_retry(s));

    unsafe {
        JIFFIES_SEQ = 3; // a writer in flight
    }
    assert!(jiffies_seq_retry(2), "odd sequence must force a retry");

    unsafe {
        JIFFIES_SEQ = 4; // writer finished mid-read
    }
    assert!(jiffies_seq_retry(2), "a moved sequence must force a retry");

    let s4 = jiffies_seq_read_begin();
    assert_eq!(s4, 4);
    assert!(!jiffies_seq_retry(s4), "a stable read never retries");

    // `do_timer` accumulates ticks the way the multi-tick catch-up
    // leg calls it.
    assert!(jiffies_lock());
    jiffies_seq_begin();
    do_timer(2);
    jiffies_seq_end();
    jiffies_unlock();
    assert_eq!(unsafe { JIFFIES_64 }, INITIAL_JIFFIES + 3);
}
