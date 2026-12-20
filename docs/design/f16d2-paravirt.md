# F.16d-2 — paravirt era: hypervisor detect (setup.c:1019) + banner (:1269)

Two positions, one era (fixture: QEMU TCG exposes NO hypervisor —
the golden carries no `Hypervisor detected:` line and prints the
bare-hardware banner):

- `init_hypervisor_platform()` — arch/x86/kernel/setup.c:1019,
  hypervisor.c:98-112 (`init_hypervisor_platform` →
  `detect_hypervisor_vendor` :64-85 + `Hypervisor detected: %s`
  print at :81; no pr_fmt in hypervisor.c ⇒ bare). Sits between
  `dmi_setup` (:1011, landed F.16c) and `tsc_early_init` (:1020,
  landed F.6b) — payload slot: between the `f16c_dmi_setup` and
  `f6b_tsc_early_era` call sites in mb5c.
- `x86_init.oem.banner()` — setup.c:1269 → x86_init.c:94
  `default_banner` (paravirt.c:42-46):
  `printk(KERN_INFO "Booting paravirtualized kernel on %s\n",
  pv_info.name)`; fixture `pv_info.name` = `"bare hardware"`
  (paravirt.c:93-94; the Xen-PV `xen_banner` override at
  enlighten_pv.c:1407 is CONFIG_XEN-dead). Lands right after the
  F.16d-1 gap line, before `clocksource: refined-jiffies` —
  golden: L82 (m4096) / L79 (m2048/m512/m256) in the
  timestamp-stripped numbering.

## Pinned fixture-compiled detect table (hypervisor.c:28-47)

Reference build `.config` (builds/defconfig-20261217T021654Z):
`CONFIG_HYPERVISOR_GUEST=y`, `CONFIG_KVM_GUEST=y`; XEN, HYPERV,
JAILHOUSE, ACRN, BHYVE all NOT set. Unconditional entries make the
table: `{ vmware, ms_hyperv, kvm }` — all three `ignore_nopv=false`
(only jailhouse/xen_* set it).

`detect_hypervisor_vendor`: loop, `pri = h->detect()`, STRICT `>`
(ties keep the FIRST); nopv (`early_param`, :55-60) skips all
three (none ignores it).

1. `vmware_platform` (vmware.c:463-484): `boot_cpu_has
   (X86_FEATURE_HYPERVISOR)` ⇒ cpuid 0x40000000, EBX/ECX/EDX ==
   `"VMwareVMware"` ⇒ (eax ≥ 0x40000010 ⇒ hypercall-mode select +
   `pr_info "hypercall mode: 0x%02x"` — sentinel-path rendering
   of mode 0x00) return 0x40000000. ELSE-IF leg
   `dmi_name_in_serial("VMware") && __vmware_platform()` —
   IMPLEMENTED: the DMI half LIVE over `dmi_ident[
   DMI_PRODUCT_SERIAL=9]` with plain-strstr semantics
   (dmi_scan.c:964-971); the hypercall half as the REAL legacy
   port read `inl(0x5658)` (vmware.c:132-137 GETVERSION;
   unassigned under q35 ⇒ 0xffffffff = UINT_MAX ⇒ the honest
   false; the C `ebx == VMWARE_HYPERVISOR_MAGIC` leg is a
   documented model seam — any non-0xffffffff read proceeds to
   the guest-era SENTINEL, never to a fake success).
2. `ms_hyperv_platform` (mshyperv.c:331-362): requires HV bit;
   cpuid 0x40000000: `HYPERV_CPUID_MIN(0x40000006) ≤ eax ≤
   HYPERV_CPUID_MAX(0x4000ffff)` + `"Microsoft Hv"`; then FEATURES
   leaf `HYPERV_CPUID_FEATURES(0x40000004)` `HV_MSR_HYPERCALL_
   AVAILABLE` + `HV_MSR_VP_INDEX_AVAILABLE` (two pr_warn legs
   `x86/hyperv: …MSR not available.`); return 0x40000000.
3. `kvm_detect` (kvm.c:953-956) = `kvm_cpuid_base` (cached,
   :915-932): requires HV bit (else 0); `cpuid_base_hypervisor
   (KVM_SIGNATURE="KVMKVMKVM\0\0\0", 0)` — scan range PINNED:
   `for_each_possible_cpuid_base_hypervisor` = 0x40000000 ..<
   0x40010000 step 0x100 (cpuid/api.h:193-194); leaves==0 ⇒ no
   max-leaf check; returns the base leaf or 0.

X86_FEATURE_HYPERVISOR = CPUID.1:**EDX** bit 31
(`cpuid_leaf(1)`.3 — 3*32+31 in cpufeatures.h).

## Fixture behavior & sentinels

- TCG default CPUID: HV bit CLEAR, no 0x4000xxxx signatures, DMI
  serial has no "VMware" ⇒ all pri=0 ⇒ `h == NULL` ⇒ silent return
  (:1007-1008) ⇒ banner prints `bare hardware`. Gate asserts the
  fixture shape: after the era, the payload's recorded state must
  be `x86_hyper = NONE` + `hypervisor detected` NOT printed + the
  banner line emitted exactly once.
- Any sig match ⇒ C prints `Hypervisor detected: %s` (name from
  the table: `VMware` / `Microsoft Hyper-V` / `KVM` — kvm.c
  `.name` verified at implementation) — the payload renders that
  faithful line FIRST, then `panic_model_f16(b"f16d2-guest-era")`:
  init_platform/guest_late_init/pv_info.name override/paravirt
  patching/asm stealltime are entirely unmodeled (honest out-of-
  model, fail-loud, NOT a silently-skipped leg).
- HV-bit set but no known sig ⇒ C silent, banner bare ⇒ payload
  identical (no sentinel — this IS modeled: native path).
- `nopv` on the real cmdline ⇒ all three fixture detects skipped
  (literal nopv leg; banner stays bare — fully modeled).

## Implementation plan

New `F16D2` section after F.16d-1: `f16d2_detect_hypervisor_vendor
() -> Option<name>` (three literal detects over `cpuid_leaf` +
the DMI-serial leg using `f16c_load_str`-style reads of the
dmi_ident slot; the mshyperv MSR pr_warn arms are guest-era state
probes — rendered faithfully inside the sig-matched path before
the sentinel), `f16d2_init_hypervisor_platform()` (era body: the
detect loop with nopv, print-or-none, state `F16D2_X86_HYPER:
u8` = none/vmware/hyperv/kvm — the guest legs panic, so live
fixture state is always NONE — the static records the outcome;
`hyper.guest_late_init` override state = honest ABSENT, tracked),
`f16d2_oem_banner()` (the banner print + `f16d2-endstate` gate:
banner-emitted-once + hyphen state checks). Call sites: after
`f16c_dmi_setup(zp)` → detect era; after
`f16d1_nosave_and_pci_gap` → banner (before `mb9_zone_model`).
`nopv` parsed via the existing `cmdline_has`-family token walker
(early_param with no value semantics).

## Verification plan

fmt/clippy (zero new warnings)/workspace; spot 4096+2048: banner
line byte-exact once, positioned after the F.16d-1 gap line and
before `clocksource: refined-jiffies`, zero sentinels; reg4096
compare_boot; 8 checker runs; matrix f16d2a (4 geometries).
Golden anchors: m4096 L78 (and same line L75/L75/L76 per geometry
— grep-verify counts).
