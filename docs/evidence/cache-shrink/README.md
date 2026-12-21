# Cache shrink handoff

The interrupted cache-shrink image d0583896… had four recorded boots
(interrupted.txt). It predates the corrections. The replacement
cache-shrink-review image 756a973b… passed 20 checks in eight boots,
no retries. Both dist/build-record-*.json files are retained. See
matrix.log and matrix.tar.gz for raw results. Follow the [gate commands](../../engineering/verification.md)
with label `cache-shrink-review` and crate slub.

At the pinned mm/slub.c lines 3307–3334, 3555–3575, 5753 and 8460–8533,
barn shrink takes the partial sheaf first and both discard paths use
free_slab, which selects RCU by cache flags. The imported work and
existing __slab_free went straight to the final page release. Both new
tests reproduced premature release (before.log.gz). Both paths now use
free_slab_deferred. Direct shrink validates the list and queue capacity
before detaching slabs, and uses stable counting by free slots to avoid a
32 by 64 array of PFNs on the kernel stack.

From rust/ run cargo test --locked -p slub (164 passed including seven
shrink tests, slub.log.gz) and cargo clippy --locked -p slub --all-targets
--no-deps -- -D warnings (clippy.log). From the root run
bash tools/oracle/slub-init/run.sh (oracle.log, 1,670 matching lines
for initialization only). Build and verify logs retain compiler and
linker warnings. No direct C differential for shrink or proof of runtime
dispatch. The callback queue still simulates grace periods. The model
does not establish SMP locking, all-CPU flush, recovery after a failed
barn drain or multiple callback failures. These remain open.

The locked kernel workspace passed 1,709 host tests (workspace.log.gz).

## Final formatting verification

An isolated rustfmt pass addressed existing SLUB formatting drift after
86c2fc3. The same gates passed again on the formatted tree. See final.tar.gz
for the six logs and raw matrix, and dist/build-record-cache-shrink-final.json
for image f7ed912c…. The two matrices are separate runs.
