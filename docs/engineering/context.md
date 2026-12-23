# Resuming a migration

On a fresh checkout enable the tracked hook with
`git config --local core.hooksPath .githooks` if no hook is configured.
Preserve existing hooks by chaining the check. Run
`python3 tools/tests/context.py --check` on the staged change as well.

## Before editing

1. Run `python3 tools/tests/context.py`. It reads the single committed
   command in PROGRESS.md. For additional IDs use the same explicit form
   with their own ranges. The arguments select the
   obligation, pinned Linux excerpt, committed Rust excerpt and regression
   test. Select new ranges by symbol for a new unit. If the output was cut
   off, reread the missing sections before proceeding. Compare HEAD with
   staged and unstaged edits. Inspect the active evidence and raw results.
2. Trace the real caller, consumer, configuration and failure cleanup in
   both trees. Report file and symbol references, expected observable
   behavior, current mismatch, who owns resources after failure and the
   test that could disprove the proposed fix. For an uncertain expectation
   run the pinned reference. Read the branch body and cleanup, since
   search hits only locate them. Before changing code give one concrete
   prediction for each path under identical inputs. Select an input for
   which the current shortcut and the Linux behavior disagree.
3. Reproduce the failure. Change the existing production path with the
   smallest necessary implementation and regression test. Explain the
   concrete ownership or integration need before adding a layer. Search
   non-test callers. Exercise rollback, retry and eventual progress.

## Before committing or switching units

After staging, read the diff against the original gate and run
`python3 tools/tests/context.py --review`. Repeat after restaging. The
hook binds the review to the staged object IDs and modes for Rust or
register changes. Git cannot observe conversation compaction. Run the
[verification procedure](verification.md) and impact check. Keep long
notes out of the register. Preserve the gate text and existing inputs.
Refresh PROGRESS.md with one ID, its working context command, nearest
evidence, remaining mismatch and next test. After compaction repeat the
source read even at the same HEAD. Keep the current ID until completion
or a documented dependency forces a switch. In that case include
`Blocked OLD_ID on NEW_ID <specific missing input and return condition>`
on its own line. The new ID must be an unresolved direct or transitive
prerequisite. Record missing dependencies in the register with their
caller evidence before switching. Reopen affected consumers.

## Independent observations

Implement the real operation in production Rust. Derive decisions from live
state and input. Never add a branch for a task ID, test identity or expected
answer. Cite the implementation and a distinct live consumer separately.
Use unqualified symbol names present in the cited ranges. Trace indirect
calls through registration and dispatch. Evidence alone cannot implement
missing behavior. For existing code, inspect that path before adding code.

Use the same configuration, operation sequence and inputs on both sides.
Select a normal case and a variation that exposes the shortcut. Include
a failure and retry when applicable. Trace every behavior-changing literal
to the upstream source, ABI or configuration. Put fixture assertions in
tests. Preserve existing regression gates until real producers replace them.

- **Internal** follows the production caller through allocator choice,
  size, alignment, offsets, backing pages, mapping, ownership transitions,
  synchronization, rollback, final release and reuse where applicable.
  Capture ordered events and state from live objects. A host simulation
  cannot establish runtime reachability or memory ownership.
- **External** covers the consumer-visible result, errors, side effects,
  ordering, timing constraints and required logs. Equal output cannot
  discharge an internal mismatch. Equal state cannot waive an ABI change.

For nondeterminism keep raw observations and compare the pinned invariants
or permitted outcome sets. Preserve address relationships, identity, aliasing
and lifetime even if absolute addresses vary. Never normalize a mismatch.
Keep any unobserved or deferred requirement open.

## Closure review

Commit implementation and tests first. Reload every closing ID, including
cycle members. Run the applicable differential test or suite directly from
the project root on a clean implementation and tooling tree.

```sh
python3 tools/tests/context.py --verify ID docs/evidence/UNIT/RUN.log -- tools/PATH/TO/HARNESS ARGUMENTS
```

Run a committed executable under `tools/` or `tests/` directly. It receives
`FERRINUX_ID`, `FERRINUX_REFERENCE` and `FERRINUX_REVISION`. The harness
must run the pinned reference and the Rust implementation independently.
Use existing oracles where applicable and propagate all failures.
Write each side's observations to its own fresh file named by
`FERRINUX_LINUX_OBSERVATIONS` and `FERRINUX_RUST_OBSERVATIONS`.
Each line is a JSON object with exactly three keys.

- `input` identifies the full scenario, including configuration and seed.
- `internal` is a nonempty object with an ordered `path` array of measured
  event objects and the corresponding state. Include failed transitions.
- `external` is a nonempty object of observations at the consumer boundary.

The runner checks equal input sets, rejects duplicate cases and requires
at least two distinguishable outcomes. JSON object order is immaterial.
Array order and value types matter. The runner saves stdout, stderr, exit
status and both files in a fresh log and prints four proof fields on success.
Retain any additional raw traces and the derivation of compared invariants.
A failed run invalidates the previous success for that ID. Read the log.
Stage the raw log, register and fresh proof together. In each proof use
one line per field. Keep errors and retries. Only use `Gaps none` after
demonstrating every original requirement.

```text
## Acceptance <id>
Reference <full Linux commit>
Revision <full tested Ferrinux HEAD>
Configuration <architecture, config, fixture>
Upstream <path:start-end> <symbol> <observed behavior>
Implementation <rust/path:start-end> <symbol> <internal operation and owner>
Consumer <rust/path:start-end> <symbol> <production call chain and observed state>
Counterexample <input, predicted difference and both observations with log locations>
Failure <negative case, cleanup and retry outcome>
Command <exact reproducer>
Internal <memory path and ownership observations with trace locations>
External <interface behavior and coverage of each original requirement>
Constants <source of each new behavioral constant or none>
Result <comparison against every original requirement>
Log docs/evidence/<unit>/<raw log>
Gaps none
```

Review the actual log, harness and call graph independently. A recorded
path cannot by itself establish that the harness exercised that path.
Never amend an expectation to fit current output. Report disagreements and
retain the open obligation.
