# Dependency order

## Bounded resume

1. Read only AGENTS.md, PROGRESS.md and this plan initially (combined limit
   12 KiB). Run `git status --short -- . ':(top,exclude)prompts/**'`,
   `git log -3 --oneline -- . ':(top,exclude)prompts/**'` and
   `git -C ../ferrinux-ref/linux rev-parse HEAD`. Compare with the full pin
   in docs/provenance.md before using the reference. If missing, recover the
   official pinned tree using that record and verify it before proceeding.
2. Run `python3 tools/tests/context.py ID upstream:START-END rust/path:START-END rust/test:START-END`
   with real paths and line ranges (see PROGRESS.md). Refresh stale ranges
   by symbol. Read the caller and the failure path before proposing a fix.
   State the upstream behavior, current mismatch, owner and falsifying test
   in the conversation. Run `python3 tools/tests/dependencies.py` for actionable work.
   Check the active ID in PROGRESS and use [the index](docs/index.md)
   to select one obligation, its implementation mapping and nearest evidence.
   Inspect at most three supporting documents per lookup, up to 120 lines each.
   Search larger files by symbol or unit first. Check actual code, tests and
   logs against the claim. Never preload the ledger or entire inventories.
3. Fetch further targeted sections in batches as dependencies require. Keep
   only pin, task, invariants, evidence paths, blockers and next action in the
   working summary. These limits govern documentation retrieval, never the
   depth of verification or scope of implementation.

## Dependency closure

Before selecting work and after every prerequisite change, consult the
[register](docs/inventory/dependency-tracking.md). Record unresolved inputs
and each affected consumer, including indirect callers and configuration
variants. Search the pinned and Rust call graphs for missing edges.

For any changed, newly available or corrected input, run
`python3 tools/tests/dependencies.py ID` for its full impact, even if closed.
Run `python3 tools/tests/dependencies.py --reopen ID` to mark the input
and every affected row `recheck`. Previous proof becomes historical. Revisit each
consumer, integrate the real behavior, retire superseded approximations
and reverify state, errors, side effects and logs. Prioritize newly feasible
repairs over unrelated coverage. Keep only the active ID and next action
in PROGRESS. Record evidence separately.

Dependencies constrain closure, not work order inside a cycle. Implement
the smallest necessary work on either side, including a downstream caller
needed to exercise its prerequisite. Keep at least one viable entry active.
Repeat impact analysis and verification until every edge is resolved.
Close a cycle together only after testing all directions. A recorded gap,
partial implementation or milestone never discharges an obligation.

## Dependency gates

Follow actual callers for each configuration. An edge means a prerequisite
for a functional claim. Bootstrap dependencies may require several passes.

1. Pin and reproduce each reference configuration and fixture. Maintain
   source inventory, Kconfig and ABI mappings, exception register and build
   interfaces across all architectures. Gate each port on matching evidence.
2. Trace boot and hardware setup through init/main.c start_kernel,
   arch setup, memblock, zones, buddy and mm_core_init into kmem_cache_init.
   Prove page ownership, layout, failure unwind and recycling through a real
   allocator consumer. See [allocator audit](docs/inventory/foundations.md).
3. Establish execution and lifetime support alongside allocation. Verify
   interrupt state, atomics, lock order, preemption, scheduler, timers and
   RCU grace periods before shared mutable consumers. Preserve early single
   CPU paths and validate SMP separately.
4. Replace bounded stores through those primitives. Prove Maple Tree range
   updates and page-table effects for MM. Prove VFS object ownership, name
   storage, descriptor growth and final release. Integrate credentials,
   capabilities, namespaces, ACLs and LSM hooks before permission claims.
5. Trace process creation, exec, faults, signals and syscall dispatch through
   real consumers. Connect VFS, page cache, writeback, block and filesystems.
   Use bus, IRQ, DMA and driver lifecycle prerequisites for devices and
   networking. Recheck all remaining baseline areas against inventory,
   including modules, security, cgroups, tooling and installation.

For every edge apply [verification](docs/engineering/verification.md).
Repair a failing prerequisite before expanding dependents. Existing partial
consumers supply tests and integration points. Boot line order never selects
the next unit.
