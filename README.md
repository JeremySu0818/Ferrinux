# Ferrinux

Ferrinux aims to replace the complete pinned Linux kernel in Rust while
preserving its behavior. The replacement is incomplete and unsuitable for
deployment. Selected paths run in an x86-64 QEMU payload. Other components
are host models or historical output derivations.

- [Current state](PROGRESS.md) and [dependency order](PLAN.md)
- [Mission and operating rules](AGENTS.md)
- [Source pin, inventories, history and evidence](docs/index.md)
- [Build, test and acceptance procedure](docs/engineering/verification.md)

The kernel workspace lives under rust/. The project root contains the
separate xtask workspace. Use the toolchains described in
[reference builds](docs/reference-builds.md), including Rust with the
x86_64-unknown-none target, GCC, binutils, a compatible linker, Python
and QEMU. Run the following commands from the project root.

```sh
cargo test --locked --workspace --manifest-path rust/Cargo.toml
cargo run --locked -p xtask -- build
cargo run --locked -p xtask -- verify dist/ferrinux-mb1-x86_64.bin
```

Never rebuild the image during a boot matrix. Use only disposable VMs for
kernel testing. See [LICENSE](LICENSE) for GPL-2.0-only terms. Preserve
upstream attribution, notices and distribution obligations, including for
the pinned kernel captures under tests/golden/.
