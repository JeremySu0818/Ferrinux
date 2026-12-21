# Current state

The full Linux replacement is incomplete. The pinned read-only reference at
`../ferrinux-ref/linux` resolves to `d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5`.
The x86-64 payload and host models cover different subsets.

VFS descriptor and range corrections are host-tested only. See
[scope and results](docs/evidence/vfs-range/README.md). Current task is to
reproduce and repair VMA split failures, then finish indexing the historical
records in [the archive](docs/history/af5a7cc/index.md).
