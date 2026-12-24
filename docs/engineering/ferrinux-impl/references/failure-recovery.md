# Follow each partial outcome

Walk the operation in order. At every fallible step enumerate already visible
effects, resources still private, irreversible transfers and the cleanup
owner. Include early returns, short I/O, cancellation and asynchronous errors.
Derive from Linux which effects persist and which must unwind. Check the exact
error, caller-visible length, accounting, notifications and log order.

For each effect pair its commit point with every later exit, including
errors propagated by helpers. Derive entry state → effects already visible
→ surviving owner → next legal action. Reconcile with caller assumptions.

Inject failure before the first effect, between successful effects and at the
last handoff. Start with nondefault state. Force cleanup failure where allowed.
Immediately inspect identities, charges, locks, references and pending work.
Retry on the same object, then tear down and reuse its storage. For batches,
partition the original identities into retained, transferred and released
sets at each exit. Check multiplicity and order even if totals agree.

If the pin cannot fail there, identify the extra constraint in Rust. Remove it
at its source or record the model gap and protect ownership while it remains.
Keep failures observable. Verify the next consumer can still make progress.
