# Foundation audit and regression record

The reference resolved to the exact commit in docs/provenance.md with a
clean working tree. Rust changes are dfaf08d and 058d6dc with the two
crates' pre-existing formatting drift isolated in 359749c. No subsystem
source relocation. See [environment](environment.txt) and the
[image record](../../../dist/build-record-foundation-audit.json).

| Check | Observation |
|---|---|
| [Kernel workspace](ferrinux-workspace.log.gz) | 1,638 passed, zero failed or ignored |
| [Tooling workspace](tooling.log.gz) | 19 passed |
| [Buddy](buddy.log) | Count and object models matched 260 C dump lines each |
| [SLUB](slub.log) | 1,670 C dump lines matched for initialization consumption with the harness buddy FIFO |
| [VFS](../vfs-range/README.md) | 144 arithmetic cases matched, descriptor and access checks host-tested |
| [MM](../vma-boundaries/README.md) | Six additional boundary tests, including the former full-table panic |
| [Build](ferrinux-build.log) and [image verification](image.log.gz) | Compressed x86-64 image 5e626888… |
| [QEMU matrix](ferrinux-matrix.log) | 20 checks passed over eight boots, 256/512/2048/4096 MiB, no retries |

The image build still reports 15 kernel-x86-64 and two decompress-boot
compiler warnings, including mutable-static access in the payload, plus
an RWX setup segment linker warning. These require independent review.
Clean clippy results apply only to the two audited crates.

Use [the gate commands](../../engineering/verification.md) with label
`foundation-audit` and crates fs-core and mmap. The format checks passed
after rustfmt and clippy passed for both crates with --all-targets and
-D warnings. Run the following additional checks from the repository root.

```sh
cargo test --workspace --locked
bash tools/oracle/buddy-alloc/run.sh
bash tools/oracle/slub-init/run.sh
python3 tools/oracle/vfs-range/generate.py ../ferrinux-ref/linux > /tmp/vfs-range.txt
cmp /tmp/vfs-range.txt docs/evidence/vfs-range/reference.txt
out=$(mktemp -d)
cp docs/inventory/status-map.json "$out/"
python3 tools/inventory/gen_inventory.py --ref ../ferrinux-ref/linux --out "$out"
for f in "$out"/*; do cmp "$f" "docs/inventory/$(basename "$f")" || exit 1; done
python3 tools/tests/check_docs.py
```

The deterministic oracle inputs are the runners' scenarios.txt files.
Dumps and provenance are under buddy-alloc/ and slub-init/. Matrix comparator
reports, attempts and compressed console logs are under matrix/. The gates cover their
named observations only. No full syscall workload, KUnit, kselftest, SMP
stress, performance, non-x86 or physical hardware validation in this audit.

## Documentation checks

Regeneration reproduced all nine inventory outputs after restoring the
upstream kernel/rcu path and removing the obsolete classification appendix
from the generated overview. The generator preserves manually maintained
fields. Historical classifications and notes remain in the archived
[status map](../../history/af5a7cc/status-map.json). The existing f23-loop
quote escaping defect in maps/upstream-map.toml was repaired.

Archive hashes were taken from Git at af5a7cc. Concatenation in filename
order recovers the entire former ledger and inventory 08 byte for byte.
The [archive manifest](../../history/af5a7cc/archive.json) also identifies
the old root documents and audit records. The old charter uses a text
extension so it cannot act as nested agent instructions.

A fresh export of the index passed the documentation checks and 200
[offline host tests](clean-export.log.gz) without a prebuilt target tree.
This exercises the documented lookup and test inputs in a different path.
It does not test VM portability or provisioning on a different machine.

```sh
tree=$(mktemp -d)
git checkout-index --all --prefix="$tree/"
cd "$tree"
python3 tools/tests/check_docs.py
cargo test --offline --locked --manifest-path rust/Cargo.toml -p fs-core -p mmap
```
