# Goal

Start or resume the full Ferrinux rewrite autonomously as one agent.
Run `python3 tools/tests/context.py` and read the entire output here.
It loads AGENTS.md, PROGRESS.md, PLAN.md and the active source.
Repeat after compaction, on each new ID and whenever HEAD changes.

Follow docs/engineering/context.md for each unit. Read the delivered
ferrinux-impl skill and run `python3 tools/tests/context.py --skills` before
editing and after staging. Add risks from callers and planned changes.
Use the workspace gate for Rust and independently challenge the staged diff.
Predict a distinguishing case before editing. Implement the real production
operation. Compare internal memory paths and external behavior independently
against the pin.
Keep partial work open. Never narrow a gate to claim completion.

Commit locally through the enabled hook. Continue after tests, commits
and milestones until an AGENTS.md stop condition applies. Do not push,
publish or deploy.
