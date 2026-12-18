//! Host cells for the `__softirq_pending` state (F.7c): the raise /
//! read / clear transitions behind the `irq_exit` decision leg. All
//! state is caller-owned (`SoftIrqState` has no crate statics), so
//! the cells are independent.
use softirq::vec_nr;
use softirq::SoftIrqState;

#[test]
fn raise_read_clear() {
    let mut s = SoftIrqState::new();
    assert_eq!(s.local_pending(), 0, "`__softirq_pending` starts 0");

    s.raise_irqoff(vec_nr::TIMER);
    assert_eq!(s.local_pending(), 1 << vec_nr::TIMER);

    // `or_softirq_pending` semantics: raises OR together.
    s.raise_irqoff(vec_nr::RCU);
    assert_eq!(s.local_pending(), (1 << vec_nr::TIMER) | (1 << vec_nr::RCU));

    // Re-raising an already-pending vector is idempotent (the C `|=`).
    s.raise_irqoff(vec_nr::RCU);
    assert_eq!(s.local_pending(), (1 << vec_nr::TIMER) | (1 << vec_nr::RCU));

    s.clear_bit(vec_nr::TIMER);
    assert_eq!(s.local_pending(), 1 << vec_nr::RCU);
    s.clear_bit(vec_nr::RCU);
    assert_eq!(s.local_pending(), 0);
}

#[test]
fn bit_positions_pin() {
    // include/linux/interrupt.h:580-587 order.
    assert_eq!(vec_nr::TIMER, 1);
    assert_eq!(vec_nr::RCU, 9);
    assert_eq!(vec_nr::NR, 10);
    let mut s = SoftIrqState::new();
    s.raise_irqoff(vec_nr::HI);
    assert_eq!(s.local_pending(), 0x001);
    s.raise_irqoff(vec_nr::SCHED);
    s.raise_irqoff(vec_nr::HRTIMER);
    assert_eq!(s.local_pending(), 0x001 | (1 << 7) | (1 << 8));
}
