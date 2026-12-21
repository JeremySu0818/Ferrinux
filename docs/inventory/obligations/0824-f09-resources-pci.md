- **F.9 — PCI subsystem objects** (rust/drivers/pci): pci_dev/
  pci_bus/resource objects over the EXISTING conf1 layer; BAR
  assignment real; vgaarb + enumeration windows re-earned.
  - **F.9a — resource core** (rust/kernel/resource): **LANDED
    2026-12-19** (host-verified: 17 differential cells over the
    pinned kernel/resource.c tree semantics — request/insert/
    release incl. the __release_resource release_child semantics,
    __insert_resource descent/absorb/partial-bad legs, the
    request_region busy-marker + window-descent machine; crate
    clippy 0 all targets, workspace 841/0). No boot surface yet:
    consumed by F.9b/c. Recorded pending legs: find_next_resource/
    walk family, __adjust_resource, expand_to_fit (CXL),
    release_mem_region_adjustable, muxed retry (condition-
    detected), procfs seq.
  - **F.9b-1 — pci access layer** (rust/drivers/pci access half:
    conf1/conf2 raw ops + ECAM table + pci_arch_init chain):
    **LANDED 2026-12-19** (crate `9a5dc2d` + payload wiring; boot
    matrix f9b1 20/20 on image 54b866cc… — golden lines #1-#3
    (ECAM add / reserved-as-E820 / type-1) re-earned from the live
    objects + end-state gates (ops selectors, port_cf9_safe,
    pcibios_last_bus, per-region MCFG match + bus-offset math,
    ioport_resource conf1 child, event bits zero); 14 host
    differential cells; crate clippy 0; workspace 855/0. Evidence
    docs/evidence/f9b1-access-20261219/. Pending legs panic/event-
    gated: conf2/type-2, $PCI pcbios ops, PCI_HAS_IO_ECS line,
    above-4GB/multi-segment MCFG, late iomem insert).
  - **F.9b-2 — pci objects + scan**: **LANDED 2026-12-19** (crate
    probe half `8255ce1` + payload wiring; boot matrix f9b2b 20/20
    on image 38569bae… — golden #8-#16 re-earned from the LIVE
    pci_create_root_bus/scan/survey (mb36f/mb37f announce models
    retired; #8-#9 + the 20 scan lines render from the crate print
    ring), the .initcall2.init postcore split with LIVE
    bus_is_registered/class_to_subsys gates, f8a/f8b moved to the
    do_basic_setup position, 9 host differential cells, payload
    endstate gates incl. live config readbacks + per-window claim
    trees + re-survey idempotence; workspace 864/0. Evidence
    docs/evidence/f9b2-scan-20261219/). KEY FINDING (found by the
    first f9b2 matrix 17/20): the q35 `_CRS` is NOT memory-size
    invariant (32-bit hole starts at VM RAM top; 64-bit hole is a
    fixed 32GiB window sliding above RAM; docs/design/f9-pci-notes
    .md §10) — the gates now derive those two windows from live
    invariants and ALL FOUR sizes render their own goldens' PCI
    region byte-exactly (31/31 lines per size; the announcement
    model had printed the 2048 geometry everywhere — a deviation
    no era checker compared). Live fact: QEMU e1000 MASKS the
    DEVCTL EXT_TAG write (belief-state pin, notes §8).
  - **F.9c — ACPI host-bridge leg + links + vgaarb** (#4-#7, #10,
    #17, #18) per docs/design/f9-pci-notes.md §4, sub-sequenced
    §9: F.9c-1 root-bridge/_OSC/#10, F.9c-2 pci_link objects
    (#17), F.9c-3 vgaarb objects (#18).
    - **F.9c-1 — AML `_OSC` evaluator + platform/host-bridge
      negotiation + OSC_OWNER**: **LANDED 2026-12-19** (crate half
      `7945c2a`: acpi-parse `exec.rs` minimal-but-real AML evaluator
      over the LIVE parsed namespace (the q35 `_OSC` opcode set;
      everything else explicit AmlBadOpcode/AmlOperandType/
      AmlNotInit/AmlNoReturnValue — no fabricated success) +
      `osc.rs` bus.c/pci_root.c negotiation legs + decode tables +
      mixed-endian guid_parse; 10 host cells anchored on the LIVE
      DSDT fixtures executing the actual 117-byte `_SB_.PCI0._OSC`
      body; pci crate `host_bridge_osc_owner` OSC_OWNER clear-only
      decode + all-native `pci_init_host_bridge` defaults + 1 cell).
      Payload half (this commit): mb36f L177 platform leg (config-
      derived 0x2a7eee mask gate, LIVE `\_SB_` probe, handshake
      silent-Err per bus.c, Ok→out-of-model detection), L185-L187
      negotiate_os_control (live ext-cfg support bit, REQ gate,
      event-driven renders, granted 0x14 + support gates, FADT
      NO_ASPM drift check), L196 from the OSC_OWNER native bits
      with the PME-only state gate; L181/L182 now RENDER from the
      MB36F_USE_CRS/USE_E820 mirrors (pcicfg-drop leg consumes the
      static); GATE_TOKENS += pcie_ports/pcie_aspm. Matrices on
      image e2ad1929…: f9c1 16/20 (the four failures were EXACTLY
      the check_rcu_window [5] 16-line deferred-era model — the
      harness contract was then migrated to the 21-line anchored
      window, strictly stronger) and confirming **f9c1b 20/20**;
      evidence docs/evidence/f9c1-osc-20261219/. All four -m sizes
      render the L176-L198 window byte-exact (incl. the five new
      lines).
    - **F.9c-2 — ACPI pci_link objects (#17)**: **LANDED 2026-12-19**
      (crate half `5d31e79` + payload half, this commit): `link.rs`
      produces the 16 PNP0C0F link OBJECTS from the LIVE parsed DSDT
      (scan-time `_STA` w/ 15 default + !present skip, `check_-
      possible`-faithful `_PRS` walk incl. the fill-at-raw-index
      continue-on-zero hole quirk, strict-0 `get_current`, the
      add()-internal order print→list_add_tail→`_DIS`-status-ignored
      via add_prepare/render/add_finish); `exec.rs` extended per
      f9-pci-notes §11 (NameString calls argc=flags&7, frame-local
      Name/Buffer decls, CreateDWordField byte-offsets, namespace
      Field R/W through caller RegionOps = conf1 `PirqCfgOps`,
      NullName-target And/Or); IQST/IQCR execute LIVE against the
      00:1f.0 PIRQRC registers so all 8 LNKA-H IRQs and the 8 `_DIS`
      bit7 RMWs are VM facts (read-back-gated). 4 host cells on all
      FOUR live fixtures incl. the 16-link census = golden
      L217-L232 + region-access census (24 reads/8 writes); crate
      30/30, clippy 0 both targets. THE WHOLE mb38f ad-hoc
      evaluator (~700 lines) DELETED with it — sentinel now wraps
      genuine AML errors + object gates only. Matrix **f9c2 20/20**
      on image 2b020d66…; evidence
      docs/evidence/f9c2-links-20261219/.
    - **F.9c-3 — vgaarb objects (#18)**: **LANDED 2026-12-19**
      (crate half `a5ee6d6` + payload half, this commit):
      `rust/drivers/pci/src/vgaarb.rs` runs the add-chain LIVE in
      the payload over the MB.37-F enumerated table (pci_is_vga
      class filter on dev->class; owns from LIVE conf1 PCI_COMMAND
      via VgaConf1; the integrated/discrete boot-device legs are
      explicit OutOfModel, the sysfb firmware-default identity is a
      zeropage-framebuffer sentinel — text-mode screen_info gated;
      check_bridge_sharing incl. the root-bus NULL-bridge
      pointer-equality pass), golden #18 rendered from the event
      stream and gated (count/decode_count/nevts/default devfn
      0x08/decodes 0x0f/owns LEGACY_MASK + FRESH PCI_COMMAND
      re-read); the old mb40f ad-hoc window (bus re-walk + local
      iostate strings) DELETED. 8 host cells (live q35 shape,
      non-legacy OOM, bridge-forwarding both ways, second-root-VGA
      flag marking, duplicate, fw-default supersession, strings,
      class filter); pci crate 32/32, clippy 0 both targets.
      Matrix **f9c3 20/20** on image be434b43…; evidence
      docs/evidence/f9c3-vgaarb-20261219/.
