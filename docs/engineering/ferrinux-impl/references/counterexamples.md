# Design a discriminating experiment

Name a plausible wrong implementation that passes today's tests. Choose the
smallest input and initial state where it and the pin predict different paths.
Record both predictions before executing. Keep a neighboring control. Check
that the fixture reaches the branch using an independent observation.

- Split the domain at actual predicates, unit conversions and representational
  limits. Try either side, exact boundaries, empty and noncanonical inputs.
  Combine two failing predicates to expose validation order.
- For identity or order give objects distinct payloads, permute insertion and
  reuse an identifier after teardown. Compare identities and sequence.
- For stateful paths vary history while holding the final request fixed.
  Interleave completion, rejection, interruption, close and retry. Cross a
  resource boundary during a transition. Vary namespace, CPU or device.
- For configuration or ABI vary width, endianness, feature combinations and
  observable bytes. Derive a relation such as split versus whole transfer
  only where Linux guarantees it.

Minimize while preserving reachability and divergence. If a deliberate local
mutation in a disposable copy survives, identify the missing observation.
