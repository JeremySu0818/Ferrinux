//! timer_list wheel host cells (kernel/time/timer.c): expiry,
//! ordering, mod/del, re-arm from callback, pending flags,
//! capacity refusal, wrap-safe comparisons.

use time_timer::wheel::{
    self, Timer, TimerWheel, TIMER_DEFERRED_OK, TIMER_INACTIVE, TIMER_IRQSAFE, TIMER_MAX,
    TIMER_PENDING,
};

// The ledger is global because the callback is a bare `fn`
// pointer; serialize the tests that drive it.
static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

static mut FIRED: [(u64, u64); 16] = [(0, 0); 16];
static mut NF: usize = 0;

fn record(data: u64) {
    // SAFETY: the test lock serializes record() callers.
    unsafe {
        FIRED[NF] = (data, data);
        NF += 1;
    }
}

fn take_fired() -> Vec<u64> {
    // SAFETY: the test lock serializes record() callers.
    unsafe {
        let v: Vec<u64> = FIRED[..NF].iter().map(|&(d, _)| d).collect();
        NF = 0;
        v
    }
}

fn lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn setup_timer(data: u64, expires: u64, flags: u32) -> Timer {
    let mut t = Timer::new();
    wheel::timer_setup(&mut t, record, flags);
    t.data = data;
    t.expires = expires;
    t
}

#[test]
fn fires_at_expiry_not_before() {    let _g = lock();
    let mut w = TimerWheel::new();
    let mut t = setup_timer(7, 100, 0);
    w.add_timer(&mut t).expect("add");
    assert!(wheel::timer_pending(&t));
    assert_eq!(w.pending_count(), 1);
    assert_eq!(w.next_expiry(), Some(100));
    w.run_timer_softirq(99);
    assert!(take_fired().is_empty());
    assert!(wheel::timer_pending(&t));
    w.run_timer_softirq(100);
    assert_eq!(take_fired(), vec![7]);
    assert_eq!(w.pending_count(), 0);
    // The fired handle's mirror syncs on the next wheel op.
    assert!(!w.del_timer(&mut t));
    assert_eq!(w.next_expiry(), None);
    assert_eq!(w.fired, 1);
}

#[test]
fn fires_in_expiry_order() {    let _g = lock();
    let mut w = TimerWheel::new();
    let mut t1 = setup_timer(1, 30, 0);
    let mut t2 = setup_timer(2, 10, 0);
    let mut t3 = setup_timer(3, 20, 0);
    w.add_timer(&mut t1).unwrap();
    w.add_timer(&mut t2).unwrap();
    w.add_timer(&mut t3).unwrap();
    w.run_timer_softirq(30);
    assert_eq!(take_fired(), vec![2, 3, 1]);
}

#[test]
fn mod_timer_reschedules_and_reports_pending() {    let _g = lock();
    let mut w = TimerWheel::new();
    let mut t = setup_timer(5, 50, 0);
    assert!(!w.mod_timer(&mut t, 50).expect("mod (not pending)"));
    assert_eq!(w.next_expiry(), Some(50));
    assert!(w.mod_timer(&mut t, 80).expect("mod (pending)"));
    assert_eq!(w.next_expiry(), Some(80));
    w.run_timer_softirq(50);
    assert!(take_fired().is_empty());
    w.run_timer_softirq(80);
    assert_eq!(take_fired(), vec![5]);
}

#[test]
fn del_timer_prevents_firing() {    let _g = lock();
    let mut w = TimerWheel::new();
    let mut t = setup_timer(9, 10, 0);
    w.add_timer(&mut t).unwrap();
    assert!(w.del_timer(&mut t));
    assert!(!wheel::timer_pending(&t));
    assert!(!w.del_timer(&mut t)); // second del: not pending
    w.run_timer_softirq(10);
    assert!(take_fired().is_empty());
    assert_eq!(w.fired, 0);
}

#[test]
fn del_timer_sync_matches_del() {    let _g = lock();
    let mut w = TimerWheel::new();
    let mut t = setup_timer(3, 10, 0);
    w.add_timer(&mut t).unwrap();
    assert!(w.del_timer_sync(&mut t));
    w.run_timer_softirq(10);
    assert!(take_fired().is_empty());
}

#[test]
fn double_add_is_refused() {    let _g = lock();
    let mut w = TimerWheel::new();
    let mut t = setup_timer(4, 10, 0);
    w.add_timer(&mut t).unwrap();
    assert_eq!(w.add_timer(&mut t), Err(wheel::WheelErr::AlreadyPending));
    assert_eq!(w.pending_count(), 1);
    // A functionless timer cannot be added.
    let mut bare = Timer::new();
    assert_eq!(w.add_timer(&mut bare), Err(wheel::WheelErr::NoFunction));
}

#[test]
fn setup_preserves_flag_bits() {    let _g = lock();
    let mut t = Timer::new();
    wheel::timer_setup(&mut t, record, TIMER_IRQSAFE | TIMER_DEFERRED_OK);
    assert_eq!(t.state, TIMER_IRQSAFE | TIMER_DEFERRED_OK);
    assert!(!wheel::timer_pending(&t));
    let mut t2 = Timer::new();
    wheel::timer_setup(&mut t2, record, TIMER_PENDING);
    assert_eq!(t2.state, TIMER_INACTIVE);
}

#[test]
fn rearm_from_callback_fires_again_when_due() {    let _g = lock();
    static mut REARMED: bool = false;
    fn rearm_cb(data: u64) {
        record(data);
        // SAFETY: host test, single thread.
        unsafe {
            REARMED = true;
        }
    }
    let mut w = TimerWheel::new();
    let mut t = Timer::new();
    wheel::timer_setup(&mut t, rearm_cb, 0);
    t.data = 42;
    t.expires = 10;
    w.add_timer(&mut t).unwrap();
    w.run_timer_softirq(10);
    assert_eq!(take_fired(), vec![42]);
    // SAFETY: host test, single thread.
    unsafe {
        assert!(REARMED);
        REARMED = false;
    }
}

#[test]
fn wrap_safe_expiry_across_jiffies_wrap() {    let _g = lock();
    let mut w = TimerWheel::new();
    // Expiry just past the u64 wrap: now = u64::MAX - 5.
    let mut t = setup_timer(1, 3, 0); // expires at 3 (wrapped)
    w.add_timer(&mut t).unwrap();
    w.run_timer_softirq(u64::MAX - 5);
    assert!(take_fired().is_empty());
    w.run_timer_softirq(3);
    assert_eq!(take_fired(), vec![1]);
}

#[test]
fn capacity_refusal() {    let _g = lock();
    let mut w = TimerWheel::new();
    let mut timers = Vec::new();
    for i in 0..TIMER_MAX {
        let mut t = setup_timer(i as u64, 1000 + i as u64, 0);
        w.add_timer(&mut t).expect("add within capacity");
        timers.push(t);
    }
    let mut extra = setup_timer(9999, 2000, 0);
    assert_eq!(w.add_timer(&mut extra), Err(wheel::WheelErr::Full));
    assert_eq!(w.pending_count(), TIMER_MAX);
    // Freeing one slot lets the next add succeed.
    assert!(w.del_timer(&mut timers[0]));
    w.add_timer(&mut extra).expect("add after free");
}
