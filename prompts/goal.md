# Goal

Start or resume the full Ferrinux Linux-to-Rust rewrite. Work alone and
continue autonomously under AGENTS.md. Preserve the pin, user changes,
original acceptance conditions and regression gates. Keep commits local.
Do not push, publish or deploy.

## Repeat for each unit

1. **Reload.** Read AGENTS.md, PROGRESS.md and PLAN.md. Follow the bounded
   startup checks. Run `python3 tools/tests/context.py` from the root and
   read its entire output in this conversation. Repeat after compaction,
   on each new ID and whenever HEAD changes, even during recovery. Check
   live edits and raw evidence. Follow docs/engineering/context.md.
2. **Predict before editing.** Read the decisive Linux branch and cleanup
   in the pinned configuration. Trace the Rust production caller and
   implementation. State the original obligation, symbols, current owner,
   mismatch and one input that distinguishes the two. Predict each result.
   Reproduce the mismatch and retain the failing observation.
3. **Implement.** Fix the earliest faulty operation in the real Rust path.
   Derive decisions from live inputs and state. Implement logging with the
   operation. Justify any new layer by a concrete need and name its caller.
   Keep fixture assertions in tests. Never branch on task identity, a test
   name or the expected answer.
4. **Challenge the fix.** Exercise normal, varied and failing inputs on
   both sides. Compare internal allocation, layout, mapping, ownership,
   ordering, rollback, release and reuse separately from external ABI,
   errors, effects and logs. Check retry and progress. Explain each new
   behavioral constant from the pin, ABI or configuration. Verify the
   actual consumer observes the change.
5. **Review and commit.** Follow docs/engineering/verification.md and the
   PLAN.md impact and reopening rules. Keep PROGRESS.md focused on one
   active ID, working source ranges, evidence and next test. Stage explicit
   paths, inspect the diff and run `python3 tools/tests/context.py --review`
   and `python3 tools/tests/context.py --check`. Repeat after restaging.
   Commit small verified units with the hook enabled.
6. **Decide closure separately.** Reload at the committed revision. Use
   the documented `--verify` procedure for every closing ID. Inspect both
   traces, the harness and caller. Stage fresh proof, raw log and register
   together. Review and check again before committing. Close cycles together
   only after every direction passes.

Keep incomplete work open. Never redefine the gate, defer part of it to
claim completion, or substitute a model, audit, test count or boot message
for missing behavior. Switch away from an open ID only to an unresolved
prerequisite with the documented blocker and return condition.

Continue immediately after tests, commits and milestones. Stop only under
the conditions in AGENTS.md.
