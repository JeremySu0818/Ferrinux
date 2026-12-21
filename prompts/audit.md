# Independent audit

Follow the bounded resumption protocol in AGENTS.md and PLAN.md.
Review the last five commits and their affected consumers against
the pinned Linux source. Treat recorded claims as hypotheses.

Trace real callers, state changes, ownership, error paths, ordering
and logging. Check whether tests derive expectations independently.
Distinguish host models, differential results and runtime integration.

Report findings in severity order with file and symbol references,
the upstream contract, reproduction evidence and remaining uncertainty.
Identify dependencies that need reopening. Keep this review read-only.
