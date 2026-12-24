# Implementation workflow validation

Base f1cd17f. No kernel, payload, dependency or closure changes.

- `python3 -m unittest discover -s tools/tests -v` passed 19 tests in
  [integration.log](integration.log). Disposable repositories exercise the
  real index, hook, host Cargo and a controlled differential harness. Cases
  include a failed assertion after success, an empty suite, deleted risk,
  stale review, altered evidence, operator isolation and cycle reopening.
- `python3 tools/tests/context.py --exercise docs/evidence/impl-workflow/final.log.gz`
  passed 1762 workspace tests, exit 0. The [final log](final.log.gz) contains
  the tested staged inputs and warnings in unchanged i2c and memblock tests.
  The [first run](workspace.log.gz) preceded review invalidation on reload
  and narrower profile and interface hints. It also passed 1762 tests.
- The skill validator accepted the package. Core pages total 4348 bytes,
  risk pages 1102–1225 each and review pages 2514 combined. Counts exclude
  tool headings, source and startup files. Repeated automatic risk loads
  skip pages already delivered in the current context.

## Evaluating model performance

Tool tests establish routing and rejection behavior. Model recall and speed
remain unmeasured. For an operator evaluation use paired fresh single-agent
sessions with the same local model, settings, time budget, pin and isolated
base. Vary only workflow guidance and tools. Withhold findings, fixes and
later history. Include correct controls and unseen changes from unrelated
subsystems. Keep evaluation material separate from skill inputs.

Score reproducible findings against independently established behavior.
Separate false positives, missed defects and unsupported claims. Replay fixes
on the original triggers and held-out inputs. Measure regressions, elapsed
time, tokens and repeated builds. Report per subsystem and reserve new cases
for the next iteration. Never use evaluation scores as migration evidence.
