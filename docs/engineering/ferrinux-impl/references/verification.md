# Challenge the evidence

Run the cheapest discriminating test first. Keep the failing base trace,
fixed trace and neighboring control with exact commands, revisions, target,
configuration and seeds. For new functionality demonstrate the missing path.
If reproduction is unavailable, explain why and bound the claim.

Inspect the oracle and fixture. Trace observed values to actual operations on
both sides. Reject copied expected values, shared implementation logic,
filtered failures, unexercised branches and assertions on announcements alone.
Compare ordered state transitions and consumer-visible effects independently.
Preserve permitted nondeterminism. A source prediction tested only on Rust
supports a regression claim. Differential claims require both executions.

Check exit statuses, case identities, counts, skipped cases, completion
markers, retries and raw streams. Verify that failures propagate through
wrappers. Compare suspicious results to a clean base in isolation. Reuse
evidence only for unchanged inputs and within its original scope. Apply
[all project gates](../../verification.md). Record what remains unobserved,
the affected dependencies and the next decisive test. Close only through
the existing committed-revision proof procedure.
