# M-B.33 evidence — the smpbringup window (2026-12-18)

Golden lines **L143, L144-L146, L150** (byte-identical across all
four goldens; m4096 shifts them to L148/L149-L151/L155):

```
Timer migration: 1 hierarchy levels; 8 children per group; 1 crossnode level
smp: Bringing up secondary CPUs ...
smpboot: x86: Booting SMP configuration:
.... node  #0, CPUs:      #1 #2 #3
smp: Brought up 1 node, 4 CPUs
```

The payload (`mb33_smpbringup_window`) is the FIRST window whose
topology inputs are RUNTIME-ENUMERATED — no cpu count is hardcoded.
The unit establishes the ACPI topology exactly like the baseline:

* **RSDP** via the legacy walk (acpi_find_root_pointer,
  drivers/acpi/acpica/tbxfroot.c): EBDA segment `*(u16*)0x40E << 4`,
  1 KiB window, then [0xE0000, 0x20000), step 16; signature + the
  20/36-byte checksums (acpi_tb_validate_rsdp).
* **XSDT** (rev 2) entry scan → **MADT**: type-0 LAPIC entries with
  the ENABLED bit (acpi_parse_lapic + acpi_is_processor_usable,
  arch/x86/kernel/acpi/boot.c:229-288) → **4 CPUs, identity APIC
  enumeration** (the kernel registers the BSP first, so cpu k ↔ apic
  k; enforced as a pin). Optional **SRAT** single-proximity-domain
  pin → **1 node**.

Print sites:

* **L143** `tmigr_init` (kernel/time/timer_migration.c:2110-2162):
  `cpulvl = DIV_ROUND_UP(order_base_2(4), ilog2(8)) = 1`,
  `nodelvl = DIV_ROUND_UP(order_base_2(1), 3) = 0`;
  TMIGR_CHILDREN_PER_GROUP = 8 (timer_migration.h:6, a build
  constant); UP leg prints nothing.
* **L144/L150** `smp_init` (kernel/smp.c:1123/:1129, pr_fmt
  "smp: "): `Brought up %d node%s, %d CPU%s` with str_plural;
  possible == present == online at this pin (no hotplug slots — the
  B-33-1 disabled-entry gate).
* **L145/L146** `announce_cpu` (arch/x86/kernel/smpboot.c:954-990,
  NOT print_smp_config): `".... node %*s#%d, CPUs:  "` with
  node_width = num_digits(num_possible_nodes())+1 = 2 → one pad
  before `#0`; the BSP leg contributes only the `width + 1` = 3-space
  padding (width = num_digits(num_possible_cpus())+1 = 2); each
  secondary `"%*s#%d"` ascending → the golden's SIX spaces before
  `#1` and the single-space `#2 #3` separations compose byte-exactly.

Boundaries (§14): B-33-1 fail loud — RSDP/MADT/SRAT walk failures,
disabled/hot-pluggable or x2apic LAPIC entries, non-identity APIC
enumeration, > NR_CPUS(64) CPUs, multi-domain SRAT, and the
`nr_cpus=`/`maxcpus=`/`possible_cpus=`/`nosmp` cmdline tokens; plus
the boot verification pass (composed state == pinned VM 4-cpu/1-node).
B-33-2 documented deferral — the L147-L149 `calibrate_delay_direct()`
drop lines + L151 `Total of %d processors activated
(%lu.%02lu BogoMIPS)`: the FOUR GOLDENS THEMSELVES DISAGREE
(38112.37/31446.54/34505.41/32165.96; drop-line count 2-3) → the
host-timing/calibration domain shared with the deferred
L122-L123/L139-L140. Not emitted, not verified, no hardcoding.

Derivations: `docs/design/boot-mid-window-slice.md` §14. Checker:
`check_rcu_window.py` +5 anchors → **40-line modeled sequence**.

## Result

**Boot matrix ×8 ALL DIFF-PASS — 20/20 checks** (image sha256
`d039c651245e49138733089ee6c57a4db3c3110fb4d5f62c5b18eabaa9453009`,
record `build-record-mb33.json`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb33-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb33-flag-{...} | check_meminfo.py [1]-[4] | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | **check_rcu_window.py (40-line sequence)** | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py [1][2][3] | DIFF-PASS ×4 |

Gates: workspace green (73 suites, 0 FAILED), kernel clippy at the
8-warning baseline, x86_64-unknown-none check clean.
