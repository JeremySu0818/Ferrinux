# Verification and acceptance

Record implementation depth separately from evidence and runtime reachability.
Use these terms for the exact symbol, path and configuration under test.

| Claim | Required evidence |
|---|---|
| inventory | Pinned path, symbol, configuration, Rust mapping, gaps and untested matrix cells |
| impl | Reviewed Rust path and commit, state changes, errors and downstream owner |
| build | Exact toolchains, configuration, command, build record, artifact hashes |
| test | Test inputs, expected contract, command, seed if applicable, exit status and raw log |
| diff-pass | Equivalent inputs, environment and observation points for pinned reference and Rust, results and allowed variation |
| unverified | Missing evidence or unavailable hardware, explicitly identified |

An announcement or computation solely for a message is unimplemented.
A partial model names the approximations. A functional operation requires
real allocation, registration, lifetime, state and failure transitions as
applicable. Runtime integration additionally requires a reachable caller,
consumer and independent state checks in the running kernel. A boot log
cannot establish these. Maps and historical classifications are leads.

## Independent observations

Use identical operation sequences, normal inputs, a distinguishing variation,
failure, retry and eventual progress where applicable. Trace behavior-changing
constants to Linux, ABI or configuration. Keep fixture assertions in tests.

- Internal observations follow live objects through allocation source, size,
  alignment, offsets, page backing, address translation, mapping, ownership,
  synchronization, rollback, release and reuse. Preserve identity, aliasing,
  address relationships and lifetime even when absolute addresses vary.
- External observations cover consumer results, ABI, errors, effects, ordering,
  timing constraints and required logs. Neither comparison substitutes for the
  other. Keep unobserved or deferred requirements open. Report discrepancies.
  Never adjust expectations to fit observed output.

For cross-subsystem claims, drive the producer through the consumer on the
same live objects. A separate replay cannot prove the connection. For deferred
release, hold a reader across enqueue, observe the blocked wait and retry,
then check which objects remain after a nested enqueue. Use pinned code for
the decisive reference transition. If omitting a required branch leaves the
observations unchanged, add a distinguishing case or keep the gate open.

## Per change

1. Trace pinned callers, data layouts, configuration, synchronization and
   cleanup. Reproduce the mismatch. Derive independent expectations from
   upstream, including negative cases and exact errors. Preserve original
   upstream tests. Document any correction to local tests.
2. Run `cargo test --workspace --locked` in rust/ through the
   [workspace gate](context.md) for staged Rust changes. The gate checks
   exit status, a nonzero passing test count and original log against HEAD,
   pin and staged rust, tools and tests. Keep those inputs free of unstaged
   and untracked changes. A new run invalidates the previous receipt.
   In rust/ also run `cargo fmt --check -p NAME`
   and `cargo clippy --locked -p NAME --all-targets` for each touched crate.
   Require clean touched crates. For existing payload lint debt compare
   actual diagnostics with the pre-change baseline and allow no regressions.
3. For payload changes run from the project root with a unique label.

```sh
cargo run --locked -p xtask -- build --milestone "$label" --record "build-record-$label.json"
cargo run --locked -p xtask -- verify dist/ferrinux-mb1-x86_64.bin
bash tools/tests/run_matrix.sh "$label"
```

   Keep the image immutable throughout the matrix. Require all 20 checks,
   preserve attempts and raw logs, and investigate every mismatch. Only the
   harness's bounded PIT calibration retry applies. Report retries and
   unsupported fallback separately. Preserve byte-exact regression windows.
   A window measures only its specified output.
4. Use unchanged KUnit, kselftest, external suites, ABI and boot comparisons,
   fault injection, concurrency, ordering, stress and fuzz tests as applicable.
   Match VM, disk, config, binaries, seed and inputs. Compare permitted outcome
   sets and invariants for nondeterminism. Measure timing and resources
   separately. Retain failures and reproducible cases without normalizing
   meaningful differences. Document applicability and every untested target.
5. Apply [dependency closure](../../PLAN.md) before committing. Review
   the affected ID list against actual callers, including previously closed
   rows. Each outstanding row needs an actionable check or named blocker.
   Closure evidence must identify the tested revisions, configuration,
   consumers, commands, results and remaining uncertainty.
6. Update maps/upstream-map.toml, the relevant inventory and status-map.json,
   evidence under docs/evidence/ and current state. Run
   `python3 tools/tests/check_docs.py` from the root. Preserve previous records.

## Additional checks by risk

Apply every relevant row. Tie each choice to a specific operation, predicted
difference and observed result. Document unsupported environments, alternative
evidence and the remaining gap. A delivered page or green suite alone cannot
establish coverage.

| Trigger | Probe and observation |
|---|---|
| Arithmetic, assertions, cfg or optimization-sensitive effects | Run affected crates with `cargo test --release --locked -p NAME`. Compare boundary results and state across profiles and relevant configurations. |
| Unsafe, layout or address stability | Run reachable host paths under Miri, compile-fail misuse and valid controls. Check actual target layout and caller lifetimes separately. |
| Ownership, partial effects or fallible transfer | Inject failure around publication. Observe rollback, identity, retry, teardown and reuse. |
| Shared state, callbacks or device activity | Force adverse schedules and pressure. Check permitted orders, restoration, eventual progress and hardware effects. |
| Interface or configuration | Vary representation, permissions, feature selection and error precedence through a real consumer. |
| Oracle or runner changes | Feed a known divergence, missing case and failed process. Verify rejection and retention of diagnostics. |

## Full acceptance

Requires complete baseline coverage and Rust kernel logic, audited exceptions,
reproducible builds, passing applicable unchanged and differential suites,
documented ABI compatibility, no unresolved mismatches and explicit residual
uncertainty including untested hardware and configurations. Any unimplemented
functionality precludes completion. Finite tests cannot prove universal parity.
