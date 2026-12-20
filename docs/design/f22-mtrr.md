# F.22 — mtrr_save_state + the mtrr_state_warn quintet (FINAL design)

Landed unit: `f22-mtrr` (maps/upstream-map.toml unit 80). Builds ON
the F.16b MTRR cache-map era (`cache_bp_init`/`mtrr_bp_init`/
`get_mtrr_state`/`mtrr_build_map`/`cache_cpu_init`, golden L34-35)
and the F.21a AP bring-up. Golden witnesses: L170-L174
(`mtrr: your CPUs had inconsistent fixed/variable/MTRRdefType
settings` + `probably your BIOS does not setup all CPUs.` +
`corrected configuration.`) between the PCI ECAM lines and the
kprobes line.

## 1. The C call chain (line-verified, 7.3.9)

1. **Kick leg** — `native_kick_ap` (smpboot.c:1104) calls
   `mtrr_save_state()` (mtrr.c:601-610) BEFORE `do_boot_cpu`:
   `smp_call_function_single(first_cpu, mtrr_save_fixed_ranges,
   NULL, 1)` re-reads the 11 fixed-range MSRs into
   `mtrr_state.fixed_ranges` (`get_fixed_ranges`, generic.c:577-593:
   0x250, 0x258/0x259, 0x268..0x26f). Silent. Early return when
   `!mtrr_enabled() || !mtrr_state.have_fixed`.
2. **Rendezvous** — `native_smp_cpus_done` (smpboot.c:1278-1284)
   calls `impress_friends()` then `cache_aps_init()`
   (cacheinfo.c:801-808): `stop_machine(cache_rendezvous_handler,
   NULL, cpu_online_mask)` runs `cache_cpu_init`
   (cacheinfo.c:713-724) once per online CPU: `cache_disable`
   (CR0.CD + wbinvd + CR4.PGE clear + CR3 flush + `mtrr_disable`
   saving `deftype_lo/hi`) → `mtrr_generic_set_state`
   (generic.c:969-982) → `cache_enable` (CR3 flush +
   `mtrr_enable` restore + CR0.CD clear + CR4 restore) +
   `pat_cpu_init`. `set_mtrr_state` (generic.c:921-949) compares
   every var/fixed/defType MSR against the BSP-saved `mtrr_state`,
   programs MSRs where they differ, and returns the change mask
   (FIXED 0x01 / VARIABLE 0x02 / DEFTYPE 0x04), ORed into the
   global `smp_changes_mask` (generic.c:87).
3. **Print leg** — `mtrr_init_finalize` (mtrr.c:614-634,
   subsys_initcall): `mtrr_copy_map()` (generic.c:402-424,
   __initdata→dynamic cache_map relocation, no output) → `if
   (!mtrr_enabled()) return 0` → `if (memory_caching_control &
   CACHE_MTRR) { if (!changed_by_mtrr_cleanup) mtrr_state_warn(); }`
   → `mtrr_register_syscore` (no print). `mtrr_state_warn`
   (generic.c:730-745) prints the quintet iff `smp_changes_mask !=
   0` (the three inconsistency lines per set bit, then the two
   pr_info lines unconditionally).

On the fixture the APs' MTRR MSRs read zero against the BSP-saved
state, so all three change bits set (mask 0x07) and the full
quintet prints.

## 2. Implementation (payload)

- `f22_mtrr_save_state` — in the F.21a kick loop, before the
  warm-reset setup. The `smp_call_function_single` target is
  cpu0 = the BSP itself (the F.21a mailbox substitution pattern),
  so the call is direct. Gate on `f16b_mtrr_enabled(st) &&
  st.have_fixed` (pinned by the F.16b endstate); drift ⇒
  `panic_model_f22("save-gate")`.
- `f21_ap_park` — the AP's park polls `F22_CACHE_REQ[c]`; on
  request it runs the F.16b `f16b_cache_cpu_init` bracket (live
  MSRs/CRs of THAT cpu; the `deftype_lo`/`saved_cr4` F16B_STATE
  fields are safe because the rendezvous is serial), acks, and
  re-parks. Interrupts stay disabled (the AP's state since SIPI).
- `f22_cache_aps_init` — in the mb33 window right after
  `impress_friends` (native_smp_cpus_done :1284). Serial
  request/ack rendezvous over the present set with a LIVE-TSC
  deadline (`panic_model_f22("cache-rendezvous-timeout")`); the
  BSP's own state was already set in the F.16b `cache_bp_init`
  era (the handler's BSP leg is the delayed-init no-op here).
- `f22_mtrr_state_warn` / `f22_mtrr_init_finalize` — in the mb35
  device-probe window between the PCI lines and kprobes
  (closing the B-35-2 deferral). `mtrr_copy_map` is output-free
  in this model (the map was built live in F.16b); the warn is
  gated on `smp_changes_mask != 0` and PINNED to mask == 0x07
  (partial masks ⇒ `panic_model_f22("changes-mask")` — never
  print a subset).

## 3. Harness contract

`check_rcu_window` [4m]: the quintet is EXTRACTED from both sides
of the [4] post-Memory window (5 exact shape regexes, fixed
order) and HARD-checked — contiguous, strictly between the
"PCI: Using configuration type 1" and "kprobes:" anchors. The
[4] byte-exact remainder (16 lines) is unchanged. The PM: RTC
time + audit type=2000 lines remain the only [4] deferrals.

## 4. Deviations / honest absences (unchanged)

- `mtrr_register_syscore` (syscore ops): no print, out of model
  (the syscore era).
- `cache_rendezvous_handler`'s `!cpu_online` / delayed-init
  branches: the BSP leg is a no-op here (already set in F.16b).
- The APs' `cache_cpu_init` runs under the F.21 park rendezvous,
  not a true `stop_machine` (no preemption model in the boot
  payload — the serial request/ack preserves the one-active-CPU
  invariant the shared `deftype_lo` requires).
- The kick-time `mtrr_save_state` re-read is direct on the BSP
  (cpu0 target); the call-function queue itself remains the
  F.21a same-cpu substitution.

## 5. Verification plan

- fmt clean; clippy exactly the 8 baseline sites; workspace
  1036/0.
- Spot boots (zero sentinels, reached-model, exactly 5 mtrr
  lines): reg/flag × 4096 + 2048, reg × 512/256; the quintet
  order = PCI lines → quintet → kprobes.
- compare_boot DIFF-PASS (m4096 + defconfig); 8 window-checker
  runs rc=0 incl. [4m] on both memories.
- Identity diffs vs the matrix-f21b2 baselines (reg 256/512):
  permitted classes only (build stamp, TSC measured frequency,
  Memory: live-size, the F.21b Total line, the new quintet).
- Matrix f22: 8 boots × {reg,flag} × {256,512,2048,4096},
  20 comparisons.
