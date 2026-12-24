# Prove the safe boundary

For every unsafe operation identify the allocation, provenance, extent,
alignment, initialized bytes, valid bit patterns, lifetime and access rights.
Trace the proof back through constructors and callers. Include unwind, Drop,
cancellation, zero length, packed fields and conversion through integers.
Check layout on each claimed target. Keep required work outside debug checks.

Try breaking the proof using only safe calls. Move, swap, clone, replace,
forget or drop a value while a pointer escapes. Examine projections and
public fields, auto traits and generic bounds. Prove address stability from
publication until the last observer leaves. Pinning alone cannot keep freed
storage alive. Audit which references overlap raw writes, including parent
borrows held across callbacks. Interior mutability still needs synchronization.

Express enforceable requirements in types or checked construction. Document
remaining unsafe preconditions and prove each call site. Add compile-fail
tests for forbidden safe use and a valid control. Exercise reachable host
paths under Miri, including teardown. Record unsupported operations and
separately verify device, architecture and concurrency assumptions.
