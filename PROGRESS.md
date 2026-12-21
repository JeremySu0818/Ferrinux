# Current state

The full Linux replacement is incomplete. The pinned read-only reference at
`../ferrinux-ref/linux` resolves to `d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5`.
The x86-64 payload and host models cover different subsets.

VFS descriptor and range corrections are host-tested only. See
[scope and results](docs/evidence/vfs-range/README.md). VMA boundary
corrections pass [host tests](docs/evidence/vma-boundaries/README.md).
Both remain bounded partial models. Finish the documentation index and
verify the workspace and boot regression gates.

Both corrected crates now pass rustfmt and clippy with warnings denied.
The kernel workspace passed 1,638 host tests. Boot matrix in progress
for dist/build-record-foundation-audit.json. See docs/evidence/foundation-audit/.
