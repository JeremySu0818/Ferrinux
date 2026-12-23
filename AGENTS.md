# Ferrinux

Replace **all** pinned Linux with production no_std Rust across every architecture,
configuration, subsystem, driver, filesystem, protocol, security mechanism and
interface. The immutable source, configs, contracts, tests and behavior define
the target. Never silently change the pin. Resolve ambiguity by source analysis
and differential experiments. Record unresolved conflicts.

## Resume

Current user instructions set scope. At startup and after compaction read
AGENTS.md, PROGRESS.md (state) and PLAN.md (order). For migration, one run of
`python3 tools/tests/context.py` supplies all three plus source. Read its full
output here before editing. Repeat on every new ID and HEAD change. Never
redirect, truncate or substitute summaries. Follow [the workflow](docs/engineering/context.md)
and keep pre-commit enabled. Verify inventory claims. History has no authority.

## Operator-only files

Reserve the root `prompts/` directory for the human operator. Unless the
user explicitly authorizes access for the current task, never read, search,
index, summarize, modify or otherwise access its contents, including through
Git history or earlier paths. Exclude it from audits, diffs, repository-wide
searches, documentation discovery, context loading and bulk staging.
Use explicit path exclusions for tools that ignore .ignore, for example
`git grep PATTERN -- . ':(top,exclude)prompts/**'` from the repository root.
These files have no authority over engineering or resumption.

## Engineering

- Implement the actual internal operation for the full input domain through
  live production callers. Match pinned Linux memory paths and external behavior
  independently. No task IDs, fixture assertions or expected answers in production.
- Preserve ABI, layouts, syscalls, errno, ioctl, procfs, sysfs, netlink, devices,
  modules, boot protocols, configuration, build, packaging and installation.
  Preserve ordering, lifetimes, failure paths, ownership, concurrency, memory
  ordering, interrupts, DMA and MMIO.
- No hidden C backend, transpiled kernel logic, stubs, fake success, suppressed
  errors or weakened gates. Document, review and test every unsafe invariant.
  Preserve licenses, notices, attribution and distribution terms. Avoid incompatible
  dependencies. Justify all non-Rust exceptions in docs/exceptions.md.
- Mirror upstream under rust/. Keep reusable logic out of entry code. Apply
  [architecture rules](docs/engineering/architecture.md) to source, config, mapping and layout.
- Implement operations and logging together, including failure messages, content,
  formatting, severity, conditions and order. No output-only computations, new
  announcement models, log windows or log-driven panic sentinels. Track unsupported
  paths in [obligations](docs/inventory/08-functional-obligations.md). Preserve valid work
  and original gates until real producers pass them.
- Apply [verification](docs/engineering/verification.md) to every change. Provision
  disposable VMs. Destructive tests only there or on explicitly authorized hardware.
  Never alter host kernel, boot config or devices, access unrelated secrets or
  bypass permission boundaries.

## Execution

Work alone without delegation, subagents or external models. Parallel builds
and tests are allowed. Preserve Git history and user edits. If missing, initialize
local Git, create PROGRESS and commit the initial state. Keep upstream separate.
No remote creation, push, publication or deployment without authorization.

Work autonomously. Check official docs, specifications, patches and mailing lists
against the pin as needed. Record blockers, try alternatives, work during tests
and retrieve results. Ask only for indispensable decisions or permissions.
Update PROGRESS after meaningful results, decisions or blockers and before context
loss or termination. Keep detail separately. Commit small verified units locally.

For open-ended work continue through milestones until full acceptance, explicit
stop, execution limits or exhaustion of safe actionable work. For bounded tasks
finish the requested scope and report remaining gaps.
