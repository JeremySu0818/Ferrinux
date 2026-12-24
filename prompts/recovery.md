# Recovery after audit

Use the preceding report to repair confirmed findings locally, verify and
commit, then continue the full rewrite autonomously unless the operator
limits scope. Work alone. Do not change harness settings, push or deploy.

Run `python3 tools/tests/context.py` and read its entire output here.
Repeat after compaction, on each new ID and whenever HEAD changes.
Follow AGENTS.md, PLAN.md and docs/engineering/context.md throughout.
Read the delivered ferrinux-impl skill. Run `python3 tools/tests/context.py --skills`
before edits and after staging, adding risks from the findings and callers.
Use the workspace gate for Rust. Re-derive the contract during staged review.

1. Recheck the reviewed HEAD, pin, config and local edits. Preserve unrelated
   work. Reconstruct missing findings from source, history and evidence.
   Track each audit ID as confirmed, fixed, disproved or unresolved. Reproduce
   defects before repair or explain the gap. Verify proposed fixes independently.
2. Prioritize the highest-impact defect at its earliest faulty prerequisite.
   Pause unrelated expansion. Trace both call graphs, record missing edges
   and apply PLAN.md impact and reopening rules, including closed consumers.
3. Add independent regression checks. Repair real operations, unwind and logs
   together. Keep original gates. Correct tests only with pinned evidence.
   Recheck internal paths and external behavior through all affected consumers.
4. Record each disposition, verification and uncertainty. Follow the workflow
   for handoff, staged review and local commits. A repaired finding may leave
   its wider obligation open. Verify each closing ID at the committed revision.
   Keep blockers, alternatives and next actions explicit.

Continue the active obligation under the dependency and stop rules. Revisit
blockers when inputs change. Do not pause for routine approval or status.
