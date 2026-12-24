# Re-derive the result from the staged change

Read the actual patch including deletions, test edits and callers outside the
diff. Set aside the implementation rationale. Predict outcomes from the pin
again, working backwards from an external consumer and forwards from the
producer. Locate the first state that could violate either prediction.

Ask which wrong implementation still passes every assertion. Challenge an
implicit default, lost distinction, skipped branch, successful no-op, extra
copy, hard bound or unobserved side effect. Trace alternate configurations,
teardown and indirect users. Try to falsify the strongest remaining claim.
Check new abstractions against an actual ownership or integration need.

Separate regression from pre-existing behavior using the same input on the
base. Distinguish Linux divergence, Rust unsoundness, model limits, evidence
gaps and hypotheses. Prioritize impact and the earliest broken prerequisite.
For each finding retain trigger, sites, prediction, observation, consumer,
reproducer and disposition. Search sibling implementations for the same
faulty assumption. Re-test the repair and any invalidated consumers. Repeat
until discrepancies are resolved or explicitly bounded with a next experiment.
