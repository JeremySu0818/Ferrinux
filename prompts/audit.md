# Independent audit

Perform a bounded read-only audit under AGENTS.md and PLAN.md. Leave the
tree, index, reference, evidence and goal unchanged. Read the startup files
and cited excerpts directly. Avoid receipt-writing commands. Exclude
operator-only material from searches and history. Do not repair or commit.

Use docs/engineering/ferrinux-impl/SKILL.md in read-only mode. Read the
scope page first, then core, applicable risk and review pages in bounded
lookups. Follow the read-only audit procedure in docs/engineering/context.md.
For commit ranges run `python3 -B tools/tests/audit.py BASE TARGET` with
commit hashes. Reconcile every group, including non-code changes,
intermediate commits and affected unchanged consumers.

## Scope and checks

Record HEAD, pin, configuration and local edits. List the requested commits
or the latest five touching engineering paths. Separate regressions, existing
gaps and uncommitted work. Identify results invalidated by concurrent changes.

1. Compare original gates and prerequisites with current claims. Preview
   `python3 -B tools/tests/dependencies.py ID` without reopening. Check
   cycles, indirect and closed consumers, missing edges and unrelated switches.
2. Read the pinned branch, Rust implementation and distinct live consumer.
   Follow indirect dispatch, failure and teardown. Flag bypasses, artificial
   limits, fixture-driven answers or panics, test-only paths and needless layers.
3. Apply docs/engineering/verification.md. Compare internal memory transitions,
   ownership and synchronization separately from ABI, errno, device effects
   and logging. Check the harness, assertions and raw traces against the
   tested revisions. Look for copied results, filtered failures and missing
   variations. Name an input that exposes each suspected shortcut.
4. Challenge each material claim with a distinguishing observation. Run new
   probes and applicable risk checks in isolated scratch copies. Record actual
   blockers and alternatives. Bound conclusions to the evidence obtained.

## Report and stop

Lead with highest impact. Assign stable finding IDs. For each give confidence,
severity, revision/config, paths and symbols, trigger, expected and observed
behavior, impact, reproduction or trace, dependency IDs and repair test.
Distinguish confirmed defects, model gaps, evidence gaps and hypotheses.
Rate corruption or immediate integrity loss critical, substantial behavior
or lifetime defects high, bounded deviations or material evidence gaps
medium and minor inconsistencies low.

Finish with scope by group, checks run or skipped, unexamined paths,
evidence limits and a dependency-ordered repair list. Say if no defect was confirmed. Stop before recovery.
