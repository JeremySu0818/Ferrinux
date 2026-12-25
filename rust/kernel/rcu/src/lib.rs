// SPDX-License-Identifier: GPL-2.0-only
//! M-B.21b: the RCU callback slice — segmented callback lists (the
//! Ferrinux in-tree Rust mirror of the baseline RCU segcblist:
//! include/linux/rcu_segcblist.h (the structs) + kernel/rcu/
//! rcu_segcblist.h (the inline accessors) + kernel/rcu/rcu_segcblist.c
//! (the operations) — the call_rcu() callback infrastructure the
//! xarray x.4 node-free (lib/xarray.c:256-260) depends on; design
//! `docs/design/rcu-callback-slice.md` §4-§5).
//!
//! Reference-config model (design §1 — the pin set, all verified
//! against the reference .config): CONFIG_TREE_RCU=y; CONFIG_RCU_LAZY
//! unset (lazy ≡ false); CONFIG_RCU_NOCB_CPU unset (→ `len` is a
//! plain `long` — the #else branch of every `#ifdef
//! CONFIG_RCU_NOCB_CPU`, and `rcu_segcblist_is_offloaded` ≡ false via
//! IS_ENABLED()); CONFIG_RCU_EXPERT unset (no SEGDEBUG); CONFIG_RCU_
//! TRACE=y (tracepoints observation-only — elided, the spinlock-
//! oracle precedent); CONFIG_NR_CPUS=64.
//!
//! Grace-period state injection: the baseline `rcu_segcblist_advance`
//! consults the global GP state via `poll_state_synchronize_rcu_full`
//! (kernel/rcu/tree.c:3667-3675 → :3620-3629 — root rnp->gp_seq +
//! rcu_state.expedited_sequence). The GP machinery is the later slice
//! (design §3), so `advance` takes the GP state as an explicit
//! `GpPollState` — the identical arithmetic (rcu_seq_done_exact +
//! the RCU_GET_STATE_* constants), the injection is the recorded seam.
//!
//! The C's pointer model: the baseline segcblist stores raw
//! `struct rcu_head *` list pointers with the tail-pointer technique
//! (`tails[seg]` points AT the pointer slot terminating each segment —
//! either `&rsclp->head` or a node's `&rhp->next`). The Rust mirror
//! keeps exactly that: raw pointers + the unsafe (the address-taking
//! of the struct's own `head` field mirrors the C's `&rsclp->head`
//! one-for-one). CONSEQUENCE (same as the C): a segcblist whose tails
//! alias its own `head` must not be moved in memory after
//! `SegCbList::init` (the baseline keeps each one pinned in the
//! per-cpu `rcu_data`; a `rcu_segcblist_init` re-pointing fixes a
//! moved struct exactly as in the C).
//!
//! WARN_ON_ONCE checks (disable/advance/accelerate `!is_enabled`,
//! disable `!empty`/`n_cbs`): diagnostic-only in the reference config
//! (no panic_on_warn); the mirror omits the printk diagnostics and
//! preserves the C's control flow (every check falls through) — the
//! recorded convention of the prior crates (vmalloc warn counters,
//! spinlock debug_locks). lockdep_assert_cpus_held (merge) and the
//! SRCU variants (srcu_segcblist_advance/accelerate — SRCU is a later
//! slice, design §3) are likewise elided/deferred, recorded.

#![no_std]
#![allow(non_snake_case)]

use core::sync::atomic::{fence, Ordering};

pub mod gp;
pub mod reader;
pub mod slot;

/// `RCU_DONE_TAIL` (include/linux/rcu_segcblist.h:62) — segment index
/// 0 (callbacks whose grace period elapsed — ready to invoke; also the
/// RCU_WAIT head).
pub const RCU_DONE_TAIL: usize = 0;
/// `RCU_WAIT_TAIL` (:63) — 1 (waiting for the current GP; also the
/// RCU_NEXT_READY head).
pub const RCU_WAIT_TAIL: usize = 1;
/// `RCU_NEXT_READY_TAIL` (:64) — 2 (can be handled by the next GP).
pub const RCU_NEXT_READY_TAIL: usize = 2;
/// `RCU_NEXT_TAIL` (:65) — 3 (arrived after the next GP started; the
/// enqueue segment).
pub const RCU_NEXT_TAIL: usize = 3;
/// `RCU_CBLIST_NSEGS` (:66) — 4.
pub const RCU_CBLIST_NSEGS: usize = 4;

/// `SEGCBLIST_ENABLED` (include/linux/rcu_segcblist.h:180) — BIT(0).
pub const SEGCBLIST_ENABLED: u8 = 1 << 0;
/// `SEGCBLIST_OFFLOADED` (:181) — BIT(1). NOCB is unset in the
/// reference config (design §1) — the flag exists, its consumers
/// (the offload state machine) are out of this slice's scope.
pub const SEGCBLIST_OFFLOADED: u8 = 1 << 1;

/// `RCU_GET_STATE_COMPLETED` (kernel/rcu/rcu.h:66) — 0x1 (a polled
/// gp_seq value meaning "already completed").
pub const RCU_GET_STATE_COMPLETED: u64 = 0x1;
/// `RCU_GET_STATE_NOT_TRACKED` (kernel/rcu/rcu.h:67) — 0x2 (the exp
/// half is not being tracked — the srcu_segcblist_accelerate constant).
pub const RCU_GET_STATE_NOT_TRACKED: u64 = 0x2;

/// `RCU_SEQ_CTR_SHIFT` (include/linux/rcupdate.h:47) — 2.
pub const RCU_SEQ_CTR_SHIFT: u32 = 2;
/// `RCU_SEQ_STATE_MASK` (include/linux/rcupdate.h:48) — `(1 <<
/// RCU_SEQ_CTR_SHIFT) - 1` = 3.
pub const RCU_SEQ_STATE_MASK: u64 = (1 << RCU_SEQ_CTR_SHIFT) - 1;
/// `RCU_SEQ_GP` (kernel/rcu/rcu.h:64) — `RCU_SEQ_STATE_MASK + 1`.
pub const RCU_SEQ_GP: u64 = RCU_SEQ_STATE_MASK + 1;

/// `struct callback_head` (include/linux/types.h:254-257, `#define
/// rcu_head callback_head` at :258): `{ next, func }`,
/// `__attribute__((aligned(sizeof(void *))))`. The Rust `func` is a
/// nullable fn pointer (the C's `void (*func)(struct rcu_head *)` —
/// the null-ness models a NULL function; the ABI note: a plain Rust
/// fn pointer suffices for the host/oracle differential; when RCU
/// gains a payload consumer the call-convention model gets revisited
/// with it — recorded).
#[repr(C)]
pub struct RcuHead {
    /// `next` (types.h:255).
    pub next: *mut RcuHead,
    /// `func` (types.h:256).
    pub func: Option<unsafe fn(*mut RcuHead)>,
}

/// `struct rcu_gp_seq` (include/linux/rcupdate.h:61-64):
/// `{ norm, exp }` (normal + expedited grace-period snapshots).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RcuGpSeq {
    /// `norm` (:62).
    pub norm: u64,
    /// `exp` (:63).
    pub exp: u64,
}

/// `struct rcu_cblist` (include/linux/rcu_segcblist.h:24-28) — the
/// simple unsegmented callback list {head, tail, len} (24 bytes).
#[repr(C)]
pub struct RcuCblist {
    /// `head` (:25).
    head: *mut RcuHead,
    /// `tail` (:26) — points AT the NULL terminating slot
    /// (`&head` when empty, else a node's `&next`).
    tail: *mut *mut RcuHead,
    /// `len` (:27).
    pub len: i64,
}

/// `struct rcu_segcblist` (include/linux/rcu_segcblist.h:183-193) —
/// the segmented callback list (152 bytes on x86-64: head@0,
/// tails[4]@8, gp_seq[4]@40, len@104 (the plain-`long` — NOCB
/// unset — per the config row of design §1), seglen[4]@112,
/// flags@144, align 8).
#[repr(C)]
pub struct SegCbList {
    /// `head` (:184) — first callback of the DONE segment.
    head: *mut RcuHead,
    /// `tails[RCU_CBLIST_NSEGS]` (:185) — tail slots (each points AT
    /// the pointer terminating its segment).
    tails: [*mut *mut RcuHead; RCU_CBLIST_NSEGS],
    /// `gp_seq[RCU_CBLIST_NSEGS]` (:186) — the GP state at which each
    /// segment becomes invocable (meaningful only for WAIT and
    /// NEXT_READY — :54-57).
    pub gp_seq: [RcuGpSeq; RCU_CBLIST_NSEGS],
    /// `len` (:187-191) — total callbacks (the #else plain `long` —
    /// the NOCB `atomic_long_t` branch is INACTIVE, design §1).
    pub len: i64,
    /// `seglen[RCU_CBLIST_NSEGS]` (:192).
    pub seglen: [i64; RCU_CBLIST_NSEGS],
    /// `flags` (:193) — SEGCBLIST_* bits.
    pub flags: u8,
}

/// `rcu_seq_ctr` (kernel/rcu/rcu.h:78-81): `s >> RCU_SEQ_CTR_SHIFT`.
pub fn rcu_seq_ctr(s: u64) -> u64 {
    s >> RCU_SEQ_CTR_SHIFT
}

/// `rcu_seq_state` (kernel/rcu/rcu.h:88-91): `s &
/// RCU_SEQ_STATE_MASK`.
pub fn rcu_seq_state(s: u64) -> u64 {
    s & RCU_SEQ_STATE_MASK
}

/// `rcu_seq_done_exact` (kernel/rcu/rcu.h:182-188): `ULONG_CMP_GE
/// (cur_s, s) || ULONG_CMP_LT(cur_s, s - (2 * RCU_SEQ_GP))` — the
/// wrap-safe "is this snapshot completed, exactly" test (the
/// ULONG_CMP_* = signed-difference comparisons).
pub fn rcu_seq_done_exact(cur_s: u64, s: u64) -> bool {
    (cur_s.wrapping_sub(s) as i64) >= 0
        || (cur_s.wrapping_sub(s.wrapping_sub(2 * RCU_SEQ_GP)) as i64) < 0
}

/// `rcu_seq_snap` (kernel/rcu/rcu.h:136-143): `(s + 2 *
/// RCU_SEQ_STATE_MASK + 1) & ~RCU_SEQ_STATE_MASK` — the earliest
/// sequence value indicating a FULL GP elapsed since `s` (the
/// `smp_rmb()` is elided: the model's counters are plain values under
/// the single-mutator discipline). Used by the scripted GP step's
/// `get_state_synchronize_rcu_full` analogue (the accelerate stamp).
pub fn rcu_seq_snap(s: u64) -> u64 {
    s.wrapping_add(2 * RCU_SEQ_STATE_MASK + 1) & !RCU_SEQ_STATE_MASK
}

/// `DEFAULT_RCU_QHIMARK` (kernel/rcu/tree.c:421) — 10000 (the
/// `qhimark` module-param's initial value, :422 — writable at
/// runtime, 0444, but the reference boot never writes it: the
/// guard's body is the GP slice's, and firing it needs > 10000
/// pending callbacks on one CPU at this phase).
pub const DEFAULT_RCU_QHIMARK: i64 = 10000;

/// `DEFAULT_MAX_RCU_BLIMIT` (kernel/rcu/tree.c:419) — the rcu_do_batch
/// per-loop cap; the call_rcu_core GP-kick branch re-arms it
/// (`rdp->blimit = default_max_rcu_blimit`, tree.c:3092) — M-B.26.
pub const DEFAULT_MAX_RCU_BLIMIT: i64 = 10000;

/// `DEFAULT_RCU_BLIMIT` (kernel/rcu/tree.c:417) — the `blimit`
/// module-param's boot value (tree.c:420): the
/// `IS_ENABLED(CONFIG_RCU_STRICT_GRACE_PERIOD) ? 1000 : 10` ternary
/// resolves to 10 for the reference config (!RCU_STRICT);
/// `rcu_cpu_starting` (tree.c:4327) boots every rdp's blimit to it,
/// and `rcu_do_batch`'s recovery leg (G-4b) reinstates it.
pub const DEFAULT_RCU_BLIMIT: i64 = 10;

/// `DEFAULT_RCU_QLOMARK` (kernel/rcu/tree.c:423) — the `qlowmark`
/// boot value (tree.c:424): the `rcu_do_batch` qlen-reset else-if's
/// companion (G-4b).
pub const DEFAULT_RCU_QLOMARK: i64 = 100;

/// The `struct rcu_data` fields the enqueue path
/// (`__call_rcu_common` + `call_rcu_core`, kernel/rcu/tree.c:
/// 3059-3100/3150-3204) AND the grace-period machine (M-B.26 — the
/// gp_seq/quiescence/GP-kick legs, tree.h:184-271) touch, plus the
/// G-4a FQS watching set (`watching_snap`, `iw_pending` — M-B.27;
/// the context_tracking counter itself is env, design
/// rcu-grace-slice.md §7), the boost/nocb/task fields to their
/// config legs. Baseline placement: the per-cpu `rcu_data`
/// (static-zero at this phase — the cblist's tails NULL-alias until
/// the early-boot branch's `rcu_segcblist_init`, tree.c:3194-3197).
pub struct RcuData {
    /// `cblist` (kernel/rcu/tree.h struct rcu_data).
    pub cblist: SegCbList,
    /// `qlen_last_fqs_check` (tree.h:213, `long`).
    pub qlen_last_fqs_check: i64,
    /// `n_cbs_invoked` (tree.h:214, `unsigned long`) — accumulated
    /// by `rcu_do_batch` (G-4b).
    pub n_cbs_invoked: u64,
    /// `n_force_qs_snap` (tree.h:216, `unsigned long`).
    pub n_force_qs_snap: u64,
    /// `blimit` (tree.h:218, `long` — re-armed by the GP-kick branch,
    /// tree.c:3092).
    pub blimit: i64,
    /// `gp_seq` (tree.h:184) — this rdp's view of the GP sequence
    /// (M-B.26, the GP machine's rdp leg).
    pub gp_seq: u64,
    /// `gp_seq_needed` (tree.h:185).
    pub gp_seq_needed: u64,
    /// `cpu_no_qs.b.norm` (tree.h:189 + union rcu_noqs tree.h:150-155,
    /// the `norm` byte). `exp` (the `exp` byte) is pinned 0 (no
    /// expedited GP); the P record's `cpu_no_qs.s` = norm|exp<<8
    /// comes from norm alone.
    pub cpu_no_qs_norm: bool,
    /// `core_needs_qs` (tree.h:190).
    pub core_needs_qs: bool,
    /// `beenonline` (tree.h:191).
    pub beenonline: bool,
    /// `gpwrap` (tree.h:192).
    pub gpwrap: bool,
    /// `gpwrap_count` (tree.h, the PROVE_RCU-adjacent counter the
    /// pin's rcu_gpnum_ovf bumps — tree.c:808).
    pub gpwrap_count: u32,
    /// `mynode` (tree.h:195) — single-node geometry (design §5):
    /// modeled as the "is the (only) node" bit. The C harness wires
    /// it STATICALLY (zero_machines — the guard body's frozen
    /// note_gp_changes leg requires a real node; invisible to the
    /// legacy O/K grammar).
    pub mynode_is_root: bool,
    /// `grpmask` (tree.h:196) — `1UL << cpu`.
    pub grpmask: u64,
    /// `defer_qs_pending` (tree.h:206 region, the deferred-QS
    /// mechanism states — the frozen `DEFER_QS_IDLE`/
    /// `DEFER_QS_PENDING` consts, the LIVE field since M-B.32: the
    /// `rcu_defer_qs_clear` CLEAR legs are real, the SET legs live
    /// in rcu_read_unlock_special's env-inert if-branch, so the
    /// corpus keeps the IDLE (0) value).
    pub defer_qs_pending: i32,
    /// `rcu_iw_gp_seq` (tree.h:271 region — the deferred_qs irq_work's
    /// GP stamp; boot value `gp_seq - 1`, tree.c:4349).
    pub iw_gp_seq: u64,
    /// `rcu_iw_pending` (tree.h:268 region — the FQS recheck's iw-leg
    /// one-outstanding flag, G-4a).
    pub iw_pending: bool,
    /// `watching_snap` (tree.h:221 — the G-4a FQS snapshot; the
    /// context_tracking counter itself is env (the harness's
    /// g_ct_watching / the interpreter's Runner.ct)).
    pub watching_snap: i32,
    /// `ticks_this_gp` (tree_stall bookkeeping — zero_cpu_stall_ticks,
    /// tree_stall.h:217).
    pub ticks_this_gp: u64,
    /// `softirq_snap` (tree_stall.h:219, the kstat_softirqs_cpu
    /// snapshot ≡ 0 env).
    pub softirq_snap: u64,
    /// `last_fqs_resched` (tree_stall.h:220).
    pub last_fqs_resched: u64,
    /// `rcu_urgent_qs` (tree.h:231 — rcu_disable_urgency_upon_qs,
    /// tree.c:726).
    pub rcu_urgent_qs: bool,
    /// `rcu_need_heavy_qs` (tree.h:230, tree.c:727).
    pub rcu_need_heavy_qs: bool,
}

impl RcuData {
    /// The static-zero per-cpu instance (the pre-rcu_init baseline
    /// per-cpu `rcu_data`; the cblist is DISABLED and its tails
    /// alias nothing until the early-boot call_rcu branch
    /// initializes it). The GP fields are static-zero too — the
    /// C harness's zero_machines (the legacy corpus's premise); the
    /// mynode wiring is the harness's static constant (see the field
    /// doc); the boot model's nonzero GP fields (norm bit, iw_gp_seq
    /// `gp_seq - 1`, beenonline, grpmask, ENABLED cblist) are layered
    /// by the oracle scenario boot (gp.rs `boot_gp` + the
    /// interpreter).
    pub const fn zeroed() -> Self {
        Self {
            cblist: SegCbList::zeroed(),
            qlen_last_fqs_check: 0,
            n_cbs_invoked: 0,
            n_force_qs_snap: 0,
            blimit: 0,
            gp_seq: 0,
            gp_seq_needed: 0,
            cpu_no_qs_norm: false,
            core_needs_qs: false,
            beenonline: false,
            gpwrap: false,
            gpwrap_count: 0,
            mynode_is_root: false,
            grpmask: 0,
            defer_qs_pending: 0,
            iw_gp_seq: 0,
            iw_pending: false,
            watching_snap: 0,
            ticks_this_gp: 0,
            softirq_snap: 0,
            last_fqs_resched: 0,
            rcu_urgent_qs: false,
            rcu_need_heavy_qs: false,
        }
    }
}

/// `call_rcu` (kernel/rcu/tree.c:3299-3302 — `enable_rcu_lazy` ≡
/// false, the `!CONFIG_RCU_LAZY` `#define` at tree.c:3230) →
/// `__call_rcu_common(head, func, false)` (tree.c:3150-3204, the
/// reference-config branch selection: `debug_rcu_head_queue` ≡ 0 —
/// `!CONFIG_DEBUG_OBJECTS_RCU_HEAD`, kernel/rcu/rcu.h:259-262 — the
/// double-free branch not taken; lazy false → `lazy = lazy_in &&
/// ...` false :3186; `rcu_rdp_is_offloaded` ≡ false — NOCB unset —
/// the `call_rcu_core` branch :3202-3203) → `call_rcu_core`
/// (tree.c:3059-3100: `rcutree_enqueue` :3062 (= segcblist_enqueue +
/// the elided tracepoints), the `!rcu_is_watching()` →
/// invoke_rcu_core gate (:3068-3070 — G-4b: `rcu_is_watching()` is
/// the ACTING CPU's context_tracking env read, the `watching`
/// parameter — the C harness's `g_ct_watching[g_this_cpu] &
/// CT_RCU_WATCHING`, the interpreter's `Runner.ct[0]`; M-B.26/27's
/// always-watching constant retired, the raise leg now reachable),
/// the irqs-disabled/offline return (:3072-3074
/// — `irqs_disabled` the caller's captured state, the
/// `local_irq_save(flags)` seam; `cpu_is_offline` ≡ false at this
/// phase), the GP-kick guard (:3081-3082) whose BODY is the
/// grace-period machine's `call_rcu_core_kick` leg (M-B.26 —
/// `gp` [`gp::Machine`] parameter: the rcu_state/rcu_node injection,
/// the C harness's global-as-parameter)).
///
/// `check_cb_ovld` (tree.c:3138-3150) is a NO-OP at this phase:
/// `qovld_calc <= 0` returns immediately (the :3142 "Early boot
/// wildcard value" comment — qovld_calc is GP-slice-set state).
///
/// The alignment `WARN_ON_ONCE` (tree.c:3160) continues in the C and
/// proceeds to write through the misaligned pointer; the Rust mirror
/// instead takes ALIGNED heads as a caller contract (a misaligned
/// write is UB in Rust; misalignment never occurs in the baseline
/// — the rcu_heads are embedded in 8-aligned structs).
///
/// # Safety
/// `rdp` is this CPU's RcuData (the `this_cpu_ptr(&rcu_data)` seam —
/// injected; the per-cpu placement lands with the payload consumer);
/// `head` a valid, exclusively-owned, 8-aligned head whose
/// lifetime the caller guarantees until invocation. Keep the queue
/// stationary and satisfy the callback's requirements for this head
/// through invocation, including if dispatched on another thread.
pub unsafe fn call_rcu(
    rdp: &mut RcuData,
    head: *mut RcuHead,
    func: Option<unsafe fn(*mut RcuHead)>,
    irqs_disabled: bool,
    watching: bool,
    gp: &mut gp::Machine,
) {
    // tree.c:3163-3165 — if (WARN_ON_ONCE(!func)) return; (avoid
    // the NULL-dereference of head->func below — control flow:
    // RETURN without enqueuing).
    let func = match func {
        Some(f) => f,
        None => return,
    };
    // tree.c:3167-3177 — debug_rcu_head_queue == 0 (config — the
    // double-free leak branch NOT taken).
    // tree.c:3178-3179 — head->func = func; head->next = NULL.
    (*head).func = Some(func);
    (*head).next = core::ptr::null_mut();
    // tree.c:3180 — kasan_record_aux_stack (KASan unset — elided).
    // tree.c:3181 — local_irq_save(flags) (the seam: the caller's
    // state arrives as `irqs_disabled`).
    // tree.c:3182 — rdp = this_cpu_ptr(&rcu_data) (injected).
    // tree.c:3183 — RCU_LOCKDEP_WARN(!rcu_rdp_cpu_online) — no
    // lockdep; the online-boot-CPU assumption (recorded).
    // tree.c:3186 — lazy = lazy_in && !rcu_async_should_hurry():
    // lazy_in false (RCU_LAZY unset) → false.
    // tree.c:3188-3198 — the early-boot branch: NOT enabled (the
    // two WARN_ON_ONCE diagnostics elided — the phase premises hold
    // by construction) → if empty → rcu_segcblist_init; DROP
    // THROUGH either way.
    // The two-level shape is the C's (:3188-3197 — the two
    // WARN_ON_ONCE diagnostics sit between the tests in the
    // baseline); keep it structurally (the lint note applies to the
    // diagnostics elision, not the shape).
    #[allow(clippy::collapsible_if)]
    if !rdp.cblist.is_enabled() {
        if rdp.cblist.is_empty() {
            rdp.cblist.init();
        }
    }
    // tree.c:3200 — check_cb_ovld(rdp): the qovld_calc <= 0 early
    // return (no-op at this phase — header).
    // tree.c:3202-3205 — rcu_rdp_is_offloaded == false -> call_rcu_core.
    // tree.c:3062 — rcutree_enqueue(rdp, head) (:3048-3057, the
    // tracepoints elided).
    rdp.cblist.enqueue(head);
    // tree.c:3068-3070 — !rcu_is_watching() -> invoke_rcu_core():
    // G-4b — the `watching` parameter IS the context_tracking env
    // read (the always-watching constant retired); an EQS-side
    // enqueue raises the RCU_SOFTIRQ bit via the machine.
    if !watching {
        gp.invoke_rcu_core();
    }
    // tree.c:3072-3074 — irqs disabled or cpu offline -> return.
    if irqs_disabled {
        return;
    }
    // tree.c:3081-3082 — the GP-kick guard with its BODY (M-B.26:
    // the prior slice's stub seam replaced by the grace-period
    // machine's call_rcu_core_kick — note_gp_changes, the
    // no-GP-running request leg (rcu_accelerate_cbs_unlocked ->
    // rcu_start_this_gp), the mid-GP kick leg whose
    // rcu_force_quiescent_state is the fail-loud FQS seam).
    gp.call_rcu_core_guard(rdp, head);
}

/// The GP state the baseline `poll_state_synchronize_rcu_full`
/// consults (kernel/rcu/tree.c:3620-3629): the ROOT rnp->gp_seq
/// (tree.c:3622 `rcu_get_root()` — documented in
/// :3657-3665: the root node's counter, NOT rcu_state's) and
/// `rcu_state.expedited_sequence`. The GP slice owns it; the seam of
/// design §3-§4 (injected into `SegCbList::advance`).
#[derive(Clone, Copy, Default)]
pub struct GpPollState {
    /// `rnp->gp_seq` of the root rcu_node (u64; the low
    /// RCU_SEQ_STATE_MASK bits are the in-progress state).
    pub root_gp_seq: u64,
    /// `rcu_state.expedited_sequence`.
    pub expedited_sequence: u64,
}

impl GpPollState {
    /// `poll_state_synchronize_rcu_full_unordered` (kernel/rcu/
    /// tree.c:3620-3629): `gsp->norm == RCU_GET_STATE_COMPLETED ||
    /// rcu_seq_done_exact(&rnp->gp_seq, gsp->norm) || gsp->exp ==
    /// RCU_GET_STATE_COMPLETED || (gsp->exp !=
    /// RCU_GET_STATE_NOT_TRACKED && rcu_seq_done_exact(&rcu_state.
    /// expedited_sequence, gsp->exp))`.
    pub fn poll_full_unordered(&self, gsp: &RcuGpSeq) -> bool {
        gsp.norm == RCU_GET_STATE_COMPLETED
            || rcu_seq_done_exact(self.root_gp_seq, gsp.norm)
            || gsp.exp == RCU_GET_STATE_COMPLETED
            || (gsp.exp != RCU_GET_STATE_NOT_TRACKED
                && rcu_seq_done_exact(self.expedited_sequence, gsp.exp))
    }

    /// `poll_state_synchronize_rcu_full` (kernel/rcu/tree.c:
    /// 3667-3675): `smp_mb()` (order against root rcu_node GP
    /// cleanup), the unordered test, `smp_mb()` (GP ends before
    /// subsequent accesses).
    pub fn poll_full(&self, gsp: &RcuGpSeq) -> bool {
        fence(Ordering::SeqCst);
        if self.poll_full_unordered(gsp) {
            fence(Ordering::SeqCst);
            return true;
        }
        false
    }
}

impl RcuCblist {
    // Empty lists store &head for the C layout. A fresh exclusive
    // borrow invalidates that pointer's provenance, even in place.
    fn tail_slot(&mut self) -> *mut *mut RcuHead {
        if self.head.is_null() {
            &raw mut self.head
        } else {
            self.tail
        }
    }

    pub const HEAD_OFFSET: usize = core::mem::offset_of!(Self, head);
    pub const TAIL_OFFSET: usize = core::mem::offset_of!(Self, tail);
    pub fn head(&self) -> *mut RcuHead {
        self.head
    }

    /// A zeroed list — the tails alias NOTHING until `init` (the C's
    /// `RCU_CBLIST_INITIALIZER(n)` (:30-33) references the variable
    /// itself: `init` is the placement-time mirror; same
    /// no-move-after-init note as `SegCbList::init`).
    pub const fn zeroed() -> Self {
        Self {
            head: core::ptr::null_mut(),
            tail: core::ptr::null_mut(),
            len: 0,
        }
    }

    /// `rcu_cblist_init` (kernel/rcu/rcu_segcblist.c:19-24): `head =
    /// NULL; tail = &head; len = 0`.
    pub fn init(&mut self) {
        self.head = core::ptr::null_mut();
        self.tail = &raw mut self.head;
        self.len = 0;
    }

    /// `rcu_cblist_enqueue` (kernel/rcu/rcu_segcblist.c:29-35):
    /// `*tail = rhp; tail = &rhp->next; WRITE_ONCE(len, len + 1)`.
    ///
    /// # Safety
    /// The list is initialized; `rhp` is a valid, exclusively-owned
    /// callback head (the C's caller contract).
    pub unsafe fn enqueue(&mut self, rhp: *mut RcuHead) {
        // :32 — *rclp->tail = rhp.
        *self.tail_slot() = rhp;
        // :33 — rclp->tail = &rhp->next.
        self.tail = &raw mut (*rhp).next;
        // :34 — WRITE_ONCE(rclp->len, rclp->len + 1).
        core::ptr::write_volatile(&raw mut self.len, self.len + 1);
    }

    /// `rcu_cblist_flush_enqueue` (kernel/rcu/rcu_segcblist.c:44-62):
    /// move `src`'s contents onto `self` (obliterating self's), then
    /// either re-init `src` (rhp None) or leave `src` as the single-
    /// element list [rhp] (the NOCB bypass bookkeeping — inert under
    /// this config, transcribed for completeness).
    ///
    /// # Safety
    /// Both lists initialized; `rhp` (when Some) a valid head.
    pub unsafe fn flush_enqueue(&mut self, src: &mut RcuCblist, rhp: Option<*mut RcuHead>) {
        // :50 — drclp->head = srclp->head.
        self.head = src.head;
        // :51-55 — tail follows the moved head, else &self.head.
        if !self.head.is_null() {
            self.tail = src.tail;
        } else {
            self.tail = &raw mut self.head;
        }
        // :56 — drclp->len = srclp->len.
        self.len = src.len;
        match rhp {
            // :57-59 — rcu_cblist_init(srclp).
            None => src.init(),
            // :60-64 — rhp->next = NULL; srclp->head = rhp; tail =
            // &rhp->next; WRITE_ONCE(srclp->len, 1).
            Some(rhp) => {
                (*rhp).next = core::ptr::null_mut();
                src.head = rhp;
                src.tail = &raw mut (*rhp).next;
                core::ptr::write_volatile(&raw mut src.len, 1);
            }
        }
    }

    /// `rcu_cblist_dequeue` (kernel/rcu/rcu_segcblist.c:68-81): pop
    /// the oldest (len--, head = head->next, tail re-aliases when
    /// emptied).
    pub fn dequeue(&mut self) -> *mut RcuHead {
        // :72 — rhp = rclp->head.
        let rhp = self.head;
        if rhp.is_null() {
            // :73-74 — if (!rhp) return NULL.
            return core::ptr::null_mut();
        }
        // :75 — rclp->len-- (plain, no WRITE_ONCE here in the C).
        self.len -= 1;
        // :76 — rclp->head = rhp->next.
        self.head = unsafe { (*rhp).next };
        // :77-79 — if (!rclp->head) rclp->tail = &rclp->head.
        if self.head.is_null() {
            self.tail = &raw mut self.head;
        }
        rhp
    }
}

impl SegCbList {
    pub fn tails(&self) -> &[*mut *mut RcuHead; RCU_CBLIST_NSEGS] {
        &self.tails
    }
    pub fn head_slot(&self) -> *const *mut RcuHead {
        &raw const self.head
    }

    // Keep the ABI's &head sentinel for comparisons only. Derive the
    // actual address from the current borrow. Other slots point into
    // caller-owned heads, stable under enqueue's lifetime contract.
    fn tail_slot(&mut self, seg: usize) -> *mut *mut RcuHead {
        let t = self.tails[seg];
        if self.head.is_null() || core::ptr::eq(t, self.head_slot()) {
            &raw mut self.head
        } else {
            t
        }
    }

    fn after(&self, seg: usize) -> *mut RcuHead {
        // SAFETY: head is initialized, all non-sentinel links are
        // published only by the unsafe list surgery operations.
        unsafe {
            let t = core::ptr::read_volatile(&raw const self.tails[seg]);
            if self.head.is_null() || core::ptr::eq(t, self.head_slot()) {
                core::ptr::read_volatile(self.head_slot())
            } else {
                core::ptr::read_volatile(t)
            }
        }
    }

    pub const HEAD_OFFSET: usize = core::mem::offset_of!(Self, head);
    pub const TAIL_OFFSET: usize = core::mem::offset_of!(Self, tails);
    pub fn head(&self) -> *mut RcuHead {
        self.head
    }

    /// A zeroed segcblist — the tails alias NOTHING until `init`
    /// (the C's `RCU_SEGCBLIST_INITIALIZER(n)` (include/linux/
    /// rcu_segcblist.h:195-202) references the variable itself; the
    /// no-move-after-init note of `rcu_segcblist_init` applies).
    pub const fn zeroed() -> Self {
        Self {
            head: core::ptr::null_mut(),
            tails: [core::ptr::null_mut(); RCU_CBLIST_NSEGS],
            gp_seq: [RcuGpSeq { norm: 0, exp: 0 }; RCU_CBLIST_NSEGS],
            len: 0,
            seglen: [0; RCU_CBLIST_NSEGS],
            flags: 0,
        }
    }

    // ---- the inline accessors (kernel/rcu/rcu_segcblist.h) ----

    /// `rcu_segcblist_empty` (kernel/rcu/rcu_segcblist.h:43-46):
    /// `!READ_ONCE(head)` — WITH the :33-40 "careful" note (the counts
    /// are what matter — use `n_cbs`).
    pub fn is_empty(&self) -> bool {
        unsafe { core::ptr::read_volatile(&raw const self.head).is_null() }
    }

    /// `rcu_segcblist_n_cbs` (kernel/rcu/rcu_segcblist.h:49-57): the
    /// #else `READ_ONCE(len)` (NOCB unset — design §1).
    pub fn n_cbs(&self) -> i64 {
        unsafe { core::ptr::read_volatile(&raw const self.len) }
    }

    /// `rcu_segcblist_set_flags` (kernel/rcu/rcu_segcblist.h:59-63):
    /// `WRITE_ONCE(flags, flags | f)`.
    pub fn set_flags(&mut self, flags: u8) {
        unsafe {
            core::ptr::write_volatile(&raw mut self.flags, self.flags | flags);
        }
    }

    /// `rcu_segcblist_clear_flags` (kernel/rcu/rcu_segcblist.h:
    /// 65-69): `WRITE_ONCE(flags, flags & ~f)`.
    pub fn clear_flags(&mut self, flags: u8) {
        unsafe {
            core::ptr::write_volatile(&raw mut self.flags, self.flags & !flags);
        }
    }

    /// `rcu_segcblist_test_flags` (kernel/rcu/rcu_segcblist.h:
    /// 71-74): `READ_ONCE(flags) & f` (truthiness).
    pub fn test_flags(&self, flags: u8) -> bool {
        unsafe { core::ptr::read_volatile(&raw const self.flags) & flags != 0 }
    }

    /// `rcu_segcblist_is_enabled` (kernel/rcu/rcu_segcblist.h:
    /// 80-83).
    pub fn is_enabled(&self) -> bool {
        self.test_flags(SEGCBLIST_ENABLED)
    }

    /// `rcu_segcblist_is_offloaded` (kernel/rcu/rcu_segcblist.h:
    /// 89-97): `IS_ENABLED(CONFIG_RCU_NOCB_CPU)` ≡ FALSE in the
    /// reference config (design §1) → always false (the flag test is
    /// short-circuited — transcribed with the config reduction).
    pub fn is_offloaded(&self) -> bool {
        const _NOCB_ENABLED: bool = false; // CONFIG_RCU_NOCB_CPU unset
        if _NOCB_ENABLED && self.test_flags(SEGCBLIST_OFFLOADED) {
            return true;
        }
        false
    }

    /// `rcu_segcblist_restempty` (kernel/rcu/rcu_segcblist.h:
    /// 104-107): `!READ_ONCE(*READ_ONCE(tails[seg]))` — everything
    /// from `seg` on is empty (seg itself may hold callbacks).
    pub fn restempty(&self, seg: usize) -> bool {
        self.after(seg).is_null()
    }

    /// `rcu_segcblist_segempty` (kernel/rcu/rcu_segcblist.h:
    /// 113-118): DONE — `&head == tails[0]`; else `tails[seg-1] ==
    /// tails[seg]`.
    // (the C's raw-pointer `==` kept verbatim — the ptr_eq lint
    // would only rename the same address test).
    #[allow(clippy::ptr_eq)]
    pub fn segempty(&self, seg: usize) -> bool {
        if seg == RCU_DONE_TAIL {
            return &raw const self.head as *mut *mut RcuHead == self.tails[RCU_DONE_TAIL];
        }
        self.tails[seg - 1] == self.tails[seg]
    }

    // ---- the .c operations (kernel/rcu/rcu_segcblist.c) ----

    /// `rcu_segcblist_set_len` (rcu_segcblist.c:83-91): the #else
    /// `WRITE_ONCE(len, v)` (NOCB unset).
    pub fn set_len(&mut self, v: i64) {
        unsafe { core::ptr::write_volatile(&raw mut self.len, v) };
    }

    /// `rcu_segcblist_get_seglen` (rcu_segcblist.c:93-97):
    /// `READ_ONCE(seglen[seg])`.
    pub fn get_seglen(&self, seg: usize) -> i64 {
        unsafe { core::ptr::read_volatile(&raw const self.seglen[seg]) }
    }

    /// `rcu_segcblist_n_segment_cbs` (rcu_segcblist.c:99-108): the
    /// sum of the segment lengths.
    pub fn n_segment_cbs(&self) -> i64 {
        let mut len = 0i64;
        for i in RCU_DONE_TAIL..RCU_CBLIST_NSEGS {
            len += self.get_seglen(i);
        }
        len
    }

    /// `rcu_segcblist_set_seglen` (rcu_segcblist.c:111-115):
    /// `WRITE_ONCE(seglen[seg], v)`.
    pub fn set_seglen(&mut self, seg: usize, v: i64) {
        unsafe { core::ptr::write_volatile(&raw mut self.seglen[seg], v) };
    }

    /// `rcu_segcblist_add_seglen` (rcu_segcblist.c:117-121):
    /// `WRITE_ONCE(seglen[seg], seglen[seg] + v)`.
    pub fn add_seglen(&mut self, seg: usize, v: i64) {
        unsafe { core::ptr::write_volatile(&raw mut self.seglen[seg], self.seglen[seg] + v) };
    }

    /// `rcu_segcblist_move_seglen` (rcu_segcblist.c:123-137): the
    /// from==to early-out; zero-len early-out; add to, zero from.
    pub fn move_seglen(&mut self, from: usize, to: usize) {
        if from == to {
            return;
        }
        let len = self.get_seglen(from);
        if len == 0 {
            return;
        }
        self.add_seglen(to, len);
        self.set_seglen(from, 0);
    }

    /// `rcu_segcblist_inc_seglen` (rcu_segcblist.c:139-143):
    /// add_seglen(seg, 1).
    pub fn inc_seglen(&mut self, seg: usize) {
        self.add_seglen(seg, 1);
    }

    /// `rcu_segcblist_add_len` (rcu_segcblist.c:211-222): the
    /// rcu_barrier-race documentation at :145-207 — the #else branch:
    /// `smp_mb(); WRITE_ONCE(len, len + v); smp_mb()`.
    pub fn add_len(&mut self, v: i64) {
        // :219 — smp_mb() (Read header comment above).
        fence(Ordering::SeqCst);
        // :220 — WRITE_ONCE(rsclp->len, rsclp->len + v).
        unsafe { core::ptr::write_volatile(&raw mut self.len, self.len + v) };
        // :221 — smp_mb() (Read header comment above).
        fence(Ordering::SeqCst);
    }

    /// `rcu_segcblist_inc_len` (rcu_segcblist.c:230-233).
    pub fn inc_len(&mut self) {
        self.add_len(1);
    }

    /// `rcu_segcblist_init` (rcu_segcblist.c:238-252): head NULL;
    /// every tail = &head; every seglen 0; len 0; `set_flags
    /// (SEGCBLIST_ENABLED)` (init ENABLES — the C sets, never clears,
    /// the initial state).
    pub fn init(&mut self) {
        // :243 — rsclp->head = NULL.
        self.head = core::ptr::null_mut();
        // :244-247 — tails[i] = &head; set_seglen(i, 0).
        for i in 0..RCU_CBLIST_NSEGS {
            self.tails[i] = &raw mut self.head;
            self.set_seglen(i, 0);
        }
        // :248-250 — set_len 0; set_flags(SEGCBLIST_ENABLED).
        self.set_len(0);
        self.set_flags(SEGCBLIST_ENABLED);
    }

    /// `rcu_segcblist_disable` (rcu_segcblist.c:257-263): the two
    /// WARN_ON_ONCE (diagnostic-only, this module's header note — the
    /// control flow continues) + `clear_flags(SEGCBLIST_ENABLED)`.
    pub fn disable(&mut self) {
        self.clear_flags(SEGCBLIST_ENABLED);
    }

    /// `rcu_segcblist_ready_cbs` (rcu_segcblist.c:268-273): enabled
    /// && `&head != READ_ONCE(tails[RCU_DONE_TAIL])`.
    // (the C's raw-pointer `!=` kept verbatim — ptr_eq lint note as
    // in `segempty`).
    #[allow(clippy::ptr_eq)]
    pub fn ready_cbs(&self) -> bool {
        self.is_enabled()
            && !self.head.is_null()
            && &raw const self.head as *mut *mut RcuHead
                != unsafe { core::ptr::read_volatile(&raw const self.tails[RCU_DONE_TAIL]) }
    }

    /// `rcu_segcblist_pend_cbs` (rcu_segcblist.c:278-282): enabled &&
    /// !restempty(RCU_DONE_TAIL).
    pub fn pend_cbs(&self) -> bool {
        self.is_enabled() && !self.restempty(RCU_DONE_TAIL)
    }

    /// `rcu_segcblist_first_cb` (rcu_segcblist.c:287-293): enabled →
    /// head, else NULL.
    pub fn first_cb(&self) -> *mut RcuHead {
        if self.is_enabled() {
            self.head
        } else {
            core::ptr::null_mut()
        }
    }

    /// `rcu_segcblist_first_pend_cb` (rcu_segcblist.c:302-308):
    /// enabled → `*tails[RCU_DONE_TAIL]`, else NULL.
    pub fn first_pend_cb(&self) -> *mut RcuHead {
        if self.is_enabled() {
            self.after(RCU_DONE_TAIL)
        } else {
            core::ptr::null_mut()
        }
    }

    /// `rcu_segcblist_nextgp` (rcu_segcblist.c:313-320): no pending →
    /// false; else `*gsp = gp_seq[RCU_WAIT_TAIL]`, true.
    pub fn nextgp(&self) -> Option<RcuGpSeq> {
        if !self.pend_cbs() {
            return None;
        }
        Some(self.gp_seq[RCU_WAIT_TAIL])
    }

    /// `rcu_segcblist_enqueue` (rcu_segcblist.c:330-339): inc_len;
    /// inc_seglen(NEXT); `rhp->next = NULL`; `WRITE_ONCE(*tails[NEXT
    /// ], rhp)`; `WRITE_ONCE(tails[NEXT], &rhp->next)`.
    ///
    /// # Safety
    /// The list is initialized. Keep it in place and each enqueued
    /// head live and exclusive until removed, including across splices.
    /// Any stored callback must be valid for that head at dispatch.
    pub unsafe fn enqueue(&mut self, rhp: *mut RcuHead) {
        if self.head.is_null() {
            self.tails.fill(&raw mut self.head);
        }
        // :333 — rcu_segcblist_inc_len.
        self.inc_len();
        // :334 — rcu_segcblist_inc_seglen(rsclp, RCU_NEXT_TAIL).
        self.inc_seglen(RCU_NEXT_TAIL);
        // :335 — rhp->next = NULL.
        (*rhp).next = core::ptr::null_mut();
        // :336 — WRITE_ONCE(*rsclp->tails[RCU_NEXT_TAIL], rhp).
        core::ptr::write_volatile(self.tail_slot(RCU_NEXT_TAIL), rhp);
        // :337-338 — WRITE_ONCE(rsclp->tails[RCU_NEXT_TAIL],
        // &rhp->next).
        core::ptr::write_volatile(&raw mut self.tails[RCU_NEXT_TAIL], &raw mut (*rhp).next);
    }

    /// `rcu_segcblist_entrain` (rcu_segcblist.c:350-370): empty (by
    /// n_cbs) → false (make no change); else inc_len, `smp_mb()`,
    /// find the last non-empty segment i (NEXT down), inc_seglen(i),
    /// `*tails[i] = rhp`, re-point tails[i..=NEXT] = &rhp->next.
    ///
    /// # Safety
    /// Same lifetime and address requirements as [Self::enqueue].
    pub unsafe fn entrain(&mut self, rhp: *mut RcuHead) -> bool {
        // :356-357 — n_cbs == 0 → false.
        if self.n_cbs() == 0 {
            return false;
        }
        if self.head.is_null() {
            self.tails.fill(&raw mut self.head);
        }
        // :358 — inc_len.
        self.inc_len();
        // :359 — smp_mb() (counts updated before entrainment).
        fence(Ordering::SeqCst);
        // :360 — rhp->next = NULL.
        (*rhp).next = core::ptr::null_mut();
        // :361-363 — the last non-empty segment (NEXT down, DONE
        // excluded — the loop breaks at WAIT at the latest).
        let mut i = RCU_NEXT_TAIL;
        while i > RCU_DONE_TAIL {
            if !self.segempty(i) {
                break;
            }
            i -= 1;
        }
        // :364 — inc_seglen(i).
        self.inc_seglen(i);
        // :365 — WRITE_ONCE(*rsclp->tails[i], rhp).
        core::ptr::write_volatile(self.tail_slot(i), rhp);
        // :366-367 — for (; i <= NEXT; i++) tails[i] = &rhp->next.
        while i <= RCU_NEXT_TAIL {
            core::ptr::write_volatile(&raw mut self.tails[i], &raw mut (*rhp).next);
            i += 1;
        }
        true
    }

    /// `rcu_segcblist_extract_done_cbs` (rcu_segcblist.c:375-397):
    /// !ready → nothing; else `rclp->len = seglen(DONE)`;
    /// `*rclp->tail = head`; `head = *tails[DONE]`; `*tails[DONE] =
    /// NULL`; `rclp->tail = tails[DONE]`; for i NEXT down to DONE —
    /// tails ALIASING the DONE tail get re-pointed to &head;
    /// seglen(DONE) = 0.
    ///
    /// # Safety
    /// `cb` initialized; its tail aliases nothing that breaks the
    /// splice (the C's contract — extract targets are fresh lists in
    /// every baseline call site).
    pub unsafe fn extract_done_cbs(&mut self, cb: &mut RcuCblist) {
        // :380-381 — !ready_cbs → return.
        if !self.ready_cbs() {
            return;
        }
        // :382 — rclp->len = get_seglen(DONE).
        cb.len = self.get_seglen(RCU_DONE_TAIL);
        // :383 — *rclp->tail = rsclp->head.
        *cb.tail_slot() = self.head;
        let done_tail = self.tail_slot(RCU_DONE_TAIL);
        // :384 — WRITE_ONCE(rsclp->head, *rsclp->tails[DONE]).
        core::ptr::write_volatile(&raw mut self.head, self.after(RCU_DONE_TAIL));
        // :385 — WRITE_ONCE(*rsclp->tails[DONE], NULL).
        core::ptr::write_volatile(done_tail, core::ptr::null_mut());
        // :386 — rclp->tail = rsclp->tails[DONE].
        cb.tail = self.tails[RCU_DONE_TAIL];
        // :387-389 — the misordered-alias cleanup (NEXT down).
        let mut i = RCU_CBLIST_NSEGS - 1;
        loop {
            if self.tails[i] == self.tails[RCU_DONE_TAIL] {
                core::ptr::write_volatile(&raw mut self.tails[i], &raw mut self.head);
            }
            if i == RCU_DONE_TAIL {
                break;
            }
            i -= 1;
        }
        // :390 — set_seglen(DONE, 0).
        self.set_seglen(RCU_DONE_TAIL, 0);
    }

    /// `rcu_segcblist_extract_pend_cbs` (rcu_segcblist.c:403-420):
    /// !pend → nothing; else `rclp->len = 0`; splice
    /// `*tails[DONE]` onto the cblist; `rclp->tail = tails[NEXT]`;
    /// `*tails[DONE] = NULL`; for WAIT..NEXT — len += seglen(i),
    /// tails[i] = tails[DONE], seglen(i) = 0. (The pending segment's
    /// tail ends up NULL-terminated by the :415 write.)
    ///
    /// # Safety
    /// `cb` initialized (fresh in every baseline call site).
    pub unsafe fn extract_pend_cbs(&mut self, cb: &mut RcuCblist) {
        // :408-409 — !pend_cbs → return.
        if !self.pend_cbs() {
            return;
        }
        // :410 — rclp->len = 0.
        cb.len = 0;
        // :411 — *rclp->tail = *rsclp->tails[DONE].
        *cb.tail_slot() = self.after(RCU_DONE_TAIL);
        // :412 — rclp->tail = rsclp->tails[NEXT].
        cb.tail = self.tails[RCU_NEXT_TAIL];
        // :413 — WRITE_ONCE(*rsclp->tails[DONE], NULL).
        core::ptr::write_volatile(self.tail_slot(RCU_DONE_TAIL), core::ptr::null_mut());
        // :414-419 — for WAIT..NEXT.
        for i in (RCU_DONE_TAIL + 1)..RCU_CBLIST_NSEGS {
            // :415 — rclp->len += get_seglen(i).
            cb.len += self.get_seglen(i);
            // :416 — WRITE_ONCE(tails[i], tails[DONE]).
            let done = self.tails[RCU_DONE_TAIL];
            core::ptr::write_volatile(&raw mut self.tails[i], done);
            // :417 — set_seglen(i, 0).
            self.set_seglen(i, 0);
        }
    }

    /// `rcu_segcblist_insert_count` (rcu_segcblist.c:422-427):
    /// `add_len(rsclp, rclp->len)`.
    pub fn insert_count(&mut self, cb: &RcuCblist) {
        self.add_len(cb.len);
    }

    /// `rcu_segcblist_insert_done_cbs` (rcu_segcblist.c:432-452): the
    /// cblist empty → nothing; else add_seglen(DONE, rclp->len);
    /// `*rclp->tail = rsclp->head`; `head = rclp->head`; for DONE up
    /// — tails ALIASING &head get re-pointed to `rclp->tail` (the
    /// FIRST non-alias stops the loop); then re-init the cblist.
    ///
    /// # Safety
    /// The C's list-surgery contract (initialized structures, valid
    /// chain pointers).
    // (the C's raw-pointer `==` kept verbatim — ptr_eq lint note as
    // in `segempty`).
    #[allow(clippy::ptr_eq)]
    pub unsafe fn insert_done_cbs(&mut self, cb: &mut RcuCblist) {
        // :437-438 — !rclp->head → return.
        if cb.head.is_null() {
            return;
        }
        if self.head.is_null() {
            self.tails.fill(&raw mut self.head);
        }
        // :439 — add_seglen(DONE, rclp->len).
        self.add_seglen(RCU_DONE_TAIL, cb.len);
        // :440 — *rclp->tail = rsclp->head (splice behind the old
        // head).
        *cb.tail_slot() = self.head;
        // :441 — WRITE_ONCE(rsclp->head, rclp->head).
        core::ptr::write_volatile(&raw mut self.head, cb.head);
        // :442-446 — the &head aliasing walk (the `else break`).
        for i in RCU_DONE_TAIL..RCU_CBLIST_NSEGS {
            if &raw const self.head as *mut *mut RcuHead == self.tails[i] {
                core::ptr::write_volatile(&raw mut self.tails[i], cb.tail);
            } else {
                break;
            }
        }
        // :447-448 — rclp->head = NULL; rclp->tail = &rclp->head.
        cb.head = core::ptr::null_mut();
        cb.tail = &raw mut cb.head;
    }

    /// `rcu_segcblist_insert_pend_cbs` (rcu_segcblist.c:455-465): the
    /// cblist empty → nothing; else add_seglen(NEXT, rclp->len);
    /// `*tails[NEXT] = rclp->head`; `tails[NEXT] = rclp->tail`.
    ///
    /// # Safety
    /// The C's list-surgery contract.
    pub unsafe fn insert_pend_cbs(&mut self, cb: &mut RcuCblist) {
        // :459-460 — !rclp->head → return.
        if cb.head.is_null() {
            return;
        }
        if self.head.is_null() {
            self.tails.fill(&raw mut self.head);
        }
        // :462 — add_seglen(NEXT, rclp->len).
        self.add_seglen(RCU_NEXT_TAIL, cb.len);
        // :463 — WRITE_ONCE(*rsclp->tails[NEXT], rclp->head).
        core::ptr::write_volatile(self.tail_slot(RCU_NEXT_TAIL), cb.head);
        // :464 — WRITE_ONCE(rsclp->tails[NEXT], rclp->tail).
        core::ptr::write_volatile(&raw mut self.tails[RCU_NEXT_TAIL], cb.tail);
    }

    /// `rcu_segcblist_advance_compact` (rcu_segcblist.c:473-496):
    /// re-point the misordered WAIT-below-i tails to the DONE tail;
    /// then close the gap: for (j = WAIT; i < NEXT; i++, j++) — break
    /// when tails[j] aliases tails[NEXT] (no more callbacks), else
    /// tails[j] = tails[i], move_seglen(i→j), gp_seq[j] = gp_seq[i].
    fn advance_compact(&mut self, mut i: usize) {
        // SAFETY: every tail slot written here addresses the
        // struct's own fields / the callback chain the segcblist
        // owns (the module-header pointer model — the writes happen
        // under the live `&mut self`).
        unsafe {
            // :480-482 — the misordered tails cleanup.
            let mut j = RCU_WAIT_TAIL;
            while j < i {
                let done = self.tails[RCU_DONE_TAIL];
                core::ptr::write_volatile(&raw mut self.tails[j], done);
                j += 1;
            }
            // :489-495 — the gap close.
            j = RCU_WAIT_TAIL;
            while i < RCU_NEXT_TAIL {
                if self.tails[j] == self.tails[RCU_NEXT_TAIL] {
                    break; // No more callbacks.
                }
                let t = self.tails[i];
                core::ptr::write_volatile(&raw mut self.tails[j], t);
                self.move_seglen(i, j);
                self.gp_seq[j] = self.gp_seq[i];
                i += 1;
                j += 1;
            }
        }
    }

    /// `rcu_segcblist_advance` (rcu_segcblist.c:501-533): the
    /// `poll_state_synchronize_rcu_full` GP check against the segment
    /// gp_seq values, moving completed segments to DONE; the compaction
    /// after. The GP state is INJECTED (the seam of design §4 — the
    /// C consults the global rcu_state/root rnp; the arithmetic is
    /// the identical `poll_state_synchronize_rcu_full`,
    /// kernel/rcu/tree.c:3667-3675).
    pub fn advance(&mut self, gp: &GpPollState) {
        // :517 — restempty(DONE) → return (the !is_enabled WARN is
        // the diagnostic-only note of this module's header).
        if self.restempty(RCU_DONE_TAIL) {
            return;
        }
        // SAFETY: the tail slots address the struct's own fields /
        // the owned callback chain (module-header pointer model).
        unsafe {
            // :525-530 — the advance walk (i STOPS at the first not-done
            // segment; on exit i is the first NOT advanced — :532 passes
            // it to advance_compact).
            let mut i = RCU_WAIT_TAIL;
            while i < RCU_NEXT_TAIL {
                if !gp.poll_full(&self.gp_seq[i]) {
                    break;
                }
                let t = self.tails[i];
                core::ptr::write_volatile(&raw mut self.tails[RCU_DONE_TAIL], t);
                self.move_seglen(i, RCU_DONE_TAIL);
                i += 1;
            }
            // :533-535 — no segment moved → return.
            if i == RCU_WAIT_TAIL {
                return;
            }
            // :536 — advance_compact(rsclp, i).
            self.advance_compact(i);
        }
    }

    /// `rcu_segcblist_accelerate` (rcu_segcblist.c:544-611): find the
    /// segment `i` preceding the oldest segment at-or-after `gs`
    /// (skipping empties, ULONG_CMP_LT on the gp norm, NEXT_READY
    /// down); all segments below i merge into i; `gs` labels
    /// i..NEXT_READY; tails collapse. Returns whether callbacks
    /// waiting on `gs` exist.
    pub fn accelerate(&mut self, gs: &RcuGpSeq) -> bool {
        // :549-550 — restempty(DONE) → false.
        if self.restempty(RCU_DONE_TAIL) {
            return false;
        }
        // :562-565 — the oldest-segment scan (the ULONG_CMP_LT = the
        // wrapping signed difference). C: `for (i = NEXT_READY; i >
        // DONE; i--) if (...) break;` — exhausted leaves i == DONE.
        let mut i = RCU_NEXT_READY_TAIL;
        let mut found = false;
        while i > RCU_DONE_TAIL {
            if !self.segempty(i) && (self.gp_seq[i].norm.wrapping_sub(gs.norm) as i64) < 0 {
                found = true;
                break;
            }
            i -= 1;
        }
        if !found {
            i = RCU_DONE_TAIL;
        }
        // :589-591 — all segments are at-or-after gs (i fell through
        // or is the oldest non-done itself) → false (the next advance
        // will straighten it out). NOTE the C's `restempty(i)` test —
        // with i possibly 0 (DONE): restempty(0) is the non-pend case
        // already excluded above, the `++i >= NEXT` the fresh-NEXT
        // case.
        if self.restempty(i) || {
            i += 1;
            i >= RCU_NEXT_TAIL
        } {
            return false;
        }
        // :594-595 — merge the accounting below i into i.
        let mut j = i + 1;
        while j <= RCU_NEXT_TAIL {
            self.move_seglen(j, i);
            j += 1;
        }
        // :604-608 — collapse tails i..NEXT_READY onto NEXT, label
        // the gp_seq. SAFETY: the tail slots address the struct's own
        // fields / the owned chain (module-header pointer model).
        unsafe {
            while i < RCU_NEXT_TAIL {
                let next = self.tails[RCU_NEXT_TAIL];
                core::ptr::write_volatile(&raw mut self.tails[i], next);
                self.gp_seq[i] = *gs;
                i += 1;
            }
        }
        true
    }

    /// `rcu_segcblist_merge` (rcu_segcblist.c:614-643): extract the
    /// src's done + pending cbs (fresh cblists), zero the src's len
    /// (the :633-635 "no smp_mb — CPU-hotplug lock excludes
    /// rcu_barrier" note), insert them on the dst (counts THEN the
    /// lists), re-init the src. lockdep_assert_cpus_held elided (no
    /// lockdep yet — recorded).
    ///
    /// # Safety
    /// Both lists must be initialized in place. Keep the destination
    /// fixed and transferred heads live and exclusive until removed.
    pub unsafe fn merge(&mut self, src: &mut SegCbList) {
        let mut donecbs = RcuCblist::zeroed();
        donecbs.init();
        let mut pendcbs = RcuCblist::zeroed();
        pendcbs.init();

        // :626-627 — the src extractions.
        unsafe {
            src.extract_done_cbs(&mut donecbs);
            src.extract_pend_cbs(&mut pendcbs);
        }

        // :628-635 — src len 0 (plain set — the note above).
        src.set_len(0);

        // :637-640 — the dst insertions (counts first).
        self.insert_count(&donecbs);
        self.insert_count(&pendcbs);
        unsafe {
            self.insert_done_cbs(&mut donecbs);
            self.insert_pend_cbs(&mut pendcbs);
        }

        // :642 — rcu_segcblist_init(src).
        src.init();
    }
}
