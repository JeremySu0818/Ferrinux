# Decide what the review must cover

Start from the requested range or staged patch, even when the active ID,
latest commit or passing suite points elsewhere. Inventory every commit and
changed path, including deletions, moves, mode changes, binary artifacts,
intermediate reversals and unfamiliar files. Group by behavior or contract.
File categories are navigation aids. Follow a change across categories.

For each group state the promise and the first observable consequence if it
breaks. Walk backwards to input producers and selection rules, then forwards
through actual callers, indirect dispatch, alternative implementations and
final observers. Include unchanged neighbors, shared helpers, generated
inputs and closed dependents. Stop at a demonstrated unaffected boundary or
record the open edge. Check both each commit and the combined result for
interactions, incomplete transitions and regressions masked by later fixes.

Use these questions to discover relevant dimensions. Add domain-specific
contracts from the pin, specifications and callers.

- What can change at the boundary? Check valid and invalid inputs, defaults,
  permissions, isolation, ABI and data formats, compatibility, errors, timing,
  ordering, resource limits, side effects and diagnostic output.
- What makes it work internally? Follow identity, representation, arithmetic,
  state, backing storage, synchronization, progress, cleanup and reuse across
  normal, interrupted, degraded and recovery paths.
- Where does it run? Trace architecture, configuration, build, linking,
  packaging, installation, boot, lifecycle and hardware selection. Compare
  enabled and disabled behavior. Check resource cost and scaling where relevant.
- What would hide a defect? Inspect tests, oracles, helpers, build scripts,
  fixture selection, generated records, logs and claims as review targets.
  Check dependency edges, provenance, licensing, exceptions and maintainability.

Reconcile the inventory before reporting. Account for each group with paths
or commits, reviewed contracts, evidence boundaries and remaining gaps.
Group equivalent artifacts only with a shared reason. Preserve unresolved
and unexamined items across compaction. Prioritize by impact within scope.
An untested dimension stays visible even when another dimension passes.
