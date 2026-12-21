# Goal

Start or resume the complete Ferrinux Linux-to-Rust rewrite autonomously
as a single agent. Read AGENTS.md, PROGRESS.md and PLAN.md. Follow the
bounded resumption protocol, verify the pin and working tree, and begin
with the active dependency.

Prioritize foundational correctness. Follow dependency closure through
every affected consumer, including previously closed work. Resolve cycles
iteratively. Verify behavior against pinned Linux, preserve evidence,
update current state and commit coherent units locally.

Continue immediately after tests, commits and subsystem milestones.
Do not yield for routine decisions or progress reports. Pursue full
acceptance under the stop conditions in AGENTS.md. Do not push or deploy.
