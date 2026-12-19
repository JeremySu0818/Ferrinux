// SPDX-License-Identifier: GPL-2.0-only
//! `arch/x86/kernel/apic/vector.c` — the x86 vector-domain
//! `struct apic_chip_data` (vector.c:53-75 reduced) and the
//! setup_IO_APIC-era matrix legs proven by the instrumented-
//! reference experiment (docs/evidence/
//! f7b-live2-era2-experiment-20261219/):
//!
//! * `vector_configure_legacy` (:520-546) — the PINNED
//!   (`irqd_is_activated`, the virq0/timer case) vs the
//!   free-and-realloc arm;
//! * `clear_irq_vector` (:351-377) — the `vector_irq` SHUTDOWN mark
//!   + `irq_matrix_free`;
//! * `assign_irq_vector_policy` (:314-325) → `reserve_irq_vector`
//!   → `reserve_irq_vector_locked` (:217-227) → the global
//!   `irq_matrix_reserve` + the `vector_assign_managed_shutdown`
//!   (`apic_update_irq_cfg` :128-142, `hw_irq_cfg.vector =
//!   MANAGED_IRQ_SHUTDOWN_VECTOR = 0xEF`, ZERO matrix ops, NO
//!   `vector_irq` slot write — the slot write exists only in
//!   `chip_data_update` :150-193, which this leg does NOT run; and
//!   `apic_update_vector` is a no-op for the xAPIC, which carries no
//!   `.update_vector` callback, apic.h:473-477 + apic.c `apic_bsp`
//!   type table);
//! * the check_timer-era `x86_vector_activate` (:461-482) for the
//!   PINNED desc — the FEXPR-observed pair of
//!   `assign_irq_vector_any_locked` attempts (:285-315): the empty
//!   node∩affinity mask returning -EINVAL from `irq_matrix_alloc`
//!   (matrix.c:393-394) with zero state change, then the
//!   `assign_vector_locked` (:238-269) early-return keeping 0x30.
//!
//! Recorded era omissions (functional-leg absence, tracked, never
//! faked): the vector-move machinery (`prev_vector`,
//! `move_in_progress`, the cleanup `clist`, `apicd->is_managed`) is
//! single-boot-CPU-dead here — `apic_chip_data` carries no such
//! state because nothing upstream can set it before secondary-CPU
//! and affinity-setter eras; `chip_data_update`'s `vector_irq` slot
//! write runs only on real (re)allocations — the FIRST such leg on
//! the golden family is [`x86_vector_activate_reserved`] (the
//! i8042-era first-action activate of the setup_IO_APIC realloc
//! descs, F.11c).

use crate::apicdef::isa_irq_vector;
use irq_matrix::{Cpumask, IrqMatrix, MatrixError};
use x86_irq::{VectorTable, VECTOR_SHUTDOWN};

/// `MANAGED_IRQ_SHUTDOWN_VECTOR` (asm/irq_vectors.h:93 = 0xEF).
pub const MANAGED_IRQ_SHUTDOWN_VECTOR: usize = 0xEF;

/// `struct apic_chip_data` (vector.c:53-75) reduced to the state the
/// F.7b-live-2 era transitions touch. `vector`/`cpu` mirror
/// `apicd->vector`/`apicd->cpu`; `hw_cfg_vector` mirrors
/// `apicd->hw_irq_cfg.vector` — the value `init_IO_APIC_traps`
/// reads through `irq_cfg()` (`irqd_cfg`, :97-102) at the
/// `!cfg->vector` gate (:1889).
#[derive(Clone, Copy, Debug)]
pub struct ApicChipData {
    /// `apicd->vector` (0 = unassigned).
    pub vector: usize,
    /// `apicd->cpu`.
    pub cpu: usize,
    /// `apicd->hw_irq_cfg.vector`.
    pub hw_cfg_vector: usize,
    /// `apicd->hw_irq_cfg.dest_apicid` — `apic->calc_dest_apicid(
    /// cpu)`: the boot CPU's xAPIC id 0 on this family (the
    /// F.7a/F.7b probe records APIC id 0; the recorded
    /// representation of `calc_dest_apicid`).
    pub hw_cfg_dest_apicid: u32,
    /// `apicd->can_reserve` (the `irqd_set_can_reserve` mirror is
    /// the caller's desc `IRQD_CAN_RESERVE` bit — upstream keeps
    /// BOTH, :222-224).
    pub can_reserve: bool,
    /// `apicd->has_reserved`.
    pub has_reserved: bool,
}

impl ApicChipData {
    /// The zeroed allocation (`alloc_apic_chip_data`'s `kzalloc`,
    /// vector.c:111-118) before `vector_configure_legacy` runs.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            vector: 0,
            cpu: 0,
            hw_cfg_vector: 0,
            hw_cfg_dest_apicid: 0,
            can_reserve: false,
            has_reserved: false,
        }
    }
}

impl Default for ApicChipData {
    fn default() -> Self {
        Self::new()
    }
}

/// The outcome the caller must verify per leg (pure data — the
/// payload's state gates turn divergences into sentinels; the crate
/// never panics and never fakes).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ConfigureOutcome {
    /// `vector_configure_legacy`'s `realloc` return (:523, :544):
    /// `false` = the PINNED arm (`continue` in
    /// `x86_vector_alloc_irqs` :600 — no further policy call).
    pub realloc: bool,
}

/// `vector_configure_legacy` (vector.c:520-546). `irqd_activated`
/// is the caller's `irqd_is_activated` read. On the PINNED arm the
/// vector stays and ONLY the hardware config updates
/// (`apic_update_irq_cfg`); otherwise the pre-assigned legacy vector
/// is released through `clear_irq_vector` and `realloc` tells the
/// caller to run `assign_irq_vector_policy`.
///
/// `irqd_can_reserve` is the caller's desc `IRQD_CAN_RESERVE` mirror
/// (upstream `irqd_set_can_reserve`, :541).
pub fn vector_configure_legacy<const C: usize, const W: usize>(
    virq: u32,
    irqd_activated: bool,
    apicd: &mut ApicChipData,
    irqd_can_reserve: &mut bool,
    matrix: &mut IrqMatrix<C, W>,
    vtable: &mut VectorTable,
) -> ConfigureOutcome {
    // :526-527 — apicd->vector/cpu are set BEFORE the branch (this
    // is what makes the ELSE leg's clear() target the legacy bit).
    apicd.vector = isa_irq_vector(virq) as usize;
    apicd.cpu = 0;
    if irqd_activated {
        // :537-539: trace_vector_setup + apic_update_irq_cfg(irqd,
        // apicd->vector, apicd->cpu) — hw config only.
        apicd.hw_cfg_vector = apicd.vector;
        apicd.hw_cfg_dest_apicid = 0; // calc_dest_apicid(boot CPU 0)
        ConfigureOutcome { realloc: false }
    } else {
        // :541-543.
        apicd.can_reserve = true;
        *irqd_can_reserve = true;
        clear_irq_vector(apicd, matrix, vtable);
        ConfigureOutcome { realloc: true }
    }
}

/// `clear_irq_vector` (vector.c:351-377) — the no-move era
/// reduction: `prev_vector == 0` always (see module docs), so the
/// legs are the `vector_irq` SHUTDOWN mark, `apic_free_vector` →
/// `irq_matrix_free`, and `apicd->vector = 0`.
pub fn clear_irq_vector<const C: usize, const W: usize>(
    apicd: &mut ApicChipData,
    matrix: &mut IrqMatrix<C, W>,
    vtable: &mut VectorTable,
) {
    let vector = apicd.vector;
    if vector == 0 {
        return; // :360-362
    }
    vtable.install(vector, VECTOR_SHUTDOWN); // :365
    matrix.free(apicd.cpu, vector, false); // apic_free_vector :144-148
    apicd.vector = 0; // :367
                      // :370-377 prev-vector cleanup: dead (no move machinery in this
                      // era — module docs).
}

/// `reserve_irq_vector_locked` (vector.c:217-227) — reached through
/// `assign_irq_vector_policy`'s `info->mask == NULL` arm
/// (:314-325, the ioapic legacy `alloc_info` carries no mask). The
/// global reservation + the can/has-reserve pair + the managed-
/// shutdown hw-config update; ZERO further matrix ops.
pub fn reserve_irq_vector_locked<const C: usize, const W: usize>(
    apicd: &mut ApicChipData,
    irqd_can_reserve: &mut bool,
    matrix: &mut IrqMatrix<C, W>,
) {
    matrix.reserve(); // :221
    apicd.can_reserve = true; // :222
    *irqd_can_reserve = true; // :224 (irqd_set_can_reserve)
    apicd.has_reserved = true; // :223
    vector_assign_managed_shutdown(apicd); // :226
}

/// `vector_assign_managed_shutdown` (vector.c:195-201):
/// `apic_update_irq_cfg(irqd, MANAGED_IRQ_SHUTDOWN_VECTOR,
/// cpumask_first(cpu_online_mask))` — cpu 0 in the boot era. This
/// is what makes `init_IO_APIC_traps`' `!cfg->vector` gate FALSE for
/// every reserved legacy irq (the FEXPR `cfgvec=239` prints) — the
/// reason `make_8259A_irq` never runs on this family. NO matrix op,
/// NO `vector_irq` slot write (module docs).
pub fn vector_assign_managed_shutdown(apicd: &mut ApicChipData) {
    apicd.hw_cfg_vector = MANAGED_IRQ_SHUTDOWN_VECTOR;
    apicd.hw_cfg_dest_apicid = 0;
}

/// The single-irq `X86_IRQ_ALLOC_LEGACY` arm of
/// `x86_vector_alloc_irqs` (vector.c:599-607) followed by
/// `assign_irq_vector_policy` (:314-325) — reached through
/// `__irq_domain_alloc_irqs`' parent-first leg inside
/// `alloc_isa_irq_from_domain` (io_apic.c:958). The apicd/chip
/// install bookkeeping (`lapic_controller`, single-target flags) is
/// the caller's desc bookkeeping, as is the ioapic-domain
/// `data->isa_irq = true` stamp (`irq_data->chip_data` of the MP
/// domain, :947 — NOT the vector domain's apicd); `irqd_activated`
/// distinguishes virq0 (PINNED, FEXPR `act=1`) from the fourteen
/// identity pins (`act=0`).
pub fn x86_vector_alloc_legacy<const C: usize, const W: usize>(
    virq: u32,
    irqd_activated: bool,
    apicd: &mut ApicChipData,
    irqd_can_reserve: &mut bool,
    matrix: &mut IrqMatrix<C, W>,
    vtable: &mut VectorTable,
) -> ConfigureOutcome {
    let out = vector_configure_legacy(
        virq,
        irqd_activated,
        apicd,
        irqd_can_reserve,
        matrix,
        vtable,
    );
    if out.realloc {
        // info->mask NULL → the reserve arm (ioapic alloc_info is
        // not init'd with a mask on the legacy chain).
        reserve_irq_vector_locked(apicd, irqd_can_reserve, matrix);
    }
    out
}

/// The two `assign_irq_vector_any_locked` attempts of the
/// `x86_vector_activate` PINNED-desc path (vector.c:461-482 →
/// :285-315), reproduced at the FEXPR-observed position (immediately
/// after the `..TIMER` print): attempt 1 carries the EMPTY
/// node∩affinity search mask on this non-NUMA single-node era and
/// `irq_matrix_alloc` refuses it with `-EINVAL` (matrix.c:393-394)
/// with zero state change; attempt 2 (`full affinity ∩
/// cpu_online_mask` = `{cpu0}`) takes the `assign_vector_locked`
/// early-return (:255-257: `vector && cpu_online(cpu) &&
/// cpumask_test_cpu(cpu, dest)`) and issues ZERO matrix ops — 0x30
/// stays allocated to cpu 0 and `vector_irq[0][0x30]` keeps the
/// `init_IRQ` prefill (irqinit.c:86-87). `x86_vector_activate`
/// DISCARDS the return of `assign_irq_vector_any_locked` (:473), so
/// attempt 1's failure is harmless upstream exactly as observed.
///
/// The `Err` arms model states the golden family cannot reach (a
/// can_reserve desc here means the era-2 chain ran twice); the
/// payload turns them into sentinels.
pub fn x86_vector_activate_pinned<const C: usize, const W: usize>(
    apicd: &ApicChipData,
    matrix: &mut IrqMatrix<C, W>,
) -> Result<(), MatrixError> {
    if apicd.can_reserve || apicd.has_reserved {
        // :472 `!apicd->can_reserve && !apicd->is_managed` gate — a
        // pinned (never-reserved) desc only.
        return Err(MatrixError::Invalid);
    }
    // Attempt 1: empty search mask.
    let empty = Cpumask::<W>::new();
    let total_before = matrix.total_allocated;
    let r1 = matrix.alloc(&empty, apicd.has_reserved);
    if !matches!(r1, Err(MatrixError::Invalid)) || matrix.total_allocated != total_before {
        return Err(MatrixError::NoSpace);
    }
    // Attempt 2: {cpu0} — the early-return.
    if apicd.vector == 0 || apicd.cpu >= C || !matrix.maps[apicd.cpu].online {
        return Err(MatrixError::NoSpace);
    }
    let mut online = Cpumask::<W>::new();
    online.set_cpu(apicd.cpu, true);
    if !online.test_cpu(0) {
        return Err(MatrixError::NoSpace);
    }
    Ok(())
}

/// `x86_vector_activate` (:461-482) for the RESERVED descs — the
/// setup_IO_APIC realloc family (can_reserve + has_reserved, NOT
/// managed) reaching a first-action activate (`reserve == false`, so
/// the `vector_assign_managed_shutdown` arm at :474-475 is skipped):
/// `activate_reserved` (:405-422) → `assign_irq_vector_any_locked`
/// (:287-315) → `assign_vector_locked` (:240-269) → the REAL
/// `irq_matrix_alloc` (reserved bookkeeping: the differential
/// `alloc 1 f` scenario leg) → `chip_data_update` (:150-193) — the
/// FIRST real (re)allocation on the golden family (the i8042 port
/// requests for descs 1/12, era F.11c), which is what performs the
/// `vector_irq` slot write the module docs recorded as absent.
///
/// Attempt structure identical to [`x86_vector_activate_pinned`]
/// (attempt 1: the empty node∩affinity mask refused with `-EINVAL`,
/// zero change; attempt 2: `affmsk ∩ cpu_online_mask` = `{cpu0}`) —
/// but here `apicd->vector == 0` (cleared by `clear_irq_vector` in
/// the realloc arm), so `assign_vector_locked` takes the full
/// allocation path instead of the early-return. The slot write is
/// gated by `BUG_ON(!IS_ERR_OR_NULL(vector_irq[cpu][newvec]))`
/// (:190): a slot holding a live desc (>= 0, not this virq) is the
/// loud arm, never a silent overwrite.
///
/// The `apic_update_irq_cfg` leg's `apic_update_vector` is the
/// xAPIC no-op (`apic->update_vector` is NULL on `apic_bsp` — only
/// hv_apic installs it, apic.h:473-477; recorded absence), and the
/// effective-affinity update is `cpumask_of(cpu0)` state the model
/// carries in `apicd.cpu` (honest absence — no consumer).
///
/// `activate_reserved`'s tail clears `has_reserved` (:412) and keeps
/// `can_reserve` (the `!irqd_can_reserve` reset at :420-421 is false
/// — the desc's `IRQD_CAN_RESERVE` is set); a `-ENOSPC` from the
/// allocation returns it unmodified (upstream keeps the reservation,
/// :411 `if (!ret)`).
///
/// Returns the assigned vector (the caller feeds it to
/// `ioapic_setup_msg_from_msi` through `setup_msg_routing`).
pub fn x86_vector_activate_reserved<const C: usize, const W: usize>(
    virq: u32,
    apicd: &mut ApicChipData,
    matrix: &mut IrqMatrix<C, W>,
    vtable: &mut VectorTable,
) -> Result<usize, MatrixError> {
    // :472-478 dispatch: this function models ONLY the has_reserved
    // arm; reaching it with the pinned or managed shape means the
    // caller misread its apicd.
    if !apicd.can_reserve || !apicd.has_reserved {
        return Err(MatrixError::Invalid);
    }
    // Attempt 1 (:293-298): empty node∩affinity mask — refused, zero
    // state change (the era-2 FEXPR-verified mask geometry).
    let empty = Cpumask::<W>::new();
    let (total_b, resv_b) = (matrix.total_allocated, matrix.reserved());
    match matrix.alloc(&empty, apicd.has_reserved) {
        Err(MatrixError::Invalid)
            if matrix.total_allocated == total_b && matrix.reserved() == resv_b => {}
        _ => return Err(MatrixError::NoSpace),
    }
    // Attempt 2 (:300-303): affmsk ∩ online = {cpu0}.
    // assign_vector_locked's early return (:255-257) requires a
    // live vector — the realloc family has vector == 0, so a
    // non-zero apicd here is the unmodeled move machinery.
    if apicd.vector != 0 {
        return Err(MatrixError::NoSpace);
    }
    let mut online = Cpumask::<W>::new();
    online.set_cpu(0, true);
    let alloc = matrix.alloc(&online, apicd.has_reserved)?;
    // chip_data_update (:150-193): `prev_vector = 0` (:167) and the
    // `!apicd->vector` jump to setnew (:168) — no move, no
    // apic_free_vector (apicd->vector == 0 gated above); the
    // BUG_ON slot gate (:190) — checked AFTER the allocation, as in
    // C (upstream BUGs on a live slot with the bit already taken,
    // so this arm reports the error WITHOUT rollback: the payload
    // halts execution there anyway); then the slot write (:191).
    let slot = vtable.get(alloc.bit);
    if slot >= 0 && slot as usize != virq as usize {
        return Err(MatrixError::NoSpace); // a live desc owns the slot — loud
    }
    apicd.vector = alloc.bit;
    apicd.cpu = alloc.cpu;
    vtable.install(alloc.bit, virq as i16);
    // apic_update_irq_cfg (:129-142): hw config (dest =
    // calc_dest_apicid(cpu0) = 0, the recorded representation).
    apicd.hw_cfg_vector = alloc.bit;
    apicd.hw_cfg_dest_apicid = 0;
    // activate_reserved tail (:411-422).
    apicd.has_reserved = false;
    Ok(alloc.bit)
}
