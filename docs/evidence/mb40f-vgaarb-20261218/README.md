# M-B.40-F — the VGA-arbitration window (golden L251-L254)

Date: 2026-12-18. Unit: `mb40f_vgaarb_window`
(rust/kernel-x86-64/src/main.rs). Design:
docs/design/boot-mid-window-slice.md §21. Classification: **PARTIAL
MODEL** (fully FUNCTIONAL device lines; the arbiter's /dev-node,
notifier and arbitration state machine remain shadow obligations in
docs/inventory/07-implementation-classification.md).

## What the window is

The 4-line vgaarb cluster between the M-B.39-F e820 RAM-buffer run
and the HPET cluster:

```
pci 0000:00:01.0: vgaarb: setting as boot VGA device
pci 0000:00:01.0: vgaarb: bridge control possible
pci 0000:00:01.0: vgaarb: VGA device added: decodes=io+mem,owns=io+mem,locks=none
vgaarb: loaded
```

byte-identical across all four goldens.

## Baseline chain (frozen tree, drivers/pci/vgaarb.c)

`vga_arb_device_init` (`subsys_initcall_sync` = the level-5 SYNC
section in this v7.3.9): misc_register + bus notifier (silent) →
`pci_get_subsys` over the global device list (= bus-0 scan order) →
`pci_is_vga` (class>>8 == 0x0300/0x0001, pci.h:794) →
`vga_arbiter_add_pci_device`: decodes=all four bits; LIVE
`PCI_COMMAND` read → owns LEGACY_IO|LEGACY_MEM; root-bus-only ⇒ the
bridge BRIDGE_CONTROL forwarding walk is vacuous;
`vga_is_boot_device` picks it via the LEGACY leg (first device → no
" (overriding previous)" suffix); `vga_arbiter_check_bridge_sharing`
on the empty list → "bridge control possible"; the summary line via
`vga_iostate_to_str` (legacy-bits mask). pr_info "loaded".

## Implementation stance

The payload re-walks bus 0 through the conf1 port sequence (M-B.37-F
presence set + next_fn rules, class = `cfg_l(0x08)>>16`) and derives
the owns string from a live PCI_COMMAND word — device identity and
both strings are per-VM facts. Sentinel B-40-1 (`FERRINUX-PANIC-MODEL:
vgaarb window out of model`) pins out: multi-VGA devices (the
override/integrated-gpu arbitration legs), the non-legacy
boot-device path, RRS vendor 0x0001.

Debug trail: the first draft shifted the class dword by 8 (yielding
0x030000 against a 0x0300 comparison) — the first smoke printed only
`vgaarb: loaded` (zero VGA devices matched); fixed to `>>16`, the
second smoke was byte-exact.

## Verification

**Boot matrix ×8 ALL DIFF-PASS — 20/20 checks** (image sha256
`6d79e9edb6f5bd43f166ce939778ce0a069e27c0e9908b24ed927ab6e28249a9`,
record `build-record-mb40f.json`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb40f-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb40f-flag-{...} | check_meminfo.py | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | **check_rcu_window.py [1]-[9] (NEW [9]: 4-line vgaarb window; [8] tail re-cut at the vgaarb anchor)** | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py | DIFF-PASS ×4 |

Gates: kernel clippy 8-warning baseline, x86_64-unknown-none check
clean, workspace green (75 suites, 0 FAILED). `logs/` holds the
eight boot logs; `cmp-*.txt` the 20 checker reports.
