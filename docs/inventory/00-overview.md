# Baseline inventory — overview

Reference: `/home/jeremy/ferrinux-ref/linux @ d88db0afbbce`

- Files (excl. symlinks): **96,006**
- Symlinks: **102**
- Bytes: **1,643,187,917** (1.53 GiB)
- Physical lines: **43,906,836**
- Non-blank lines: **38,398,039**

## Files by extension (top 20)

| ext | files | lines |
|---|---:|---:|
| `.c` | 37,384 | 26,782,820 |
| `.h` | 27,171 | 10,964,691 |
| `(noext)` | 7,484 | 519,137 |
| `.yaml` | 5,782 | 662,243 |
| `.rst` | 4,064 | 834,589 |
| `.dts` | 3,687 | 875,434 |
| `.dtsi` | 2,775 | 1,278,637 |
| `.S` | 1,277 | 363,959 |
| `.sh` | 1,157 | 222,746 |
| `.json` | 1,055 | 614,378 |
| `.txt` | 945 | 108,906 |
| `.rs` | 496 | 191,815 |
| `.py` | 432 | 125,681 |
| `.dtso` | 406 | 27,296 |
| `.pkt` | 172 | 6,557 |
| `.tc` | 157 | 7,735 |
| `.j2` | 149 | 1,182 |
| `.config` | 101 | 3,780 |
| `.svg` | 87 | 57,501 |
| `.cocci` | 76 | 8,526 |

## Lines by top-level directory

| dir | files | lines |
|---|---:|---:|
| `drivers` | 37,991 | 26,729,899 |
| `arch` | 18,683 | 4,864,074 |
| `Documentation` | 11,439 | 1,700,317 |
| `tools` | 9,628 | 2,508,823 |
| `include` | 6,730 | 1,478,438 |
| `sound` | 2,996 | 1,701,995 |
| `fs` | 2,354 | 1,676,574 |
| `net` | 1,907 | 1,321,610 |
| `lib` | 914 | 352,174 |
| `kernel` | 746 | 584,002 |
| `scripts` | 707 | 126,094 |
| `rust` | 596 | 168,340 |
| `security` | 314 | 132,104 |
| `samples` | 293 | 43,279 |
| `mm` | 206 | 233,164 |
| `crypto` | 184 | 107,232 |
| `block` | 103 | 74,382 |
| `io_uring` | 89 | 28,545 |
| `usr` | 23 | 1,743 |
| `LICENSES` | 23 | 4,537 |
| `virt` | 21 | 11,249 |
| `(root)` | 17 | 39,708 |
| `init` | 17 | 7,245 |
| `ipc` | 13 | 9,895 |
| `certs` | 12 | 1,413 |

## Implementation classification (added 2026-12-18)

Per the AGENTS.md Execution-discipline amendment (2026-12-18), every
implemented component is explicitly classified FUNCTIONAL / PARTIAL
MODEL / ANNOUNCE MODEL / INTEGRATED in
`07-implementation-classification.md`; `status-map.json` carries the
component-level `classification` fields. Boot-log output windows are
output_derivation evidence only and never count as subsystem
implementation.
