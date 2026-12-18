# M-B.44-F — the sunrpc/PCI-resources run (golden L273-L284)

Date: 2026-12-18. Unit: `mb44f_rpc_pci_run`
(rust/arch/x86/kernel/kernel-x86-64/src/main.rs). Design:
docs/design/boot-mid-window-slice.md §25. Classification: **PARTIAL
MODEL** (six window dumps + CLS line FUNCTIONAL over live _CRS and
conf1 reads; the five RPC transport lines = ANNOUNCEMENT MODEL;
the sunrpc subsystem remains a binding obligation in
docs/inventory/07-implementation-classification.md).

## What the window is

The 12-line run closing the level-5 BASE section + the 5s SYNC
entry. The dump's resource-7 line is memory-size-variable (m256
shows 0x10000000-0xafffffff), so every boot is compared against its
OWN golden:

- 5 RPC transport announcements: init_sunrpc (sunrpc_syms.c:92,
  fs_initcall) -> init_socket_xprt (xprtsock.c:3724-3736) -> five
  xprt_register_transport prints (xprt.c:116), pinned names
  (:3677-3713).
- 6 bus-0 window dumps: pcibios_assign_resources (arch/x86/pci/
  i386.c:358-376) -> pci_bus_dump_resources (setup-bus.c:2245,
  pci_bus_dump_res :1727-1739). Index base 4 =
  PCI_BRIDGE_RESOURCE_NUM (pci.h:136): the use-CRS path leaves the
  4 fixed slots NULL (pci_bus_add_resource only list_add_tails,
  bus.c:64-76) and the additional list prints at 4.. in
  bridge->windows order = _CRS order − bus descriptor − conf1 port
  (acpi.c:495-513) − coalesced — the SAME list mb37f printed as
  "root bus resource", re-derived LIVE per boot (the m256 golden
  leg proves the memory-size-variable derivation).
- CLS line: pci_apply_final_quirks (quirks.c:257-296,
  fs_initcall_sync) — fresh conf1 walk of the complete bus-0 device
  set (extended to type-1 secondary ranges, empty legs only),
  CLS-byte (0x0C) fold, final pr_info cls<<2 / default 64.

## Artifacts in this directory

- `build-record-mb44f.json` — image `8bac561c863c8fd3c0ca9bc1050d07a5b7435faffb884668d9915c4b92d3159b` (+ setup/stub/gz shas, sizes, toolchain).
- `logs/` — the eight boot logs (reg-{256,512,2048,4096}, flag-{...}).
- `cmp-reg-*.txt` (4) + `cmp-flag-*-check_*.txt` (16) — the 20-check matrix reports (matrix `mb44f-a`, **20/20**).
- `window-diff.txt` — golden-vs-replacement per-config: **BYTE-EXACT ×4** (incl. the m256 resource-7 derivation).
- `recheck-flag-*-check_rcu_window-with14.txt` (4) — re-run after NEW section [14]: rc=0 ×4, "[14] all 12 rpc/pci-run messages byte-identical" ×4, [1]-[13] unaffected.

## Verification summary

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | flag-{...} | check_meminfo.py | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | check_rcu_window.py [1]-[13] | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py | DIFF-PASS ×4 |
| + | same (re-run, own golden ×4) | **check_rcu_window.py [14] (NEW, 12-line run)** | byte-identical ×4 |
| + | flag-2048 | window byte-diff vs golden L273-L284 | BYTE-EXACT (first boot) |

Gates: kernel clippy 8-warning baseline (zero new lints); workspace
74 suites / 544 pass green.

## Sentinels

B-44-1 (see §25): cmdline tokens `pci=` / `nocrs`; any CLS
mismatch; populated secondary buses; nested bridge hierarchies;
QNC/vendor _CRS kinds; window lists beyond 16 — every out-of-model
input panics (FERRINUX-PANIC-MODEL) instead of diverging silently.
