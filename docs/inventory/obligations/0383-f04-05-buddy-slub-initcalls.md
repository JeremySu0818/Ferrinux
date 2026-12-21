- **F.4 — SLUB integration**: boot kmem_caches from buddy pages; the
  first real consumers are F.2's devkmsg + F.3's internals; dentry/
  inode/other cache windows (M-B.14) re-earned from real creation.
  **F.4a/F.4b/F.4c LANDED 2026-12-19** (object alloc core + runtime
  pcp free + alloc-oracle third leg; images 191a5c1b…/a42decd0…,
  matrices f4-a + f4-b 20/20, evidence docs/evidence/
  f4-buddy-obj-runtime-20261219/ + f4c-buddy-obj-alloc-oracle-
  20261219/): the COMPLETE buddy alloc/free surface now exists over
  the REAL page objects (rmqueue_smallest/steal/claim + fallbacks +
  prep_move/move_to_free_list + pcp commit/drain + runtime free with
  the real PageBuddy guard and real CHECK_AT_PREP reset), pinned
  byte-exact against the C oracle by the NEW object dump leg (260
  lines, OBJ-DIFF-PASS) while the count-model leg remains as the
  historical triangle witness. **F.4d LANDED 2026-12-19** (the
  runtime-owner FLIP, image 12d2e51168f7…, matrix f4-d 20/20,
  evidence docs/evidence/f4d-runtime-flip-20261219/): the
  MB11_ALLOC_MODEL static RETIRED from the payload entirely — the
  buddy OBJECT model is the SOLE runtime owner: objfree gained the
  :3000-3010 mt clamp, the pub free_frozen_pages entry (:2975-3020)
  and the FULL free_reserved_pages body (the __free_frozen_pages
  :6556 leg — the initrd pages now enter the buddy through the real
  pcp/drain machine), pfn_in_buddy (walk containment over the REAL
  intrusive lists); the slub/vmalloc/shrinker libs + 7 host fixtures
  run on `&mut BuddyObjModel` (the slub-init oracle leg RE-EARNED:
  DIFF-PASS 1670 — the REAL kmem_cache_init over the OBJECT buddy
  reproduces C byte-exactly); the keyring dual-bookkeeping collapsed
  to the single real transition with object-state gates; the meminfo
  gate contract MIGRATED with recorded rationale, never weakened
  (totalram boot-fold identity vs the live memblock view +
  nr_free<=totalram + the NEW Σ-listed==stat gate; printed nr_free =
  the object NR_FREE_PAGES stat — C's true read); +6 frozen-free
  host cells pinning the C drain semantics (free_pcppages_bulk
  re-reads the map :1525 — the commit clamp steers only the PCP
  list; memmap-init MOVABLE pageblock default). The count model
  stays the oracle-triangle witness (host tests only). The F.4 era
  is COMPLETE (a-d).
- **F.5 — initcall engine + linker-section table** (rust/kernel/
  init): real do_initcalls() levels; silent slots genuinely run their
  (short) functions; announcement windows are progressively replaced
  by real registered initcalls printing only after real success.
  **F.5 LANDED 2026-12-19** (new crate rust/kernel/init {lib}.rs —
  10 host cells; link.ld `.initcall` INIT_CALLS mirror; payload
  global_asm! `.initcall5.init` PREL32 cell registering
  clocksource_done_booting — the L258 window body IS the fs_initcall
  and its print now comes out of the engine walk; do_pre_smp_initcalls
  early-section walk + endstate/cell-encoding gates; evidence
  docs/evidence/f5-initcall-20261219/). **F.5b LANDED 2026-12-19**
  (hpet_late_init — the reference table's fs cell BEFORE
  done_booting's — registered as the engine's first fs cell: L255-257
  print inside the walk, intra-level ORDER gate-pinned by per-cell
  decode; evidence docs/evidence/f5b-hpet-20261219/): the remaining
  announcement windows (pnp L259, acpi_pm L263, NET L264+, ...)
  migrate into the table as their subsystems land (F.8/F.9/F.10/
  F.12); the payload param-table level pass and preemption-count leg
  stay recorded until those eras land.
