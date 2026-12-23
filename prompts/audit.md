# Independent audit

Perform a bounded, read-only audit. Follow AGENTS.md and the bounded
lookup protocol in PLAN.md. Leave the repository, index, reference,
evidence and running goal unchanged. Deliver the report in this session
and stop. Repairs require a separate instruction. Read the committed
handoff and its source excerpts directly. Avoid context.py commands that
write local receipts, run harnesses or update the index. Inspect the
reviewed revision even when the current handoff names a different unit.

## Fix the review scope

Record the reviewed HEAD, pin, configuration and working-tree status.
Use the operator's specified scope or the latest five commits touching
engineering paths. List the selected hashes. Exclude operator-only material
from all searches and history. Distinguish local edits from committed
behavior. If HEAD or relevant files change, state which results need
rechecking. If a reference or tool is unavailable, report the affected
checks and continue independent analysis.

## Trace and challenge the claims

- Start from the pinned implementation and actual configuration. Follow
  callers through success, failure and teardown. Check ABI, errno, ordering,
  ownership, locking, memory ordering, hardware effects and logging as
  applicable. Identify artificial limits and what happens at each boundary.
- Find a reachable Rust caller and inspect its state after the operation.
  Distinguish test-only helpers, partial models, announcements and verified
  runtime integration. Check for bypasses and superseded paths still in use.
- Compare expected results with independent upstream evidence. Check whether
  tests would fail on the suspected defect. Inspect assertions, fixtures,
  failure cases and the precise scope of boot and differential results.
  Run safe reproductions only with isolated scratch outputs. Report checks
  that would require repository changes as unrun.
- Preview affected consumers with `python3 -B tools/tests/dependencies.py ID`.
  Compare the result to the call graph, including indirect and closed
  consumers. Flag missing edges, cycles and stale closure evidence.
  Do not run --reopen, regenerate indexes, edit PROGRESS or commit.

## Challenge each completion claim

- Compare the original gate and prerequisites before the change with the
  resulting register. Check all cycle members. Flag narrowed requirements,
  deferred behavior counted as done and switches to unrelated work.
- Locate the upstream branch, Rust implementation and distinct production
  consumer. Confirm that the cited symbols execute in this configuration.
  Trace indirect dispatch. Identify duplicate implementations, wrappers
  without an integration need, test-only paths and fixture-driven panics.
- Inspect the verification program and raw logs. Check that each side
  independently exercised the same varied inputs at the claimed revisions.
  Look for copied observations, filtered failures and constants derived
  from a fixture. Propose an input that would expose the shortcut.
- Report internal and external findings separately. Compare allocation,
  mapping, layout, ownership, synchronization, failure unwind, release and
  reuse against the pin. Check externally visible state, ABI, errors and
  logs independently. Explain any unmeasured behavior. Matching outputs,
  passing hooks and test counts alone cannot establish equivalence.

## Return a handoff report

Lead with the most consequential findings. Assign stable IDs such as A01.
For each, give severity, confidence, affected revision and configuration,
pinned and Rust paths and symbols, trigger, expected and observed behavior,
impact, reproduction command or source trace, dependency IDs and the check
that would demonstrate a repair. Distinguish confirmed defects from explicit
model gaps, evidence gaps and unresolved hypotheses. Separate pre-existing
issues from regressions.

Rank by consequences. Critical means demonstrated corruption or immediate
loss of integrity. High means a substantial behavioral or lifetime defect.
Medium covers bounded deviations or material verification gaps. Low covers
minor inconsistencies. State uncertainty independently of severity.

Finish with reviewed scope, checks run and skipped, open questions and
a dependency-ordered repair list keyed by finding ID. If no defect is
confirmed, say so and identify remaining blind spots. Do not begin recovery.
