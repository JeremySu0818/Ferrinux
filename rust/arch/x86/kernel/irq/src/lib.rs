// SPDX-License-Identifier: GPL-2.0
//! Ferrinux x86 device-interrupt entry — the `arch/x86/kernel/irq.c`
//! common-interrupt machinery (pinned v7.3.9): the `vector_irq[]`
//! dispatch table, `reevaluate_vector`, `call_irq_handler`,
//! `DEFINE_IDTENTRY_IRQ(common_interrupt)`, `set_irq_regs`/
//! `get_irq_regs` and the hardirq enter/exit accounting.
//!
//! # Representation deviations (recorded)
//!
//! * `vector_irq[]` is `DEFINE_PER_CPU(struct irq_desc *,
//!   vector_irq[NR_VECTORS])` holding pointers with the error-value
//!   sentinels (`VECTOR_SHUTDOWN = ERR_PTR(-EBUSY)`,
//!   `VECTOR_UNUSED = ERR_PTR(-ENOENT)`, vector.h:
//!   `free_vector_table`). The F.7c boot model is a single CPU and a
//!   static desc registry, so slots are `i16`: the negated sentinels
//!   `-16`/`-2` and `>= 0` registry indices; [`desc_of`] resolves an
//!   index against a caller-supplied registry — no pointer casts.
//! * `__irq_regs` (irq.c: `static DEFINE_PER_CPU(struct pt_regs *,
//!   __irq_regs)`) is the single-slot [`set_irq_regs`] state; the
//!   `struct pt_regs` itself lives in the payload's entry frame
//!   (address passed as a `usize` token — only `get_irq_regs`
//!   consumers of later eras ever inspect it).
//! * Hardirq depth models the `preempt_count()` hardirq bits of the
//!   single boot task ([`hardirq_depth`] / [`irq_enter_ctx`] /
//!   [`irq_exit_ctx`]). The `rcu_irq_enter/exit`, vtime/irqtime
//!   accounting and `context_tracking` legs are RECORDED
//!   OBLIGATIONS (docs/inventory/08) — the depth counter and the
//!   `irq_exit` softirq decision leg are real state.
#![no_std]

use irq_core::desc::IrqDesc;
use softirq::SoftIrqState;

/// `NR_VECTORS` (asm/irq_vectors.h:244) — 256.
pub const NR_VECTORS: usize = 256;

/// `VECTOR_SHUTDOWN` (kernel/irq/internals.h: `ERR_PTR(-EBUSY)`).
pub const VECTOR_SHUTDOWN: i16 = -16;
/// `VECTOR_UNUSED` (kernel/irq/internals.h: `ERR_PTR(-ENOENT)`).
pub const VECTOR_UNUSED: i16 = -2;

/// The per-CPU `vector_irq[]` (boot-CPU slot of this era; see the
/// module docs).
pub struct VectorTable {
    /// The slot array; initial state is `VECTOR_UNUSED`
    /// (`free_vector_table`/`setup_vector_irq` mark unassigned
    /// vectors unused).
    pub slots: [i16; NR_VECTORS],
}

impl Default for VectorTable {
    fn default() -> Self {
        Self::new()
    }
}

impl VectorTable {
    /// All-`VECTOR_UNUSED` table.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            slots: [VECTOR_UNUSED; NR_VECTORS],
        }
    }

    /// `this_cpu_read(vector_irq[vector])`.
    #[must_use]
    pub fn get(&self, vector: usize) -> i16 {
        self.slots[vector]
    }

    /// `this_cpu_write(vector_irq[vector], desc)`
    /// (vector.c:191 `assign_vector_locked`).
    pub fn install(&mut self, vector: usize, desc_idx: i16) {
        self.slots[vector] = desc_idx;
    }
}

/// The `__irq_regs` per-CPU slot (usize token; see the module docs).
static mut IRQ_REGS: usize = 0;

/// `get_irq_regs()` (irq.c `__this_cpu_read(__irq_regs)`).
#[must_use]
pub fn get_irq_regs() -> usize {
    // SAFETY: the boot-era single writer is the entry path below.
    unsafe { IRQ_REGS }
}

/// `set_irq_regs(regs)` (irq.c) — returns the previous value.
pub fn set_irq_regs(regs: usize) -> usize {
    // SAFETY: as above.
    unsafe {
        let old = IRQ_REGS;
        IRQ_REGS = regs;
        old
    }
}

/// The hardirq-depth state (module docs).
static mut HARDIRQ_DEPTH: u32 = 0;

/// `hardirq_count()` — the count read (preempt_count hardirq part).
#[must_use]
pub fn hardirq_depth() -> u32 {
    // SAFETY: boot-era single-writer entry path.
    unsafe { HARDIRQ_DEPTH }
}

/// The `in_hardirq()` leg of `in_interrupt()`.
#[must_use]
pub fn in_hardirq() -> bool {
    hardirq_depth() != 0
}

/// `irq_enter()` (softirq.c:705-709): `ct_irq_enter()` (RECORDED
/// obligation) + `irq_enter_rcu()` (RCU leg RECORDED) +
/// `__irq_enter()` = `preempt_count_add(HARDIRQ_OFFSET)` (the depth
/// counter here) + `trace_hardirq_enter()`.
pub fn irq_enter_ctx() {
    // SAFETY: boot-era entry/exit are properly nested (host cell
    // `entry_exit_nesting` pins the pairing).
    unsafe {
        HARDIRQ_DEPTH += 1;
    }
}

/// The result of the [`irq_exit_ctx`] leg.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IrqExitLeg {
    /// Nothing to run (`!local_softirq_pending()`).
    Nothing,
    /// `invoke_softirq()` would run vectors of this pending mask —
    /// the `__do_softirq` runner is a RECORDED OBLIGATION, so the
    /// caller must treat this as a loud out-of-model event.
    SoftirqsPending(u32),
}

/// `irq_exit_rcu()`/`__irq_exit_rcu()` (softirq.c:743-767) for this
/// pin: `preempt_count_sub(HARDIRQ_OFFSET)`; then
/// `!in_interrupt() && local_softirq_pending()` → the (unported)
/// `invoke_softirq()` leg reported as [`IrqExitLeg::SoftirqsPending`].
pub fn irq_exit_ctx(softirq: &SoftIrqState) -> IrqExitLeg {
    // SAFETY: nested with irq_enter_ctx.
    unsafe {
        HARDIRQ_DEPTH -= 1;
    }
    if !in_hardirq() {
        let pending = softirq.local_pending();
        if pending != 0 {
            return IrqExitLeg::SoftirqsPending(pending);
        }
    }
    IrqExitLeg::Nothing
}

/// The outcome of [`common_interrupt`] (the payload maps
/// [`Outcome::OutOfModel`] onto its `panic_model_irq_substrate`
/// sentinel — never a silent pass).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// `call_irq_handler` dispatched to a desc.
    Handled,
    /// No desc for the vector: the `pr_emerg_ratelimited("No irq
    /// handler for %d.%u")` leg ran and the entry did the
    /// `!call_irq_handler` `apic_eoi()`.
    NoHandler {
        /// The vector.
        vector: u32,
    },
    /// The vector slot was `VECTOR_SHUTDOWN`: upstream
    /// `reevaluate_vector` replaces it with `VECTOR_UNUSED` silently
    /// and (returning NULL) the entry EOI+continues — modeled as a
    /// distinct outcome so the caller can still observe it.
    ShutdownCleared {
        /// The vector.
        vector: u32,
    },
    /// A genuinely unmodelled state (pm-leg reentry, lock
    /// contention, `handle_bad_irq` dispatch): reason + detail for
    /// the sentinel.
    OutOfModel {
        /// The leg.
        reason: &'static [u8],
        /// Vector or state detail.
        detail: u64,
    },
}

/// `call_irq_handler(vector, regs)` (irq.c:228-266) +
/// `reevaluate_vector(vector)` (irq.c:214-226) + the
/// `common_interrupt` body (irq.c:273-287) for the single-boot-CPU
/// era. The `lock_vector_lock` re-evaluation race window
/// (request/free concurrent with the interrupt) cannot exist on one
/// hardware thread with the request sites being the same code path;
/// the reevaluation logic itself runs unchanged (module docs).
///
/// `desc_of` resolves a registry index; `print_no_handler(cpu,
/// vector)` emits upstream's exact ratelimited emerg line; `eoi` is
/// the LAPIC EOI (`apic_eoi()`); `softirq` is the payload-owned
/// `__softirq_pending` state read by the `irq_exit` leg (the
/// `invoke_softirq` leg it can select is a RECORDED OBLIGATION and
/// surfaces as [`Outcome::OutOfModel`]).
#[allow(clippy::too_many_arguments)]
pub fn common_interrupt<'r, D: 'static>(
    table: &mut VectorTable,
    vector: u32,
    regs: usize,
    cpu: usize,
    desc_of: &mut impl FnMut(i16) -> Option<&'r mut IrqDesc<D>>,
    eoi: &mut dyn FnMut(),
    print_no_handler: &mut dyn FnMut(usize, u32),
    softirq: &SoftIrqState,
) -> Outcome {
    // DEFINE_IDTENTRY_IRQ wrapper legs (idtentry.h:206-224):
    // `irqentry_enter` (RECORDED), kvm L1D flush (RECORDED),
    // `run_irq_on_irqstack_cond` = irq_enter_rcu + body +
    // irq_exit_rcu on the IRQ stack (stack switching RECORDED).
    irq_enter_ctx();

    // set_irq_regs(regs); old_regs bookkeeping.
    let old_regs = set_irq_regs(regs);

    let mut outcome = dispatch(vector, cpu, table, desc_of, print_no_handler);

    // `if (unlikely(!call_irq_handler(vector, regs))) apic_eoi();`
    if matches!(outcome, Outcome::NoHandler { .. } | Outcome::ShutdownCleared { .. }) {
        eoi();
    }

    set_irq_regs(old_regs);

    // The irq_exit legs (`__irq_exit_rcu`, softirq.c:743-767):
    // HARDIRQ depth sub + the real softirq-pending check.
    match irq_exit_ctx(softirq) {
        IrqExitLeg::SoftirqsPending(pending) => {
            if outcome == Outcome::Handled {
                // invoke_softirq() — the __do_softirq runner is the
                // recorded obligation; the pending mask itself is
                // genuine state, surfaced loudly.
                outcome = Outcome::OutOfModel {
                    reason: b"softirq-pending-at-irq-exit",
                    detail: u64::from(pending),
                };
            }
        }
        IrqExitLeg::Nothing => {}
    }

    outcome
}

/// The dispatch legs: `call_irq_handler` fast path + the
/// `lock_vector_lock`/`reevaluate_vector` slow path.
fn dispatch<'r, D: 'static>(
    vector: u32,
    cpu: usize,
    table: &mut VectorTable,
    desc_of: &mut impl FnMut(i16) -> Option<&'r mut IrqDesc<D>>,
    print_no_handler: &mut dyn FnMut(usize, u32),
) -> Outcome {
    let slot = table.get(vector as usize);
    if slot >= 0 {
        return match desc_of(slot) {
            Some(desc) => run_irq(desc, vector, cpu),
            None => Outcome::OutOfModel {
                reason: b"vector-desc-registry-miss",
                detail: u64::from(vector),
            },
        };
    }

    // The reevaluate_vector slow path (irq.c:214-226).
    if slot == VECTOR_SHUTDOWN {
        table.slots[vector as usize] = VECTOR_UNUSED;
        return Outcome::ShutdownCleared { vector };
    }

    // VECTOR_UNUSED: pr_emerg_ratelimited("No irq handler for
    // %d.%u\n", smp_processor_id(), vector).
    print_no_handler(cpu, vector);
    Outcome::NoHandler { vector }
}

/// `handle_irq(desc, regs)` (irq.c:205-212) → x86_64 always takes
/// `generic_handle_irq_desc(desc)` = `desc->handle_irq(desc)`.
fn run_irq<D: 'static>(desc: &mut IrqDesc<D>, vector: u32, cpu: usize) -> Outcome {
    match desc.handle {
        Some(h) => match h(desc, cpu) {
            Ok(()) => Outcome::Handled,
            Err(_) => Outcome::OutOfModel {
                reason: b"flow-handler-leg",
                detail: u64::from(vector),
            },
        },
        None => Outcome::OutOfModel {
            reason: b"handle-bad-irq",
            detail: u64::from(vector),
        },
    }
}
