---
name: ferrinux-impl
description: Implement, audit or repair Ferrinux kernel paths against pinned Linux. Use for each migration unit, caller change, regression and closure review.
---

# One agent, two passes

Use [the workflow](../context.md). The context tool supplies this skill even
without a skill manager. Read every emitted page. After startup run
`python3 tools/tests/context.py --skills` before editing. Append applicable
names below for risks visible through callers, configuration or planned edits.
Repeat as scope grows and after staging. Treat automatic matches as a floor.

- Storage, layout, raw access or safe API contracts → [rust-soundness](references/rust-soundness.md)
- Shared state, asynchronous effects or device interaction → [concurrency](references/concurrency.md)
- Fallible work, resource transfer or partial results → [failure-recovery](references/failure-recovery.md)

1. Establish the [whole review scope](references/scope.md) from the task,
   patch and affected consumers. Reconstruct [semantics](references/linux-semantics.md) and derive a
   [counterexample](references/counterexamples.md) before coding. Predict the
   first divergent transition and a downstream observation. Reproduce safely.
2. Change the earliest responsible operation and test through a real consumer.
   Keep the counterexample as a regression. Follow dependency reopening rules.
3. Stage explicit paths. Repeat `--skills`. For Rust changes run `--exercise`
   as in the workflow and stage the inspected log. Run `--review`. Reconstruct
   independently with [adversarial review](references/adversarial-review.md)
   and [verification](references/verification.md). Repair, restage and repeat
   for new discrepancies. Keep the original gates and inspect the final diff.

For read-only audits start with [scope](references/scope.md). For ranges run
`python3 -B tools/tests/audit.py BASE TARGET` with commit hashes. Inspect each
group with `--list GROUP`. Read core, applicable risk and review pages directly
in groups of up to three. Follow the [audit procedure](../context.md#read-only-audit).
Preserve the tree, receipts and audit stop point.
For recovery revalidate each finding at the live revision before changing it.
