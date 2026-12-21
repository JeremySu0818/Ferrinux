# Resume prompt

Resume the complete Ferrinux Linux-to-Rust mission autonomously as a single
agent. Read AGENTS.md, PROGRESS.md and PLAN.md, verify the pin and working
tree, and follow bounded lookup. Start with the active dependency. Check
actual callers and run `python3 tools/tests/dependencies.py` with each changed ID.
Revisit every affected consumer, including closed ones. Work across cycles
as needed and verify all directions before closure. Preserve the full scope,
record evidence, update the register and current state, and commit locally.
Continue immediately beyond each test, commit and milestone without yielding
for routine decisions or progress reports. Observe the stop conditions in
AGENTS.md. Do not push or deploy.
