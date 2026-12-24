# Reconstruct a contract

Start at a real consumer. Follow the selected configuration through wrappers,
macros, indirect dispatch and architecture overrides. Trace back from release,
observable effects and error exits to identify the state producers. Locate the
corresponding Rust operations. Resolve conflicting comments with the pin and
a controlled comparison. Keep unresolved interpretations explicit.

For each decisive branch derive input domain, preconditions, owner before and
after, publication point, permitted observers and last valid use. Include
implicit effects of helpers, integer promotions, units, alignment, byte order,
padding, ordering constraints, log conditions and error precedence. Separate
build-time selection from runtime detection. Check disabled paths and callers
that consume short results, stale handles or deferred completion.

Identify information lost in translation. Can two upstream states collapse to
one Rust value yet require different next transitions? Trace both to the first
consumer that can tell. Account for artificial bounds and omitted producers.
