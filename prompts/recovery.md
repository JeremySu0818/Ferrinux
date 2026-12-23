# Recovery after audit

The read-only audit is complete. This instruction authorizes local repairs,
tests, documentation and commits, followed by autonomous continuation of
the full Ferrinux rewrite. Use the preceding audit report in this session.
Follow AGENTS.md, PLAN.md and the documented verification rules.

## Restore current context

Read AGENTS.md, PROGRESS.md and PLAN.md. Perform the bounded startup
checks. Run `python3 tools/tests/context.py` from the root and read the
whole output in this conversation. Repeat after compaction, on each new
ID and whenever HEAD changes. Follow docs/engineering/context.md for
additional IDs, handoffs and verification. Keep the hook enabled.

## Revalidate the diagnosis

Compare the report's HEAD, reference pin, configuration and local edits
with the current tree. Recheck changed paths and preserve unrelated work.
If the report is incomplete or unavailable, reconstruct the relevant
findings from Git, pinned source and evidence before editing.

Track each finding by its audit ID. Distinguish confirmed, already fixed,
disproved and unresolved findings with supporting evidence. Reproduce
confirmed defects before repair where possible. Explain any gap in
reproduction. Never implement a proposed fix solely because it appeared
in the report.

Before editing, name the decisive pinned branch, the Rust implementation
and its live consumer. Predict the internal state and external outcome
for a distinguishing input. Keep the original obligation intact.

## Repair and close dependencies

1. Address the highest-impact confirmed problem at its earliest faulty
   prerequisite. Pause unrelated expansion while repairing affected paths.
   Preserve valid implementations and existing regression gates.
2. Trace affected callers in both trees. Add missing edges to the dependency
   register, preview with `python3 tools/tests/dependencies.py ID`, then use
   `python3 tools/tests/dependencies.py --reopen ID` for changed inputs.
   Check previously closed consumers. Work on either side of a cycle when
   necessary to implement or exercise the prerequisite.
3. Add independent regression checks. Repair state transitions, failure
   unwind, ownership, ordering and corresponding logs together. Replace
   obsolete approximations when real producers pass their original gates.
   Correct a local test expectation only with pinned evidence. Implement
   the operation in the production path. Remove reliance on fixture values
   without weakening tests. Justify new layers and behavioral constants.
4. Reverify direct and indirect consumers under equivalent conditions.
   Vary inputs and exercise failure and retry. Compare internal memory
   paths and ownership separately from visible effects, errors and logs.
   Repeat impact analysis until every affected edge is accounted for.
   Close cycles together only after verification in every direction.
   Keep blocked work open with the blocker, attempted alternatives and
   next feasible action. Continue independent work while tests run.
5. Record each finding's disposition, affected units, verification results
   and remaining uncertainty in focused evidence. Update mappings and the
   register. Keep PROGRESS limited to current state and the next action.
   Refresh the handoff ranges. Run `python3 tools/tests/check_docs.py`.
   Stage explicit paths, inspect the diff and run
   `python3 tools/tests/context.py --review` followed by
   `python3 tools/tests/context.py --check`. Repeat after restaging.
   Commit verified implementation and tests locally before closure.
6. Reload the committed revision. Follow the `--verify` procedure in
   docs/engineering/context.md for each closing ID. Read the raw results
   from both implementations. Keep any unverified requirement open.
   Stage the fresh proof, log and register together. Review and check
   again before committing. A repaired finding may leave its wider
   obligation open.

## Continue the original mission

Continue with the active obligation. If blocked, switch only to an
unresolved prerequisite recorded in the dependency graph. Document the
missing input and return condition in the required handoff format.
After closure select the next dependency-ready task under PLAN.md.
Revisit blockers as inputs change.
Continue autonomously through intermediate milestones without pausing for
routine approval or a summary. Observe the stop conditions in AGENTS.md.
Do not change harness settings, push or deploy.
