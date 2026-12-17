# M-B.21c evidence — the RCU callback-slice oracle differential (2026-12-17)

The C-oracle differential for the Rust RCU callback-queuing mirror
(`rust/rcu/`, M-B.21a–21c): the frozen baseline `rcu_segcblist.{c,h}`
(whole files) + the `kernel/rcu/tree.c` enqueue set
(`__call_rcu_common`/`call_rcu_core`/`call_rcu`/`rcutree_enqueue`/
`check_cb_ovld{,_locked}`/`rcu_gp_in_progress`/poll pair/
`rcu_rdp_is_offloaded`/`rcu_async_should_hurry`/
`debug_rcu_head_queue`) + the `rcu_seq_*` arithmetic + layouts,
compiled verbatim on the host (harness `tools/oracle/rcu/` — README
there for the determinism model + grammar) and driven through the SAME
concrete corpus as the Rust mirror interpreter
(`rust/rcu/tests/oracle_dump.rs`). Design:
`docs/design/rcu-callback-slice.md` (the GP-machinery seam + deferred
scope are §3).

## Result

**DIFF-PASS: 5830 dump lines byte-identical, 8 repeats per side, 23
scenarios / 2887 ops** (`oracle-dump.txt.gz` vs `rust-dump.txt.gz`,
sha256 `4fdd4295f96d0483…182e` BOTH sides per `dump-sha256.txt`;
`diff.txt` empty; `corpus.txt` sha256 `ba4bcb0b70e7839d…17e5` is the
exact shared replay; `provenance.json` = the 27 frozen fragments'
anchors/line-ranges/sha256 + the reference-config pins + baseline
`linux-stable-v7.3.9@d88db0afbbce`). Dumps gzip'd (1.8 MB raw — the
5×600-op fuzz K-lines); decompress to verify the hashes.

Records: `O` (op idx, op letter, n_cbs, seglens 0–3, enabled, the
four tail bounds as chain positions, gp_seq[1..2].norm, return, the
note_gp_changes guard counter, the per-scenario WARN counter) + `K`
(the exact chain order `id:fnid` — enqueue FIFO + entrain placement +
advance/accelerate segment migration + merge concatenation all
visible per op). Scenarios cover: init/FIFO enqueue, NULL-func WARN +
no-enqueue, entrain (direct + empty-list), accelerate-then-advance,
two GP generations, the poll predicates' four completion paths
(incl. the exp-ordered + the ≥2·RCU_SEQ_GP guard-band quirk),
disable-passthrough, the kick GUARD (irqs-off gate; strict-greater
boundary; synthetic fire with counters), the CPU-hotplug merge sweep
(midstream + 32-callback), and 5 seeded 600-op fuzz blocks.

Oracle findings (all MODEL corrections, no mirror defect):
1. `X` on a non-empty list fires TWO warn sites (`disable
   !empty`+`n_cbs`) — the mirror interpreter's single-site model was
   generalized to the per-site-global-ONCE semantics (the C statics
   live across scenarios; the counter resets).
2. A zeroed (never-inited) cblist NULL-derefs tails in the frozen
   `advance` — the corpus fuzz blocks start `N` (the baseline
   per-cpu cblist of an online CPU is always inited).
3. The kick-boundary host test needed the strict-greater fix
   (`qlen+qhi == n_cbs` does NOT fire).

## Payload-untouched (crate-only; no boot sanity per rbtree/llist)

`rcu` is NOT in the payload dependency graph (`cargo tree -p
kernel-x86-64/-boot-x86_64/-decompress-boot` — no edge). Verified
empirically: a clean-HEAD (da714d7) worktree build vs this tree —
setup sha BYTE-IDENTICAL (`7a64e8bc…`), payload/image sizes
BYTE-IDENTICAL (`614568`/`56816`). Cross-build payload-sha drift is
the KNOWN embedded `BUILD_TIMESTAMP` banner
(`kernel-x86-64/src/build_info_gen.rs`, regenerated every build; boot
comparisons normalize it) — record `build-record-mb21c.json`.

## Host battery

- `cargo test -p rcu`: 20/20 (segcblist 12 + call_rcu 7 +
  oracle_dump 1); workspace 445 green; `cargo clippy -p rcu
  --all-targets` 0 warnings; `--target x86_64-unknown-none` check
  clean; C side compiled `-Wall` CLEAN (`gcc-warnings.txt` empty;
  gcc 16.2.1, rustc 1.99.1).
