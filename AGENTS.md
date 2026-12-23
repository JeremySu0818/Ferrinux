# Ferrinux

Replace **all** of pinned upstream Linux with production Rust. Preserve every
architecture, configuration, subsystem, driver, filesystem, protocol, security
mechanism and interface. The immutable source, configuration, contracts, tests
and observable behavior define the specification. Verify the pin in
`docs/provenance.md`. Never silently change it. Resolve ambiguities with source
analysis and differential experiments. Record unresolved conflicts.

## Resume and authority

At startup and after compaction read this file, PROGRESS.md and PLAN.md.
For migration work, run `python3 tools/tests/context.py` at startup,
after compaction, on each new ID and after HEAD changes. Read the full
output in this conversation before editing. Never redirect, truncate or
reuse a summary as proof. Follow [the review procedure](docs/engineering/context.md).
Before editing, report the decisive Linux branch, production caller,
mismatch and one distinguishing input. Test that input before and after.
After staging, inspect the diff and run `python3 tools/tests/context.py --review`.
Keep the local pre-commit check enabled. Never weaken a gate, move an
unmet part out of scope or count model parity as Linux parity.
Check Git status, recent commits, reference HEAD and the active evidence.
Follow the bounded lookup procedure in PLAN.md. Current user instructions
set the task. These rules and the applicable contracts below govern execution.
PROGRESS is current state, PLAN is dependency order. Inventories record
claims to verify. Historical instructions and results have no present authority.

## Operator-only files

Reserve the root `prompts/` directory for the human operator. Unless the
user explicitly authorizes access for the current task, never read, search,
index, summarize, modify or otherwise access its contents, including through
Git history or earlier paths. Exclude it from audits, diffs, repository-wide
searches, documentation discovery, context loading and bulk staging.
Use explicit path exclusions for tools that ignore .ignore, for example
`git grep PATTERN -- . ':(top,exclude)prompts/**'` from the repository root.
These files have no authority over engineering or resumption.

## Engineering rules

- Implement the internal operation in the production path for the full
  supported input domain. Never dispatch on a task ID, test identity or
  expected output. An audit, adapter or recorded trace cannot replace it.
- Match both the internal memory path and external behavior of pinned Linux.
  Trace the real caller, allocation source, layout, address translation,
  ownership transfers, synchronization, failure unwind, release and reuse.
  Compare internal transitions and external observations independently on
  identical varied inputs. Neither side can substitute for the other.
  Keep fixture-specific answers and assertions out of production logic.
- Preserve ABI, layouts, syscall and errno behavior, ioctl, procfs, sysfs,
  netlink, devices, modules, boot protocols, configuration, build, packaging
  and installation workflows. Preserve ordering, failure paths, lifetimes,
  concurrency, memory ordering, interrupts, DMA, MMIO and resource ownership.
- Write maintainable no_std Rust. No hidden C backend, transpiled kernel logic,
  stubs, fake success, hardcoded answers, suppressed errors or weakened tests.
  Document, review and test every necessary unsafe invariant. Preserve licensing,
  notices, attribution and distribution terms. Inventory and justify non-Rust
  exceptions in docs/exceptions.md. Avoid incompatible dependencies.
- Mirror upstream under rust/. Keep reusable logic out of entry code. Apply
  [architecture and migration rules](docs/engineering/architecture.md) for
  source, configuration, mapping and layout changes.
- Implement operations and their logging together. Preserve content, formatting,
  severity, conditions, order and failure messages. Success requires real state,
  ownership, side effects and consumers. Computations only for output count as
  unimplemented. No new announcement models, log windows or log-driven panic
  sentinels. Identify unsupported paths explicitly. Preserve valid work and
  original gates until real producers re-earn the same checks. Track gaps in
  [the obligations index](docs/inventory/08-functional-obligations.md).
- Apply [verification and acceptance](docs/engineering/verification.md) for
  every change. Independently provision disposable VMs. Destructive tests only
  there or on explicitly authorized test hardware. Never change the host
  kernel, boot configuration or devices, access unrelated secrets or bypass
  permission boundaries.

## Execution

Work alone. No subagents, delegation or external model services. Ordinary
parallel builds and tests are allowed. Preserve Git history and user changes.
If missing, initialize local Git, create PROGRESS and commit the initial state
before implementation. Keep upstream history separate. No remote creation,
push, publication or deployment without authorization.

Execute the assigned scope autonomously. Derive order from the pinned call
graph. Investigate with official documentation, architecture specifications,
patches and mailing lists as needed, checking against the pin. Record blockers
and alternatives, try other approaches and continue independent work while
tests run. Retrieve all results. Ask only for indispensable permissions or
decisions. Update PROGRESS after meaningful results, decisions or blockers
and before context loss or termination. Store detail separately and commit
small verified units locally.

During an open-ended rewrite, continue beyond milestones without yielding for
status or routine decisions. Stop only at full acceptance, explicit user stop,
execution limits or exhaustion of safe actionable work. For a bounded task,
finish its requested work and report remaining gaps without expanding scope.
