# Challenge the strongest claim

Use the [scope map](scope.md). Set aside the implementation rationale.
Predict the contract independently from upstream and an unchanged consumer.
For each distinct claim construct a plausible wrong implementation that
would pass the existing checks. Find the first distinguishing observation.
Look for a lost distinction, a skipped effect, unnecessary restriction,
implicit default, or an alternate path that bypasses the intended operation.

Compose operations across boundaries. Change one earlier decision while
holding the final request fixed. Vary order, identity, context and lifecycle
phase. Work backwards from each early exit and forwards into the next user.
An individually correct helper can violate its caller's preconditions.
Check that new abstractions protect a real invariant and the old paths
still honor it.

Try to disprove findings too. Confirm reachability, test an adjacent control
and compare base, introduction and target before assigning blame. A line
present at the base can become wrong when a new caller changes its domain.
Separate Linux divergence, language safety, model limits and evidence gaps.

Before saying no defect was found, identify the strongest surviving alternative,
what was actually ruled out, and where evidence ends. Report observations,
source deductions and hypotheses separately. For recovery retain each
trigger and disposition, search siblings and retest affected consumers.
