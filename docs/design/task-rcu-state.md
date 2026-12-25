# Task RCU reader state (M-B.31 — the `task` row)

Status: scoped 2026-12-25. Source: the v7.3.9 pin
(d88db0af). Config: CONFIG_PREEMPT_RCU=y; CONFIG_PROVE_LOCKING is
NOT set; CONFIG_RCU_STRICT_GRACE_PERIOD is absent. Consumers:
docs/inventory/dependency-tracking.md `task` -> the grace row's
G-2/G-3 reader machinery.

## 1. The pinned contract

`include/linux/sched.h:951-954` (PREEMPT_RCU=y block):
`int rcu_read_lock_nesting; union rcu_special
rcu_read_unlock_special; struct list_head rcu_node_entry; struct
rcu_node *rcu_blocked_node;` — the `union rcu_special` is THIS
pin's 4-u8 form (sched.h:790-798): `b.blocked`, `b.need_qs`,
`b.exp_hint`, `b.need_mb` as four `u8`s over a `u32 s` (NOT the
older five-bitfield layout — mirroring the wrong generation is the
constant-level trap here).

`kernel/rcu/tree_plugin.h` (PREEMPT_RCU=y, PROVE_LOCKING off):

- `rcu_preempt_read_enter` (:389-392):
  `WRITE_ONCE(current->rcu_read_lock_nesting, READ_ONCE(...) + 1)`
  — a RAW READ-modify-WRITE, no RMW atomic, no preempt_count leg.
- `rcu_preempt_read_exit` (:394-400): `ret = READ(nesting) - 1;
  WRITE(nesting, ret); return ret;` — an UNCONDITIONAL decrement.
- `rcu_preempt_depth_set` (:402-405): WRITE(nesting, val).
- `__rcu_read_lock` (:412-421): read_enter; the PROVE_LOCKING
  `> RCU_NEST_PMAX` warn is compile-time OUT; the
  STRICT_GRACE_PERIOD need_qs leg is compile-time OUT (config
  absent). Net: ONE live statement.
- `__rcu_read_unlock` (:431-449): barrier; `if
  (rcu_preempt_read_exit() == 0) { barrier; if
  (READ_ONCE(t->rcu_read_unlock_special.s))
  rcu_read_unlock_special(t); }`; the PROVE_LOCKING warn is OUT.
  This pin has NO `!= 1` branch and NO INT_MIN dance (the older
  upstream window is gone — mirroring it is the shape trap).
- `rcu_preempt_depth()` (rcupdate.h:100): `READ_ONCE(current->
  rcu_read_lock_nesting)`.
- `RCU_NEST_PMAX` (:386) = `INT_MAX / 2` — referenced ONLY by the
  compile-out warns (carry it, never a gate).

`rcu_read_unlock_special` (:751+) is the rnp->blkd_tasks/boost/
wake half: the GRACE row's G-3, not this row. Every pinned writer
of a special bit lives in the block/context-switch machinery
(tree_plugin.h:307, :334-339 and friends) = the G-2 task-blocking
machinery. In THIS row's corpus nothing can set a special bit
(no blocking leg exists yet) and the pinned read-side never does
(the only in-line setter is the compile-out STRICT leg) — so the
special() leg is carried structurally and its call is a FAIL-LOUD
SEAM on BOTH sides (the machine harness's exit-3/panic pattern):
a corpus that ever reaches it diverges loudly, and the obligation
stays tracked open until G-3 lands it.

## 2. Placement

New crate `rust/kernel/task` (the first task slice): the
task_struct STORAGE for the fields above (sched.h order), task
identity (`pid`, `comm` — the fields the dump observes), the
`current()` model (a single-threaded CURRENT slot — the harness
model this repo already uses for per-cpu state), and the
switch-current op the identity/migration checks need. The frozen
READER FUNCTIONS live where the pin puts them — kernel/rcu — so
`rcu::reader` carries `__rcu_read_lock`/`__rcu_read_unlock`/
`rcu_preempt_depth(_set)` generic over a `RcuTaskState` trait
(nesting + special accessors) that `task::Task` implements — the
same contract-parameterization M-B.26 used for `call_rcu`'s
`&mut Machine`. Dependency: task -> rcu (rcu_blocked_node is a
`*mut RcuNode`, the gp.rs type); NO cycle (rcu names only its own
trait).

## 3. Corpus

`tools/oracle/rcu/scenarios-task.txt` -> `corpus-task` (the third
grammar in the same harness; `# scenario-task NAME` marker +
`B <n>` boot builds the g_task_pool + sets current = task 0):

    v                  rcu_read_lock()   on current
    u                  rcu_read_unlock() on current
    j <id>             current := task id (the context-switch model)
    d <id> <nesting>   script rcu_preempt_depth_set(id, val)
    p <id> <s-hex>     script rcu_read_unlock_special.s (the union's
                       word view; the four u8 views print per field)

Per-op record `R <id> <nesting> <s-hex> <blocked> <need_qs>
<exp_hint> <need_mb> <on-task>` — one line per task pool member
(roster order) after every op, plus the machine P record (proof the
reader path leaves the machine at rest — `w`/`sw`/`gp` columns).
Rust mirror: rust/kernel/rcu/tests/oracle_dump_task.rs (the task
crate through the SAME rcu::reader code the corpus drivers call —
no interpreter-side arithmetic).

## 4. Predictions (recorded BEFORE the first corpus run)

- P1 NESTING: `v v u` on a fresh task = 2,1,0 — the UNCONDITIONAL
  exit-decrement means an UNBALANCED `u u` from depth 1 goes 0 then
  NEGATIVE (-1), NOT a clamp at 0 (a clamp-at-zero or a
  `!= 1`-branch mirror dies here).
- P2 CROSS-TASK: `v j1 u` leaves task0 at 1 and task1 at 0 — the
  state is PER-TASK (a `__this_cpu`-style or single-counter model
  decrements the wrong task and shows 0/... divergence immediately).
- P3 THE UNION: scripting s = 0x04030201 prints
  blocked=0x01 need_qs=0x02 exp_hint=0x03 need_mb=0x04 (little-
  endian byte views; a bitfield-generation mirror maps these wrong).
- P4 SENTINEL: s scripted NON-ZERO + `u` down to depth 0 must be
  AVOIDED in the corpus (the seam would fire on both sides — that
  IS the gate; the scenarios stay clear of it, the obligation
  covers the leg).
- P5 REST: every R row coexists with an UNCHANGED machine P row
  (the reader path touches NO grace state in this config — a
  model that, say, notes a QS on unlock diverges on P).

## 5. First-run conflicts & resolutions

- R-1 (data-side, the G-4b trap AGAIN): the scenarios header's
  second line read `# scenarios ...` — the PLURAL starts with
  `# scenario`, so the C marker probes matched zero legs (echoed,
  harmless) while the Rust interpreter's strict `starts_with
  ("# scenario")` panic (the corpus-xa interpreter pattern) FIRED.
  Resolution: the wording became `# cases ...` (data fix — the
  strict interpreter is the hardened gate, the scenarios stay
  clear). Both sides agree on the fixed corpus: the FIRST-RUN
  C-vs-Rust dump diff after the fix was ZERO lines (162).
- R-2 (probe-side, recorded not data): the first clamp probe used
  `saturating_sub(1)` — for i32 that saturates at i32::MIN, not 0,
  so it is pin-equivalent over the whole corpus and the probe
  correctly reported NOT DETECTED (a VACUOUS mutation, not a gate
  hole). The real trap is clamp-at-zero: `(x - 1).max(0)` was
  DETECTED at exactly the predicted line (`R 0 -1` -> `R 0 0`,
  nesting-unbalanced). The `!= 1`/INT_MIN-generation shape cannot
  be separated by a corpus-visible probe until a special bit is
  ever set (the seam discipline) — the union-view probe (the
  wrong-generation mirror) covers that trap class instead.
- R-3 (coverage, data-side): the drafted `d 1 7` initially sat
  while current WAS task 1 — the d-op's swap-in leg (the pinned
  setter only ever touches current) was not exercised against a
  NON-current target. The scenario moved `d 1 7` after `j 0`.
