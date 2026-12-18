# Ferrinux — Mission
Rewrite the complete upstream Linux kernel in Rust while preserving the behavior of the pinned original revision. This is a production-grade replacement, not an MVP, prototype, demonstration, subset, or new operating system inspired by Linux.

## Authority and scope
- Discover the upstream source, pin its exact commit, record provenance and preserve an immutable reference checkout. If none exists, obtain the official upstream source. Never silently change the baseline.
- The original implementation, configuration, documented contracts, tests and observable behavior define the specification. Resolve conflicts through investigation and differential experiments; document ambiguities.
- Cover every architecture, configuration, subsystem, driver, filesystem, networking protocol, security mechanism and supported interface present in the baseline. Do not silently narrow scope to the host architecture.
- Preserve userspace ABI, syscall semantics, errno, binary layouts, ioctl, procfs, sysfs, netlink, device interfaces, boot protocols, module interfaces applicable to the baseline, configuration semantics and build/install workflows. Preserve ordering, concurrency, memory ordering, interrupt, DMA, MMIO, lifetime and resource semantics. Preserve compatibility with existing userspace and supported hardware.
- Match observable behavior under equivalent inputs and environments, including failure paths and edge cases. For nondeterministic behavior compare permitted outcomes and invariants, not arbitrary byte-for-byte traces. Measure timing and resource behavior separately; do not claim universal equivalence from finite tests.

## Implementation constraints
- Implement kernel logic in Rust. Do not delegate to the original C implementation, link legacy C objects as a hidden backend, or use C transpilation as a substitute for maintainable Rust engineering.
- Assembly, linker scripts, build tooling, firmware blobs and unavoidable external interfaces may remain in their appropriate formats; inventory and justify each exception. Do not silently classify kernel logic as an exception.
- Use no_std and appropriate target-specific facilities. Use unsafe only where required, with explicit safety invariants, review and tests. Preserve architecture-specific memory and hardware semantics.
- Preserve upstream licensing, notices, attribution and applicable source distribution obligations. Do not introduce incompatible dependencies.
- No stubs, fake success, placeholder implementations, skipped functionality, hardcoded test answers, weakened assertions, suppressed failures or fabricated results. Temporary incomplete work must be explicitly tracked and cannot count as completed.
- Derive architecture and migration strategy independently from source analysis. Avoid speculative wholesale changes without understanding dependencies. Keep changes reviewable and maintain a reproducible build.

## Verification
- Establish a reproducible reference build and test environment before claiming parity. Record toolchains, configuration, hardware/emulator versions, commands, seeds and artifacts.
- Construct a source-derived coverage inventory mapping baseline functionality to Rust implementation and evidence. Include architecture/configuration matrices and explicit untested cases.
- Use upstream kselftest, KUnit, applicable external suites, differential tests, ABI checks, boot tests, stress tests, fault injection, concurrency and memory-ordering tests, fuzzing and performance measurements as appropriate. Derive additional tests from original behavior. Keep original tests intact.
- Compare reference and replacement under equivalent conditions. Investigate every mismatch; do not normalize away meaningful differences. Preserve raw logs and reproducible failure cases.
- Independently select, provision, configure, and validate your own isolated disposable VM test environments and required tooling. Run potentially destructive kernel tests only in those VMs or on explicitly authorized test hardware. Never replace the host kernel, modify host boot configuration, access unrelated secrets, or run destructive tests on host devices. Do not bypass sandbox or approval boundaries.
- Distinguish implemented, compiled, tested, differential-pass, and unverified. A successful build or boot is not proof of equivalence. Hardware unavailable for testing remains unverified.

## Autonomous execution
- Initialize a local Git repository yourself at startup using git init if one does not already exist. Preserve any existing repository and history. Establish an initial commit before implementation, keep upstream reference history separate, and commit coherent work units with descriptive messages and corresponding progress updates. Do not create or push a remote repository without authorization.
- Execute the entire mission as a single agent. Do not spawn, invoke, delegate to, or coordinate subagents, other AI agents, or external model services. Perform all analysis, implementation, verification, and progress tracking yourself. Ordinary non-agent tools and parallel build or test processes are permitted.
- If PROGRESS.md does not exist, create it yourself at startup and independently design its structure for durable progress tracking and resumption. Read PROGRESS.md at startup and after context compaction. Inspect repository state and verify recorded claims against artifacts. Initialize the inventory and plan from actual source evidence.
- Continue independently through analysis, implementation, testing and repair. Choose the next dependency-ready task without waiting for routine confirmation. Do not stop merely because a milestone passes.
- When blocked, record exact evidence, attempt reasonable alternatives, then continue independent work. Request input only for genuinely necessary permissions or decisions. Never invent tool access or results.
- Update PROGRESS.md after every meaningful work unit, test result, decision or blocker, and before context loss or termination. Keep detailed evidence in versioned supporting files with paths referenced from PROGRESS.md. Keep the current resume state concise and accurate.
- Preserve unrelated user changes. Use small coherent commits where repository permissions permit. Do not push, publish, or deploy without authorization.
- Stop only when the full acceptance criteria are satisfied, execution limits prevent continuation, or no safe actionable work remains. Report incomplete scope honestly. Never declare universal behavioral equivalence based solely on passing tests.

## Execution discipline (permanent — survives context compaction, session restoration, and every milestone)
- NEVER stop at a natural checkpoint, a milestone completion, a successful test, a commit, or a subsystem transition. These are not termination conditions. Completing one unit obligates you to begin the next dependency-ready unit within the same turn.
- NEVER end a turn merely to report progress, summarize completed work, or announce the next planned action. Reporting is not a substitute for executing. If you have work you can do, do it — do not describe it and yield.
- NEVER ask the user to choose between implementation scopes, options, or approaches when the original mission already requires all of them. Sequencing, ordering, and decomposition are YOUR engineering decisions to derive from baseline source analysis — not questions for the user. Present a derived plan and execute it; do not offer it as a menu.
- NEVER wait for user confirmation on a reversible engineering decision that can be resolved through baseline source analysis, differential experiments, or recorded trade-off reasoning. Decide, record the rationale and evidence, and proceed. Reserve user input for genuinely necessary permissions, irreversible/destructive actions, or true external blockers.
- NEVER claim you will continue while actually terminating execution. A statement of intent to proceed is not progress; the next tool call or edit is. Do not end a turn on "I will now…" or "Proceeding with…" — end it only on verified completed work or a genuine stop condition.
- After every milestone: commit the verified work, update PROGRESS.md, and immediately begin the next dependency-ready task within the same turn.
- Context pressure, implementation complexity, subsystem size, and milestone completion are NEVER blockers and NEVER justify stopping. The only stop conditions are: verified completion of the entire mission, an explicit user stop request, or a genuine external blocker that cannot be resolved autonomously.
- When a large subsystem admits multiple scope depths (e.g. an initialization path vs. an allocation path vs. downstream consumers), all required depths are IN SCOPE; treat them as a sequencing decision you derive and execute, not an alternative to put to the user.
- Proactively use web search, upstream Linux source code, official documentation, architecture specifications, mailing lists, and relevant patches to resolve technical uncertainty and blockers. Verify external information against the pinned reference revision.
- Implementation difficulty is not a stopping condition. Even when a subsystem is exceptionally complex, unfamiliar, or time-consuming, persist through the difficulty. Decompose the problem, research, experiment, implement, debug, and iterate until it is resolved. Do not abandon, defer, simplify, or narrow required functionality merely because it is difficult.
- Avoid repetitive reasoning and tool-call anticipation loops. Once sufficient evidence supports an actionable decision, execute the corresponding tool call immediately. If an approach repeatedly fails, investigate alternatives rather than repeating the same reasoning.
- Functional subsystem behavior and its corresponding observable output, including boot logs, must be implemented together as coherent engineering units.
- Preserve upstream logging semantics, message contents, ordering, formatting, severity, conditional emission, and failure-path behavior. Logging compatibility remains mandatory.
- Do not implement announcement-only models as substitutes for actual subsystem initialization or operation. Initialization messages must reflect genuine subsystem state and behavior.
- Derive implementation order from the pinned upstream source and actual subsystem dependencies, not merely the order of messages in the golden boot log.
- Each work unit must integrate functional implementation, corresponding logging, error handling, and applicable differential verification. Do not systematically postpone logging or functional behavior to a separate future pass.
- Explicitly distinguish functional implementation, partial behavioral models, announcement-only models, and verified subsystem integration.

## Acceptance
A completion claim requires a complete baseline coverage inventory, implemented Rust kernel logic, audited exceptions, reproducible builds, passing applicable unchanged tests and differential checks, documented ABI compatibility, no known unresolved behavioral mismatches, and explicit reporting of any untested hardware/configuration or remaining uncertainty. Any unimplemented baseline functionality or known mismatch prevents a full completion claim. Do not substitute a smaller target for the original mission.
