# Resuming a migration

On a fresh checkout enable the tracked hook with
`git config --local core.hooksPath .githooks` if no hook is configured.
Preserve existing hooks by chaining the check. Run
`python3 tools/tests/context.py --check` on the staged change as well.
The check records which IDs were printed at this HEAD and pin in the
local Git directory. It cannot verify attention or semantic equivalence.

## Before editing

1. Use the exact command in PROGRESS.md. The arguments select the
   obligation, pinned Linux excerpt, committed Rust excerpt and regression
   test. Select new ranges by symbol for a new unit. If the output was cut
   off, reread the missing sections before proceeding. Compare HEAD with
   staged and unstaged edits. Inspect the active evidence and raw results.
2. Trace the real caller, consumer, configuration and failure cleanup in
   both trees. Report file and symbol references, expected observable
   behavior, current mismatch, who owns resources after failure and the
   test that could disprove the proposed fix. For an uncertain expectation
   run the pinned reference. Keep the mismatch open until resolved.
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
or a documented dependency forces a switch. Reopen affected consumers.

A host-only callback, fixed store, injected event, audit, design document
or passing boot can establish a partial result. Leave the row open if any
required behavior is deferred. For example, test descriptor expansion
past the initial table under a higher limit, then test the actual limit.
Two Rust stores returning the same premature error cannot prove parity.

## Closure review

Commit implementation and tests first. Reload every closing ID, including
cycle members. Verify the exact committed revision. Stage the register and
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
Failure <negative case, cleanup and retry outcome>
Command <exact reproducer>
Result <comparison to Linux and coverage of each original requirement>
Log docs/evidence/<unit>/<raw log>
Gaps none
```

The hook checks structure. Review the actual log and call graph independently.
Never amend an expectation to fit current output. Report disagreements and
retain the open obligation.
