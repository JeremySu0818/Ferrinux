# Resuming a migration

On a fresh checkout enable the tracked hook with
`git config --local core.hooksPath .githooks` if no hook is configured.
Preserve existing hooks by chaining the check. Run
`python3 tools/tests/context.py --check` on the staged change as well.
The check records which IDs were printed at this HEAD and pin in the
local Git directory. It cannot verify attention or semantic equivalence.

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

Read the staged diff against the original gate. Run the
[verification procedure](verification.md) and impact check. Keep long
notes out of the register. Preserve the gate text and existing inputs.
Refresh PROGRESS.md with one ID, its working context command, nearest
evidence, remaining mismatch and next test. After compaction repeat the
source read even at the same HEAD. Keep the current ID until completion
or a documented dependency forces a switch. In that case include
`Blocked OLD_ID on NEW_ID <specific missing input and return condition>`
on its own line. Reopen affected consumers.

A host-only callback, fixed store, injected event, audit, design document
or passing boot can establish a partial result. Leave the row open if any
required behavior is deferred. For example, test descriptor expansion
past the initial table under a higher limit, then test the actual limit.
Two Rust stores returning the same premature error cannot prove parity.

## Closure review

Commit implementation and tests first. Reload every closing ID, including
cycle members. Run the applicable differential test or suite directly from
the project root on a clean implementation and tooling tree.

```sh
python3 tools/tests/context.py --verify ID docs/evidence/UNIT/RUN.log -- PROGRAM ARGUMENTS
```

Use a fresh path for each attempt. Keep the full output. Never filter a
command through a pipeline that hides its status. The runner captures both
streams, records the exit status and prints four proof fields on success.
A failed run invalidates the previous success for that ID. Read the log.
Verify the intended test ran and compare both observations with the
prediction. A passing process alone proves neither coverage nor parity.
For multiple commands use a checked suite that propagates every failure.
Stage the unchanged raw log, the register and
fresh proof together. For each closing ID add the following section to its
evidence file. Replace angle brackets with observed values. Keep each field
on its own line. Attach raw logs, including errors and retries. Use
`Gaps none` only when every original requirement is demonstrated.

```text
## Acceptance <id>
Reference <full Linux commit>
Revision <full tested Ferrinux HEAD>
Configuration <architecture, config, fixture>
Upstream <path, symbol and observed behavior>
Consumer <production caller, implementation and observed state>
Counterexample <input, predicted difference and both observations with log locations>
Failure <negative case, cleanup and retry outcome>
Command <exact reproducer>
Result <comparison to Linux and coverage of each original requirement>
Log docs/evidence/<unit>/<raw log>
Gaps none
```

The hook checks structure. Review the actual log and call graph independently.
Never amend an expectation to fit current output. Report disagreements and
retain the open obligation.
