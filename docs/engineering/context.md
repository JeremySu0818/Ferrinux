# Migration workflow

Keep existing Git hooks and chain the tracked check. With no configured hook,
run `git config --local core.hooksPath .githooks` on a fresh checkout.

## Each unit

1. Use the [startup command](../../AGENTS.md) once. It selects the committed
   PROGRESS.md ranges. For additional IDs use its explicit form with ranges
   found by symbol. Read any missing output, live edits and raw evidence.
   After interruption compare HEAD, index, worktree and receipts. Distinguish
   the tested snapshot from later edits and the last verified commit.
   Git cannot detect compaction. Reload even at unchanged HEAD.
   The [implementation skill](ferrinux-impl/SKILL.md) and two core pages
   arrive with the excerpts. Before editing run the command below. Add
   applicable names for indirect or planned risks. Read all emitted pages.
   Repeat after scope changes, staging and each context reload.

   `python3 tools/tests/context.py --skills`

   Routing scans excerpts and patch lines outside Markdown, dist and evidence.
   Inventory includes all engineering paths. Add `concurrency`,
   `rust-soundness` or `failure-recovery` after --skills as needed. Explicit
   names refresh pages. The hook checks delivery. Only actual observations
   support claims. For read-only audits use the skill pages directly.
2. Read the decisive branch, failure cleanup and real callers in both trees,
   including indirect dispatch. Before editing, report symbols, current owner,
   mismatch and one distinguishing input. Predict both outcomes, reproduce
   the failure and retain evidence. Run the pin for uncertain expectations.
3. Repair the earliest faulty production operation with a regression test.
   Justify added layers by ownership or integration needs. Follow
   [verification](verification.md) and [dependency closure](../../PLAN.md).
4. Keep PROGRESS.md to one active ID, a valid context command, evidence,
   remaining mismatch and next test. Switch before closure only to a registered
   unresolved prerequisite, direct or transitive. Record missing edges with
   caller evidence and include this line in the handoff.

   `Blocked OLD_ID on NEW_ID <missing input and return condition>`

5. Stage explicit inputs. Recheck risks with --skills. For Rust changes run
   the workspace gate below once per tested source snapshot. Use a unique log.
   Inspect and stage the log. Retain failed attempts. Complete all other gates.

   `python3 tools/tests/context.py --exercise docs/evidence/UNIT/RUN.log.gz`

6. Inspect the full staged diff excluding operator files. Run --review for
   the independent pass by the same agent. Read all three review pages. Challenge
   conclusions against the gate and raw evidence before --check. Repeat after
   each staging change. Review binds staged object IDs and modes. Commit
   implementation and tests before any closure commit.

```sh
python3 tools/tests/context.py --review
python3 tools/tests/context.py --check
```

## Read-only audit

Read the [scope map](ferrinux-impl/references/scope.md) before selecting risks.
Use `python3 -B tools/tests/audit.py BASE TARGET` for a commit range.
Supply hashes and repeat with `--list GROUP` per group. Each line shows
a path and its touching commits. History-only paths vanished from the net diff.
Check intermediate patches and endpoint behavior. Review local edits separately.
Use the full staged scope from --review during implementation. Apply the same
method to non-code changes and newly affected dependencies.

Keep audit writes in scratch. For independent copies append `--scratch rust`
or list other needed top-level engineering inputs present at both revisions.
The tool exports archives under /tmp without running their code. Check export
completeness and build assumptions. Inspect commands before running them.
Keep inputs identical, logs separate and build outputs disposable. Add probes
only in scratch. For example, from the exported Rust workspace use
`cargo test --release --locked -p NAME` for profile-dependent behavior and
`cargo +nightly miri test --locked -p NAME --test TEST` for applicable host
paths. Apply [verification](verification.md) across all applicable dimensions.
Leave receipts, working trees, register and operator files untouched.

## Closure review

Reload each closing ID at the tested HEAD, including cycle members. From
the root with clean reference, implementation and tooling trees run a
committed executable under tools/ or tests/ directly.

```sh
python3 tools/tests/context.py --verify ID docs/evidence/UNIT/RUN.log -- tools/PATH/TO/HARNESS ARGUMENTS
```

The harness receives `FERRINUX_ID`, `FERRINUX_REFERENCE` and `FERRINUX_REVISION`.
Run both implementations independently, reuse applicable oracles and propagate
failures. Write separate fresh JSON lines to `FERRINUX_LINUX_OBSERVATIONS` and
`FERRINUX_RUST_OBSERVATIONS`. Each object has exactly three keys.

- `input` identifies the scenario, config and seed. Match sets without duplicates.
- `internal` includes state and a nonempty ordered `path` of measured event
  objects, including failed transitions.
- `external` is a nonempty object of consumer observations.

Require two distinguishable outcomes. Types and array order matter. Inspect
the harness, call graph and log including both streams, exit status and traces.
Failure invalidates prior success. Retain attempts and invariant derivations.
Use the four printed fields in fresh proof. Cite unqualified symbols within
their ranges and a distinct production consumer. Stage proof, log and register
together and repeat steps 5 and 6. Use `Gaps none` only after full demonstration.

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
