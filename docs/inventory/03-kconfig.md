# Baseline inventory — Kconfig census

- Kconfig files: **1,944**
- Distinct `config` symbols defined: **21,560**
- `depends on/if` lines: **20,334**

Symbol names are the configuration surface the replacement must preserve (config semantics). Full symbol->file map lives in `inventory.json` (regenerate via generator; not duplicated here to keep this file reviewable).

## Kconfig files by tree

| tree | Kconfig files |
|---|---:|
| `drivers` | 1377 |
| `arch` | 195 |
| `sound` | 89 |
| `net` | 72 |
| `fs` | 72 |
| `kernel` | 37 |
| `scripts` | 27 |
| `security` | 17 |
| `lib` | 17 |
| `tools` | 16 |
| `Documentation` | 4 |
| `crypto` | 4 |
| `block` | 3 |
| `samples` | 3 |
| `mm` | 3 |
| `virt` | 2 |
| `Kconfig` | 1 |
| `usr` | 1 |
| `certs` | 1 |
| `init` | 1 |
| `io_uring` | 1 |
| `rust` | 1 |
