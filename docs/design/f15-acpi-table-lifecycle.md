# F.15 — ACPI table lifecycle (`acpi_boot_table_init` era)

Baseline: linux-stable-v7.3.9 @ d88db0afb. Golden lines L37-L53
(defconfig 20-boot matrix family). Unit F.15a = the early table
lifecycle + reservation; F.15b (recorded open) = the `acpi_boot_init`
MADT consumer prints (PM-Timer/LAPIC_NMI/INT_SRC_OVR/Using ACPI
(MADT), golden L57-L65) at the L1241 position.

## 1. The pinned chain (boot order)

- `setup.c:1189` (inside setup_arch) → `acpi_boot_table_init`
  (arch/x86/kernel/acpi/boot.c:1589): `dmi_check_system
  (acpi_dmi_table)` (D-15-1); then
  `acpi_locate_initial_tables()` (drivers/acpi/tables.c:713):
  `acpi_verify_table_checksum` false ⇒ `pr_info("Early table
  checksum verification disabled")` +
  `acpi_gbl_enable_table_validation = FALSE` (golden L37), then
  `acpi_initialize_tables(initial_tables, ACPI_MAX_TABLES=128, 0)`
  (tables.c:32,37,725). On failure `disable_acpi()`; on success
  `acpi_reserve_initial_tables()` (tables.c:735): loop the
  descriptor array in install order, `pr_info("Reserving %4s
  table memory at [mem 0x%llx-0x%llx]")` + `memblock_reserve`
  (unchecked return) — golden L47-L53.
- `acpi_initialize_tables` (drivers/acpi/acpica/tbxface.c:68-117):
  static-array path: memset, `acpi_gbl_root_table_list` =
  {tables, 128, ACPI_ROOT_ORIGIN_UNKNOWN} (allow_resize=0);
  `rsdp_address = acpi_os_get_root_pointer()` (0 ⇒ AE_NOT_FOUND);
  `acpi_tb_parse_root_table`.
- Root pointer (drivers/acpi/osl.c:192-225): kexec `acpi_rsdp`
  cmdline+lockdown leg (D-15-2); `acpi_arch_get_root_pointer` =
  `boot_params.acpi_rsdp_addr` (boot.c:1836; uapi bootparam.h:122
  offset 0x070) — FILLED BY THE DECOMPRESSOR:
  arch/x86/boot/compressed/misc.c:454 `boot_params_ptr->
  acpi_rsdp_addr = get_rsdp_addr()` (after console_init, before
  the heap) with `get_rsdp_addr()` (compressed/acpi.c:102):
  boot_params → EFI (D-15-3: fixture is SeaBIOS — no EFI
  handover) → `bios_get_rsdp_addr` (acpi.c:128): EBDA pointer
  `*(u16*)0x40E << 4`, scan 1 KiB window when `> 0x400`, then the
  BIOS window 0xE0000-0xFFFFF; `scan_mem_for_rsdp` (acpi.c:95):
  16-byte steps, `RSD PTR ` signature, 20-byte checksum == 0, and
  (revision ≥ 2) the 36-byte extended checksum == 0. Kernel-side
  `CONFIG_ACPI_LEGACY_TABLES_LOOKUP` fallback
  (`acpi_find_root_pointer`, tbxfroot.c) is the never-taken leg
  (D-15-4: fixture ALWAYS fills the zeropage field; the model
  mirrors the scan too — host-verified, live-asserted never-taken).
- `acpi_tb_parse_root_table` (tbutils.c:216-340): map RSDP →
  `acpi_tb_print_table_header(rsdp_address, rsdp)` (golden L38);
  XSDT iff `revision > 1 && xsdt_address && !acpi_gbl_do_not_use_
  xsdt` else RSDT (fixture RSDP rev 0 ⇒ RSDT, 4-byte entries);
  map the root-table HEADER → print (L39); `length <
  sizeof(header)+entry` ⇒ AE_INVALID_TABLE_LENGTH; map the full
  root table; `acpi_ut_verify_checksum` (ALWAYS, even when
  validation is disabled); `table_count = (len-36)/entry_size`;
  per entry: `acpi_tb_get_root_table_entry` (le32/le64), skip 0,
  `acpi_tb_install_standard_table(address,
  ORIGIN_INTERNAL_PHYSICAL, NULL, reload=FALSE, override=TRUE,
  &idx)`; on success AND sig FACP ⇒ `acpi_gbl_fadt_index = idx;
  acpi_tb_parse_fadt()`.
- `acpi_tb_install_standard_table` (tbinstal.c:99-182):
  `acpi_tb_acquire_temp_table` (read the 36-byte header, then the
  declared length; `length < 36` fails validation); SSDT-ignore
  leg (`acpi_gbl_disable_ssdt_table_install` false — never);
  `acpi_tb_verify_temp_table` (tbdata.c:495): validate, signature
  param NULL, then — `acpi_gbl_enable_table_validation == FALSE`
  at this stage — NO checksum, NO duplication check (the
  duplication walk only compares `ACPI_TABLE_IS_VERIFIED`
  tables, tbdata.c:420-475), NO VERIFIED flag;
  `acpi_tb_install_table_with_override` (tbinstal.c:34-97):
  `acpi_tb_get_next_table_descriptor` (append at
  `current_table_count`, AE_NO_MEMORY when the 128-slot array is
  full — allow_resize=0 ⇒ no resize), override leg (host
  overrides: fixture-absent), `acpi_tb_init_table_descriptor`
  (address/length/signature/flags; `pointer` = the early map,
  D-15-5), **print the header here** (the golden table lines),
  `*table_index = i`, DSDT integer-width leg; then
  `acpi_tb_notify_table` — the table handler is NULL at this
  stage (`acpi_install_table_handler` only at bus.c:1414, the
  acpi_bus_init era) ⇒ no-op.
- `acpi_tb_parse_fadt` (tbfadt.c:276-332): get FADT by index;
  checksum computed and IGNORED ("we want to try to get the
  DSDT and FACS"); `acpi_tb_create_local_fadt` (tbfadt.c:351):
  memset + copy `MIN(length, sizeof(fadt))` (truncation warning
  leg if longer), `acpi_tb_convert_fadt` (:435): legacy-field
  zeroing for ACPI1 lengths, `header.length = sizeof(fadt)`,
  `Xdsdt = acpi_tb_select_address(dsdt, Xdsdt)` and the Xfacs
  twin (`select_address` :229: X present ⇒ X wins unless
  `acpi_gbl_use32_bit_fadt_addresses` && mismatch); put the FADT;
  then install `Xdsdt` ⇒ `acpi_gbl_dsdt_index`, `if (facs)
  install(facs)` ⇒ facs_index, `if (Xfacs) install(Xfacs)` ⇒
  xfacs_index.
- `acpi_tb_print_table_header` (tbprint.c:93-151), ACPI_INFO ⇒
  the "ACPI: " prefix:
  - FACS: `"%-4.4s 0x%8.8X%8.8X %06X"`;
  - RSDP: `"RSDP 0x%8.8X%8.8X %06X (v%.2d %-6.6s)"` with the
    length field = `revision > 0 ? rsdp.length : 20`;
  - standard: `"%-4.4s 0x%8.8X%8.8X %06X (v%.2d %-6.6s %-8.8s
    %08X %-4.4s %08X)"` over the sanitized
    (`acpi_tb_cleanup_table_header`: non-printable ⇒ '?')
    header fields. `%X` forms are UPPERCASE hex; the 16-hex-digit
    address is `ACPI_FORMAT_UINT64` (hi then lo, each %8.8X).

## 2. Fixture facts (probe-derivable, gate-pinned)

RSDT length 0x38 ⇒ (0x38-36)/4 = **5 entries** — QEMU's RSDT holds
FACP, APIC, HPET, MCFG, WAET. DSDT and FACS are installed by the
FACP hook (Xdsdt / Xfacs), which yields the golden print order
RSDP, RSDT, FACP, **DSDT, FACS** (hook, nested in the FACP leg),
APIC, HPET, MCFG, WAET (golden L38-L46) and the same order in the
`Reserving` loop (descriptor order = install order, L47-L53).
The FADT convert zeroes the legacy `facs` field when `Xfacs` is
present (the fixture mirrors both at 0x7FFE0000) ⇒ exactly ONE
FACS install (into `xfacs_index`); `facs` legacy leg skipped;
exactly one DSDT install (from `Xdsdt`). RSDP/RSDT are NOT
descriptors (no root-list slot) ⇒ `current_table_count == 7`,
fadt_index 0, dsdt_index 1, xfacs_index 2.
All table bodies live in e820 `reserved` top-of-RAM (0x7FFE0000
window) + the RSDP in the BIOS range ⇒ the `memblock_reserve`
calls add reserved entries but cannot change the memory blocks
(the regions were never in `memblock.memory`) — proven by the
meminfo/zonemap windows staying green.

## 3. Model (crate `acpi-acpica/src/tbtables.rs` + payload)

Upstream `tbxface.c/tbutils.c/tbinstal.c/tbdata.c/tbprint.c/
tbfadt.c(parse_fadt hook)/drivers/acpi/tables.c` map MANY-TO-ONE
into `tbtables.rs` (function names preserved), the Linux-side
locate/reserve legs included behind seams:

- `TableDesc { address, length, signature, flags,
  validation_count }` (actbl.h:335-341; the `pointer`/`owner_id`
  fields are the early-map representation, D-15-5 — bytes are read
  from the identity map on demand, exactly like C's `acpi_os_
  map_memory` early stage on a flat map).
- `RootTableList { tables: [TableDesc; 128], current_table_count,
  max_table_count, flags }` — `ACPI_ROOT_ORIGIN_UNKNOWN` static
  path; `get_next_table_descriptor` full ⇒ `AStatus::NoMemory`
  (the install error leg; C would then AE_NO_MEMORY the entry —
  the fixture never reaches it).
- Seams: `TableSource` (`read_phys(addr, buf) -> bool`, payload:
  identity map, out-of-map ⇒ false = the AE_NO_MEMORY map leg);
  `log(&[u8])` sink for the rendered lines (host cells capture,
  payload records to the console — the crate owns the exact
  format); `fadt_hook(&[u8; FADT_CAP]) -> Option<FadtInstall
  { dsdt, xfacs, facs }>` (payload: the EXISTING
  `acpi_parse::fadt::Fadt` model = create_local_fadt+convert,
  already select_address-pinned); `reserve(addr, len)` (payload:
  the real memblock reserve).
- `locate_initial_tables` / `initialize_tables` / `parse_root_
  table` / `install_standard_table` / `verify_temp_table` /
  `install_table_with_override` / `print_table_header` /
  `ut_verify_checksum` / `reserve_initial_tables` mirror the C
  control flow pinned in §1, INCLUDING the fail-loud error legs
  (AE_NOT_FOUND root pointer, AE_INVALID_TABLE_LENGTH, bad
  RSDT checksum ⇒ disable_acpi path = the payload sentinel, never
  a half-boot).
- `acpi_os_get_root_pointer` model (payload): kexec `acpi_rsdp`
  leg absent (no cmdline; D-15-2); zeropage `acpi_rsdp_addr`
  @0x070 (the stub's `get_rsdp_addr` scan fills it — see §4);
  the legacy-lookup fallback (tbxfroot.c scan) is mirrored in the
  crate (host-cell verified) and live-asserted NEVER-TAKEN
  (D-15-4: a zero field ⇒ the fallback runs; if BOTH find nothing
  the boot fails loud — C's disable_acpi posture).

## 4. Decompressor stage (decompress-boot)

Mirror of misc.c:454 + compressed/acpi.c: `get_rsdp_addr()` —
boot_params field (never preset by our loader ⇒ 0) → EFI leg
compiled as the honest fixture absence (no EFI handover: the SeaBIOS
boot never carries `efi_system_table`; recorded) → legacy scan:
`*(u16*)0x40E << 4` EBDA pointer, `> 0x400` ⇒ 1 KiB window,
0xE0000-0xFFFFF window, 16-byte steps, `RSD PTR ` + 20-byte
checksum (+36-byte ext for rev ≥ 2); write the result to
`zp + 0x070` (uapi bootparam.h:122) in the misc.c order (after
console init, before the heap). Zero result stays zero (the kernel
fallback leg owns it) — matching C.

## 5. Position + consumers + gates (payload)

- Cell `f15a_acpi_boot_table_init` at the setup_arch position:
  immediately after the `RAMDISK`/`found SMP MP-table` era prints
  and BEFORE `No NUMA configuration found` (golden L37-L53 sit
  between the L36 RAMDISK and L54 No-NUMA lines;
  `acpi_boot_table_init` precedes the SRAT/NUMA scan — setup.c
  :1189 vs the later numa/paging code, and precedes
  `early_acpi_boot_init` (:1198) + `acpi_boot_init` (:1241) whose
  legs are F.15b).
- LIVE migration (real consumer): the MB36F DSDT namespace load
  switches from the ad-hoc `fadt.dsdt_address` + raw phys read to
  `F15_TABLES` descriptor[dsdt_index] (address+length from the
  lifecycle), and the SSDT/PSDT/OSDT enumeration iterates the
  lifecycle root list (fixture: 0 SSDTs — same count as the old
  walk_root, now from the SAME descriptors C uses). This retires
  the duplicate table acquisition for the namespace path.
- Gates (`panic_model_f15_tables`): rsdp-source (`boot-params`
  vs `legacy-scan` — assert boot-params on this family); list
  shape (count 7; fadt 0 / dsdt 1 / xfacs 2; address+length+
  signature of every descriptor == the values parsed from the
  table bodies themselves — cross-validated, no hardcoded
  fixture constants beyond the e820 geometry); checksum-disabled
  flag; validation flag FALSE at locate; descriptor DSDT bytes
  identical to the MB36F-parsed DSDT image (the consumer gate);
  memblock reserved contains all 7 table ranges (and the pre/
  post memory blocks are IDENTICAL — the reserved-only property
  of §2, asserted); the 17 golden lines are recorded from the
  crate-rendered bytes, not a template.
- FADT hook: runs the existing `fadt::Fadt` model over the
  installed FACP bytes and asserts the PM1/GPE/SCI fields match
  the F.13-era `F13_*` capture (differential within the payload;
  the first real tbfadt consumer gate).

## 6. Verification

- Host cells (`acpi-acpica/tests/tbtables_cells.rs`): a byte-
  faithful synthetic firmware image (the fixture's exact
  addresses/lengths/revisions/OEM strings per the golden dumps,
  checksums computed) driven through the FULL chain: the 17
  rendered lines asserted BYTE-EXACT vs the golden strings
  (including the RSDP/FACS format branches, the %06X lengths, the
  uppercase hex, the 5-entry RSDT), descriptor endstates, the
  reserve order, plus error legs (root pointer 0 + no scan hit ⇒
  AE_NOT_FOUND; RSDT checksum bad ⇒ error; full 128-array ⇒
  NoMemory; RSDT length too small; rev>1 XSDT select leg;
  rev>=2 ext-checksum skip leg in the scan; EBDA-hit vs BIOS-window
  hit; the legacy-scan fallback leg).
- Live: spot boots 2048/4096 (17 lines at the golden positions,
  sorted-diff clean vs golden); the gates above run every boot;
  full 20-boot matrix (label f15a1) — the Reserving lines land
  BEFORE the memblock endstate windows, so the meminfo/zonemap
  checks cover the reservation non-impact (§2).

## 7. Recorded deviations

- D-15-1 `dmi_check_system(acpi_dmi_table)`: the DMI decode core
  is its own era (the `DMI:` golden lines are a separate gap);
  the fixture identity (QEMU Standard PC) matches NO
  acpi_dmi_table entry (boot.c:~1530 — all entries are legacy
  boards) ⇒ behaviorally a no-op here; recorded honest absence,
  revisit when the DMI core lands.
- D-15-2 kexec `acpi_rsdp` cmdline + LOCKDOWN_ACPI_TABLES leg:
  `acpi_rsdp` is not in any golden cmdline; the model has no
  cmdline leg (fail-loud would be unreachable — recorded absent).
- D-15-3 EFI root-pointer leg (decompressor + kernel): the family
  is SeaBIOS (no EFI handover, `efi=` never); legs recorded
  absent, never faked.
- D-15-4 legacy `acpi_find_root_pointer` fallback: mirrored +
  host-verified; live-asserted never-taken because the stub
  always fills `boot_params.acpi_rsdp_addr` on this family.
- D-15-5 early-map `pointer` lifecycle (`acpi_tb_get/put_table`,
  early-map invalidation, deferred validation flip at
  `acpi_reallocate_root_table`/`acpi_table_init_complete`):
  descriptors keep address/length; bytes are read on demand from
  the (persistent, flat) identity map; the deferred full-table
  VERIFIED pass is F.15b+ (it produces no prints and feeds the
  namespace/validation era).
- Table-handler notification (`acpi_tb_notify_table` at install):
  handler NULL at this stage (installed at bus.c:1414) — modelled
  as the pinned NULL, revisit with the acpi_bus_init era.
- D-15-6 `acpi_table_upgrade` initrd override (setup.c, the call
  right before the :1189 `acpi_boot_table_init`): the harness
  initramfs carries NO ACPI override table, so
  `acpi_tb_override_*` installs nothing — exactly what the model's
  absence produces on this family; revisit if a fixture gains an
  override.
- D-15-7 per-table `ACPI_EXCEPTION` error-line rendering
  (`acpi_tb_install_standard_table` failure prints,
  utxferror.c): the fixture family never fails an install, and the
  era's payload contract is fail-loud (`panic_model_f15_tables`)
  rather than C's continue-with-error-line flow; the crate's
  `Err` returns ARE the faithful error legs (host-cell pinned),
  the console rendering of a failing install is out of era.

## 8. Implementation record (2026-12-20)

- **Seam generic-ization (toolchain finding).** `x86_64-unknown-
  none` ships `core` built `panic=abort` (and the payload is
  `#![no_std]`). Under the default `panic=unwind` check profile any
  `dyn`-seam call site emits an `invoke`/`resume` landing pad ⇒
  `error: unwinding panics are not supported without std` at
  payload codegen (confirmed on a PRISTINE HEAD control — not a
  regression from this unit; a `cargo check` without the xtask
  RUSTFLAGS fails identically pre-F.15a). Accordingly the crate
  seams (`TableSource`, `LogSink`, the FADT hook, the reserve
  closure) are generic with `?Sized` bounds (so `&mut dyn Trait`
  still passes from host cells) and the payload monomorphizes them.
  **Canonical payload gates now:**
  `RUSTFLAGS="-C relocation-model=static -C panic=abort" cargo
  {check,clippy} -p kernel-x86-64 --target x86_64-unknown-none`
  (matches the xtask payload build minus the link args); clippy
  site-lines are identical to the historical 8-site baseline under
  this invocation.
- **Consumer migration.** `acpi_rsdp()` returns the F.15a-latched
  root pointer when set (osl.c `acpi_arch_get_root_pointer` order;
  the legacy EBDA/BIOS-window scan remains as the never-taken
  fallback for any pre-latch caller). `acpi_find_table()`
  consults the INSTALLED descriptor list whenever non-empty —
  matching every C `acpi_table_parse` consumer, which resolves
  through `acpi_get_table`, NOT a fresh root-table walk; this
  migrates all era consumers (APIC×4, HPET×3, MCFG, SRAT, FACP×4)
  at one place. Inside MB36F: FACP via `fadt_index`, DSDT via
  `dsdt_index`, the SSDT/PSDT/OSDT namespace loads enumerate the
  descriptors (the `tables::walk_root` re-parse leg — which C
  never performs — is retired), and the FACS choice follows
  `acpi_tb_initialize_facs`' index precedence (use32 TRUE ⇒
  legacy-first; INVALID index ⇒ the `facs-absent` loud leg).
- **Boots.** Pre-migration `f15a-spot{2048,4096}` and post-
  migration `f15a-mig{2048,4096}` on images `1a7ad915…`/
  `425f5aa8…`: zero `FERRINUX-PANIC-MODEL`, reached-model,
  lifecycle window byte-exact (defconfig L37-L53 / m4096
  L39-L55). The post-migration boot text is IDENTICAL to pre-
  migration except the known-nondeterministic lines (build
  timestamp, TSC-calibration jitter, ±1K code-size from the
  rebuild) — the descriptor reads return exactly what the re-
  walks returned, by construction (gate g3 re-proves that per
  boot).
- **Enabled-validation family (found by boot, modeled, not
  hardcoded blindly).** `acpi_force_table_verification` turns on
  `acpi_gbl_enable_table_validation`, and
  `acpi_tb_verify_temp_table` (tbdata.c:495 — NOT the older
  `acpi_tb_validate_descriptor` naming; install is
  `acpi_tb_install_standard_table`, tbinstal.c:99) validates every
  install: the fixture's FACS has a BAD 8-bit checksum
  (OBSERVED directly by the enabled boot — exactly the FACS is
  rejected among the 8 tables; the 64-byte window sums nonzero, a
  known SeaBIOS-family trait — this tree has NO FACS exception),
  so its tbfadt.c install leg
  FAILS and C IGNORES the return (tbfadt.c:314-330 discards all
  three install statuses) ⇒ **6 descriptors, facs_index =
  INVALID_TABLE_INDEX** while the disabled (golden) family shows 7
  with facs_index=2. The g1/g2 gates model BOTH families
  (disabled = the strict 7-set; enabled = the 6-set, facs INVALID,
  flags ORIGIN_PHYSICAL|TABLE_IS_VERIFIED). The enabled boot then
  proceeds until the F.13 era's `facs-absent` fail-loud sentinel —
  the HONEST boundary: C continues with `acpi_gbl_FACS = NULL`
  (tbutils.c:56 "just continue"), and the downstream NULL-FACS
  accessor legs (hardware sleep enable, waking vector, S4 sig) are
  not modeled; that config is therefore a WIRED-but-partially-
  fail-loud path, never a faked success. `f15a-f32bit` boots
  prove the `cmdline-32bit-fadt` fail-loud leg; `f15a-ver4096`
  (pre-gate-fix image) pinned the 6-table fact endstate=0x6.
