//! get_jiffies_64 host cells (jiffies.c:47-57): the clean
//! read and the seqcount retry when a writer interleaves.

use time_timer::{get_jiffies_64_from, JIFFIES_SEQ};

#[test]
fn clean_read_returns_value() {
    // SAFETY: host test, single thread.
    unsafe {
        JIFFIES_SEQ = 0;
    }
    let v = get_jiffies_64_from(|| 4242);
    assert_eq!(v, 4242);
}

#[test]
fn retry_when_seq_moves_mid_read() {
    // SAFETY: host test, single thread.
    unsafe {
        JIFFIES_SEQ = 2; // even: begin accepts it
    }
    let mut calls = 0u32;
    let v = get_jiffies_64_from(|| {
        calls += 1;
        if calls == 1 {
            // Simulate a writer finishing mid-read: seq moves
            // 2 -> 4 (even, but different) -> retry required.
            // SAFETY: host test, single thread.
            unsafe {
                JIFFIES_SEQ = 4;
            }
            111
        } else {
            222
        }
    });
    assert_eq!(calls, 2);
    assert_eq!(v, 222);
    // SAFETY: host test, single thread.
    unsafe {
        JIFFIES_SEQ = 0;
    }
}
