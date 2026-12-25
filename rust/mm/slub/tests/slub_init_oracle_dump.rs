// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13d — the SLUB oracle differential (Rust side): parses the
//! SHARED scenario corpus (tools/oracle/slub-init/scenarios.txt) and
//! runs every scenario through the [`slub`] init chain (the M-B.13c
//! transcription), emitting the canonical dump (Q/L/V/N records) that
//! the C oracle (tools/oracle/slub-init/) must match byte-for-byte
//! (run.sh diffs them).
//!
//! DESIGN BOUNDARY: this file is the DUMP MIRROR only — the corpus
//! parsing + the Q/L/V/N emission (the dump format is
//! oracle_main.c harness_dump_*-authoritative). The kernel code itself
//! gets no stubs: the oracle is test-only tooling (design §3.14).
//!
//! Record order (the harness is authoritative):
//!   - L: base_pfn ASCENDING (the harness iterates the pfn table);
//!   - N: cache NAME byte-order (the harness qsort/strcmp; the mirror
//!     String Ord — the slab_caches list order is an internal
//!     artifact, not observable-stable);
//!   - the per-scenario dumps concatenate in corpus order.

use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, PageArena, SectionTable, MIGRATE_UNMOVABLE,
    NR_SECTION_ROOTS, PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA,
};
use memblock::RegionList;
use slub::cache::KmemCacheArgs;
use slub::create::kmem_cache_create;
use slub::flush::slub_cpu_dead;
use slub::free::{kmem_cache_free, kmem_cache_free_bulk};
use slub::geometry::OrderConfig;
use slub::init_chain::kmem_cache_init;
use slub::ksize::ksize;
use slub::rcu::RcuKind;
use slub::sheaf::{
    kmem_cache_alloc, kmem_cache_alloc_bulk, SlubState, GFP_KERNEL, NR_POSSIBLE_CPUS,
    SHEAF_BOOTSTRAP, SHEAF_NONE,
};
use std::env;

/// The host-test buddy instantiation (F.4d: the OBJECT model — the
/// runtime-owner re-anchor; see the fixture below for the layout.
/// The count model's TEST_CAP list-capacity concept is GONE: the
/// object lists are intrusive (unbounded — the oracle's unbounded
/// FIFO shape becomes the SAME shape, no mirror cap to size).
type Model = BuddyObjModel<'static>;

/// Synthetic stable zone-base identity address (the count-fixture
/// convention — links are address-compared, never dereferenced; the
/// arena blocks are REAL — leaked-heap sparse).
const ZONE_BASE: u64 = 0x3000_0000_0000;
const PMD_ALIGN: u64 = 2 << 20;

/// The sparse host backing (the buddy dump-fixture pattern,
/// DELIBERATELY duplicated per test file — witness independence).
/// The page byte window (M-B.22): the slab bytes ARE the buddy page
/// blocks, keyed by address (docs/design/backing-owned-pages.md). The
/// window is leaked zeroed host RAM over the fixture span (the
/// `sparse_backing` caller-pinned pattern) — every pfn this fixture
/// can seed or allocate lands inside it; a miss fail-louds as
/// `SlabError::BackingOutOfRange`.
fn page_window() -> buddy::PageData<'static> {
    buddy::PageData::new(0, Box::leak(vec![0u8; 16 << 20].into_boxed_slice()))
}

fn sparse_backing(memory: &RegionList) -> SectionTable<'static> {
    let max_pfn = memory
        .iter()
        .map(|r| (r.base + r.size) >> 12)
        .max()
        .unwrap_or(0);
    let nsec = max_pfn.div_ceil(PAGES_PER_SECTION).max(1);
    let need = NR_SECTION_ROOTS * 8
        + (nsec as usize + 4) * SECTION_MAP_SIZE as usize
        + (nsec as usize) * 64
        + 65536;
    let mut backing = vec![0u64; need.div_ceil(8) + PMD_ALIGN as usize / 8];
    let raw = backing.as_mut_ptr() as u64;
    let base = (raw + PMD_ALIGN - 1) & !(PMD_ALIGN - 1);
    std::mem::forget(backing);
    // SAFETY (test): leaked buffer, sized `need + 2 MiB`; the roots
    // slice and the bump cursor regions are disjoint; base is
    // 2 MiB-aligned.
    let roots = unsafe { core::slice::from_raw_parts_mut(base as *mut u64, NR_SECTION_ROOTS) };
    let memmaps = Box::leak(vec![MemmapSpan::ZERO; 64].into_boxed_slice());
    let mut cursor = base + (NR_SECTION_ROOTS * 8) as u64;
    let mut alloc = move |size: u64, align: u64, _min: u64| -> u64 {
        cursor = (cursor + align - 1) & !(align - 1);
        let a = cursor;
        cursor += size;
        a
    };
    let mut table = SectionTable::new(roots, memmaps);
    table
        .memblocks_present(memory, &mut alloc)
        .expect("memblocks_present");
    table.sparse_init(memory, &mut alloc).expect("sparse_init");
    table
}

/// The fixture zone's list length (the real intrusive walk).
fn list_len(m: &Model, order: usize, mt: usize) -> usize {
    let mut c = 0usize;
    m.walk_free_list(ZONE_DMA, order, mt, |_| {
        c += 1;
        Ok(())
    })
    .unwrap();
    c
}

/// M-B.13f.3 — the marker ctor (the inode cache's init_once analogue). The
/// ctor is NOT called at creation (only at alloc); its PRESENCE is what the
/// geometry/merge observes (slab_args_unmergeable + the calculate_sizes
/// ctor branch). Mirrors the harness's harness_marker_ctor.
fn harness_marker_ctor(_obj: &mut [u8]) {}

// ---------------------------------------------------------------------------
// Corpus parsing (grammar: scenarios.txt header; oracle_main.c main is
// authoritative — S scenario start, B buddy seed block, I init chain,
// A allocation, F free — the d.2b object-flow family).
// ---------------------------------------------------------------------------

#[derive(Debug)]
enum Rec {
    Seed {
        pfn: u64,
        order: u32,
        mt: u32,
    },
    Init,
    Alloc {
        name: String,
        count: u32,
    },
    /// M-B.22 B5 (the backing verification): `E <name> <count>` — the
    /// EXPECTED-FAILURE alloc (each must return NULL — the buddy-
    /// exhausted `___slab_alloc` NULL, slub.c:3470-3479; the O record
    /// `O E <name> -1` carries the NULL sentinel; a LIVE object panics
    /// the mirror fail-loud — the oracle's discipline mirrored).
    AllocFail {
        name: String,
        count: u32,
    },
    Free {
        index: Option<usize>,
        name: String,
    },
    /// M-B.13f.4a — the BULK family (`G <name> <count>` = bulk alloc,
    /// `H <name> <count>` = bulk free — the stack TOP count objects,
    /// LIFO convention as F).
    AllocBulk {
        name: String,
        count: u32,
    },
    FreeBulk {
        name: String,
        count: u32,
    },
    /// M-B.13f.4b — the size query (`K <name> <count>` = ksize on the
    /// stack TOP count objects — PEEK, no stack mutation; the Z
    /// records in peek order).
    Ksize {
        name: String,
        count: u32,
    },
    /// M-B.23 smp — the lock PRE-HOLD (`P <name> <lock>`, lock ∈
    /// sheaf|barn): the mirror acquires the model lock BEFORE the op —
    /// the simulated holder the pin's trylock fast paths decline
    /// (harness `h_local_lock`/`h_spin_lock` counterpart; already-held
    /// fails loud on both sides).
    Hold {
        name: String,
        lock: String,
    },
    /// M-B.23 smp — the lock RELEASE (`U <name> <lock>`).
    Release {
        name: String,
        lock: String,
    },
    /// M-B.23 smp — the current-cpu switch (`T <cpu>`): the migration
    /// leg — subsequent ops resolve the per-cpu sheaves/locks of the
    /// new current cpu (the pin's `this_cpu_ptr` follows the task).
    SwitchTo {
        cpu: u32,
    },
    /// M-B.24 offline — the `CPUHP_SLUB_DEAD` teardown (`D <cpu>`):
    /// drain the dead cpu's sheaves from EVERY cache (the production
    /// [`slub_cpu_dead`] — the pin's lock-free dead-cpu walk).
    CpuDead {
        cpu: u32,
    },
    /// M-B.24 offline — the kfree_rcu-sheaf promotion SEED
    /// (`R <name> <cpu>`): the FULL spare moves to the rcu_free slot
    /// (the pin's __kfree_rcu_sheaf transition slub.c:6216-6224 —
    /// the family itself is the irq row's, recorded out of slice;
    /// the seed pre-injects its state, the P-hold precedent).
    RcuSeed {
        name: String,
        cpu: u32,
    },
    /// M-B.25 reclaim — the grace-period ADVANCE (`X`): the
    /// production [`slub::rcu::synchronize_rcu`] completes one grace
    /// period and dispatches the queue SNAPSHOT in FIFO order (the
    /// pin's `rcu_do_batch` extraction-then-invoke discipline);
    /// callbacks enqueued by callbacks wait for the next `X`. The
    /// echo `X <n>` carries the dispatched-count snapshot.
    RcuAdvance,
    Reader(bool),
    /// M-B.38 flush — `s <name>`: the kmem_cache_shrink driver
    /// (flush_all drain + __kmem_cache_do_shrink).
    Shrink {
        name: String,
    },
    /// M-B.38 flush — `r`: flush_all_rcu_sheaves (the barrier driver).
    FlushRcuSheaves,
    /// M-B.38 flush — `o`: slab_mem_going_offline_callback.
    MemOffline,
    /// M-B.37 irq — the NOLOCK free (`J <name> <count>`):
    /// `kfree_nolock` on the stack TOP count objects (the H/F LIFO
    /// discipline); the O echo per object (the F shape) + the D
    /// record after EACH object (the fast-vs-deferred transition is
    /// per object).
    NolockFree {
        name: String,
        count: u32,
    },
    /// M-B.37 irq — the kfree_rcu sheaf-batching free (`W <name>
    /// <count>`): `__kfree_rcu_sheaf(s, obj, SLAB_FREE_NOLOCK)`,
    /// the `kfree_call_rcu_nolock` caller minus the vmalloc/
    /// no-slab/NUMA gates. A decline is FATAL (the pin's fallback
    /// is the dead batched-kvfree leg — docs/design/
    /// irq-recheck.md §5).
    RcuSheafFree {
        name: String,
        count: u32,
    },
    /// M-B.37 irq — the scripted interrupt state (`Y <0|1>`) of the
    /// CURRENT cpu: the `irqs_disabled()` source of the
    /// `__kfree_rcu_sheaf` rcu_sheaves defer arm (the harness
    /// `h_irqs_on` counterpart, `CpuState::interrupts_enabled`).
    SetIrqs {
        on: bool,
    },
    /// M-B.37 irq — the irq_work DELIVERY (`M`, no args): the
    /// scripted IRQ exit (the production
    /// [`slub::defer::run_deferred_work`] gate + body); the echo
    /// `M <objs> <sheaves>` carries the per-queue lengths WALKED
    /// BEFORE the body, then the D record.
    IrqDelivery,
    /// M-B.13f.2b — the cache create (`C <name> <size> <flags_hex>`).
    /// M-B.13f.3 — the consumer-cache args (align/ctor/use_freeptr/
    /// freeptr_offset) ride the C record's trailing fields.
    Create {
        name: String,
        size: u32,
        flags: u32,
        align: u32,
        ctor: bool,
        use_freeptr: bool,
        freeptr: u32,
    },
}

fn parse_scenarios(path: &str) -> Vec<Vec<Rec>> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let mut scenarios: Vec<Vec<Rec>> = Vec::new();
    for (lineno, line) in text.lines().enumerate() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let op = parts.next().expect("non-empty record");
        match op {
            "S" => {
                // the scenario start (the name/family) — begins a new
                // scenario.
                scenarios.push(Vec::new());
            }
            "B" => {
                let pfn: u64 = parts
                    .next()
                    .unwrap_or_else(|| panic!("B pfn, line {}", lineno + 1))
                    .parse()
                    .unwrap();
                let order: u32 = parts
                    .next()
                    .unwrap_or_else(|| panic!("B order, line {}", lineno + 1))
                    .parse()
                    .unwrap();
                let mt: u32 = parts
                    .next()
                    .unwrap_or_else(|| panic!("B mt, line {}", lineno + 1))
                    .parse()
                    .unwrap();
                assert!(
                    scenarios.last().is_some(),
                    "B before any S (line {})",
                    lineno + 1
                );
                scenarios
                    .last_mut()
                    .unwrap()
                    .push(Rec::Seed { pfn, order, mt });
            }
            "I" => {
                assert!(
                    scenarios.last().is_some(),
                    "I before any S (line {})",
                    lineno + 1
                );
                scenarios.last_mut().unwrap().push(Rec::Init);
            }
            "A" | "E" => {
                let name = parts
                    .next()
                    .unwrap_or_else(|| panic!("{op} name, line {}", lineno + 1))
                    .to_string();
                let count: u32 = parts
                    .next()
                    .unwrap_or_else(|| panic!("{op} count, line {}", lineno + 1))
                    .parse()
                    .unwrap();
                assert!(
                    scenarios.last().is_some(),
                    "{op} before any S (line {})",
                    lineno + 1
                );
                scenarios.last_mut().unwrap().push(if op == "E" {
                    Rec::AllocFail { name, count }
                } else {
                    Rec::Alloc { name, count }
                });
            }
            "F" | "f" => {
                let name = parts
                    .next()
                    .unwrap_or_else(|| panic!("F name, line {}", lineno + 1))
                    .to_string();
                assert!(
                    scenarios.last().is_some(),
                    "F before any S (line {})",
                    lineno + 1
                );
                let index = (op == "f").then(|| parts.next().expect("f index").parse().unwrap());
                scenarios
                    .last_mut()
                    .unwrap()
                    .push(Rec::Free { name, index });
            }
            "G" | "H" | "K" => {
                // M-B.13f.4a/b — the bulk + size-query records
                // (name + count).
                let name = parts
                    .next()
                    .unwrap_or_else(|| panic!("{op} name, line {}", lineno + 1))
                    .to_string();
                let count: u32 = parts
                    .next()
                    .unwrap_or_else(|| panic!("{op} count, line {}", lineno + 1))
                    .parse()
                    .unwrap();
                assert!(
                    scenarios.last().is_some(),
                    "{op} before any S (line {})",
                    lineno + 1
                );
                let rec = match op {
                    "G" => Rec::AllocBulk { name, count },
                    "H" => Rec::FreeBulk { name, count },
                    _ => Rec::Ksize { name, count },
                };
                scenarios.last_mut().unwrap().push(rec);
            }
            "P" | "U" => {
                // M-B.23 smp — the lock pre-hold / release.
                let name = parts
                    .next()
                    .unwrap_or_else(|| panic!("{op} name, line {}", lineno + 1))
                    .to_string();
                let lock = parts
                    .next()
                    .unwrap_or_else(|| panic!("{op} lock, line {}", lineno + 1))
                    .to_string();
                assert!(
                    lock == "sheaf" || lock == "barn",
                    "{op} lock must be sheaf|barn (line {})",
                    lineno + 1
                );
                assert!(
                    scenarios.last().is_some(),
                    "{op} before any S (line {})",
                    lineno + 1
                );
                scenarios.last_mut().unwrap().push(if op == "P" {
                    Rec::Hold { name, lock }
                } else {
                    Rec::Release { name, lock }
                });
            }
            "T" => {
                // M-B.23 smp — the current-cpu switch (the harness
                // validates against nr_cpu_ids = 4 = the model's
                // NR_POSSIBLE_CPUS).
                let cpu: u32 = parts
                    .next()
                    .unwrap_or_else(|| panic!("T cpu, line {}", lineno + 1))
                    .parse()
                    .unwrap();
                assert!(
                    (cpu as usize) < slub::sheaf::NR_POSSIBLE_CPUS,
                    "T cpu {} >= NR_POSSIBLE_CPUS (line {})",
                    cpu,
                    lineno + 1
                );
                assert!(
                    scenarios.last().is_some(),
                    "T before any S (line {})",
                    lineno + 1
                );
                scenarios.last_mut().unwrap().push(Rec::SwitchTo { cpu });
            }
            "D" => {
                // M-B.24 offline — the cpuhp DEAD callback (D <cpu>).
                let cpu: u32 = parts
                    .next()
                    .unwrap_or_else(|| panic!("D cpu, line {}", lineno + 1))
                    .parse()
                    .unwrap();
                assert!(
                    (cpu as usize) < NR_POSSIBLE_CPUS,
                    "D cpu {} >= NR_POSSIBLE_CPUS (line {})",
                    cpu,
                    lineno + 1
                );
                assert!(
                    scenarios.last().is_some(),
                    "D before any S (line {})",
                    lineno + 1
                );
                scenarios.last_mut().unwrap().push(Rec::CpuDead { cpu });
            }
            "R" => {
                // M-B.24 offline — the rcu_free promotion seed
                // (R <cache> <cpu>).
                let name = parts
                    .next()
                    .unwrap_or_else(|| panic!("{op} name, line {}", lineno + 1))
                    .to_string();
                let cpu: u32 = parts
                    .next()
                    .unwrap_or_else(|| panic!("{op} cpu, line {}", lineno + 1))
                    .parse()
                    .unwrap();
                assert!(
                    (cpu as usize) < NR_POSSIBLE_CPUS,
                    "{op} cpu {} >= NR_POSSIBLE_CPUS (line {})",
                    cpu,
                    lineno + 1
                );
                assert!(
                    scenarios.last().is_some(),
                    "{op} before any S (line {})",
                    lineno + 1
                );
                scenarios
                    .last_mut()
                    .unwrap()
                    .push(Rec::RcuSeed { name, cpu });
            }
            "v" | "u" => scenarios
                .last_mut()
                .expect("reader before S")
                .push(Rec::Reader(op == "v")),
            "X" => {
                // M-B.25 reclaim — the grace-period advance (X,
                // no args).
                assert!(
                    scenarios.last().is_some(),
                    "X before any S (line {})",
                    lineno + 1
                );
                scenarios.last_mut().unwrap().push(Rec::RcuAdvance);
            }
            "J" | "W" => {
                // M-B.37 irq — the NOLOCK free (J) / the kfree_rcu
                // sheaf free (W): name + count (the H discipline).
                let name = parts
                    .next()
                    .unwrap_or_else(|| panic!("{op} name, line {}", lineno + 1))
                    .to_string();
                let count: u32 = parts
                    .next()
                    .unwrap_or_else(|| panic!("{op} count, line {}", lineno + 1))
                    .parse()
                    .unwrap();
                assert!(count > 0, "{op} count 0 (line {})", lineno + 1);
                assert!(
                    scenarios.last().is_some(),
                    "{op} before any S (line {})",
                    lineno + 1
                );
                if op == "J" {
                    scenarios
                        .last_mut()
                        .unwrap()
                        .push(Rec::NolockFree { name, count });
                } else {
                    scenarios
                        .last_mut()
                        .unwrap()
                        .push(Rec::RcuSheafFree { name, count });
                }
            }
            "Y" => {
                // M-B.37 irq — the scripted irq state (Y <0|1>).
                let v: u32 = parts
                    .next()
                    .unwrap_or_else(|| panic!("Y 0|1, line {}", lineno + 1))
                    .parse()
                    .unwrap();
                assert!(v <= 1, "Y needs 0|1, got {v} (line {})", lineno + 1);
                assert!(
                    scenarios.last().is_some(),
                    "Y before any S (line {})",
                    lineno + 1
                );
                scenarios
                    .last_mut()
                    .unwrap()
                    .push(Rec::SetIrqs { on: v == 1 });
            }
            "M" => {
                // M-B.37 irq — the irq_work delivery (no args).
                assert!(
                    scenarios.last().is_some(),
                    "M before any S (line {})",
                    lineno + 1
                );
                scenarios.last_mut().unwrap().push(Rec::IrqDelivery);
            }
            "s" => {
                // M-B.38 flush — the kmem_cache_shrink driver
                // (s <name>).
                let name = parts
                    .next()
                    .unwrap_or_else(|| panic!("s name, line {}", lineno + 1))
                    .to_string();
                assert!(
                    scenarios.last().is_some(),
                    "s before any S (line {})",
                    lineno + 1
                );
                scenarios.last_mut().unwrap().push(Rec::Shrink { name });
            }
            "r" => {
                // M-B.38 flush — flush_all_rcu_sheaves (no args).
                assert!(
                    scenarios.last().is_some(),
                    "r before any S (line {})",
                    lineno + 1
                );
                scenarios.last_mut().unwrap().push(Rec::FlushRcuSheaves);
            }
            "o" => {
                // M-B.38 flush — the mem-offline sweep (no args).
                assert!(
                    scenarios.last().is_some(),
                    "o before any S (line {})",
                    lineno + 1
                );
                scenarios.last_mut().unwrap().push(Rec::MemOffline);
            }
            "C" => {
                let name = parts
                    .next()
                    .unwrap_or_else(|| panic!("C name, line {}", lineno + 1))
                    .to_string();
                let size: u32 = parts
                    .next()
                    .unwrap_or_else(|| panic!("C size, line {}", lineno + 1))
                    .parse()
                    .unwrap();
                // the flags are hex (the harness sscanf %x).
                let flags: u32 = u32::from_str_radix(
                    parts
                        .next()
                        .unwrap_or_else(|| panic!("C flags, line {}", lineno + 1)),
                    16,
                )
                .unwrap();
                // M-B.13f.3 — the trailing consumer-cache args (the
                // harness sscanf %u %u %u %u): align / ctor / use_freeptr
                // / freeptr_offset.
                let align: u32 = parts
                    .next()
                    .unwrap_or_else(|| panic!("C align, line {}", lineno + 1))
                    .parse()
                    .unwrap();
                // the ctor/use_freeptr are 0/1 (the harness sscanf %u —
                // C bool semantics; Rust bool::parse rejects "0"/"1").
                let ctor: bool = parts
                    .next()
                    .unwrap_or_else(|| panic!("C ctor, line {}", lineno + 1))
                    .parse::<u32>()
                    .unwrap()
                    != 0;
                let use_freeptr: bool = parts
                    .next()
                    .unwrap_or_else(|| panic!("C use_freeptr, line {}", lineno + 1))
                    .parse::<u32>()
                    .unwrap()
                    != 0;
                let freeptr: u32 = parts
                    .next()
                    .unwrap_or_else(|| panic!("C freeptr, line {}", lineno + 1))
                    .parse()
                    .unwrap();
                assert!(
                    scenarios.last().is_some(),
                    "C before any S (line {})",
                    lineno + 1
                );
                scenarios.last_mut().unwrap().push(Rec::Create {
                    name,
                    size,
                    flags,
                    align,
                    ctor,
                    use_freeptr,
                    freeptr,
                });
            }
            other => panic!("unknown record '{}' (line {})", other, lineno + 1),
        }
    }
    scenarios
}

// ---------------------------------------------------------------------------
// The scenario run (the init_chain_tests run_chain pattern: the chain
// executes on a worker thread with an explicit stack — the heavy
// frames + the ~470KB SlubState exceed the default test stack).
// ---------------------------------------------------------------------------

fn ref_order_cfg() -> OrderConfig {
    OrderConfig {
        min_order: 0,
        max_order: 3,
        min_objects: 0,
        nr_present_cpus: 4,
        nr_cpu_ids: 4,
    }
}

/// The cache id by name (the registry walk — the harness's
/// slab_caches walk counterpart: the DEAD STATIC slots (ids 0,1) are
/// excluded — the bootstrap copies only join slab_caches, slub.c:8663).
fn cache_id_by_name(state: &SlubState, name: &str) -> u32 {
    for id in 2..state.registry.len() {
        if state.registry.get(id as u32).unwrap().name == name {
            return id as u32;
        }
    }
    panic!("cache not found: {name}");
}

/// The M-B.37 `D` record: the acting cpu's `deferred_percpu_work`
/// state — `<objects_len> <irq_work_pending> <rcu_sheaves_len>`
/// (the harness `harness_dump_D` counterpart; the queue lengths are
/// the modeled llist WALK lengths, the pending flag the pin's own
/// queued state).
fn dpw_record(state: &SlubState) -> String {
    let d = &state.deferred[state.current_cpu];
    format!(
        "D {} {} {}",
        d.pending_len(),
        d.irq_work_queued() as u32,
        d.sheaf_pending_len()
    )
}

/// The seeded model (F.4d: the object model over a 16 MiB
/// single-ZONE_DMA layout, max_low = 0x1000; the mobility gate is
/// FALSE (present 4096 >= PAGEBLOCK_NR_PAGES * MIGRATE_TYPES = 3072
/// — the same fold the count fixture's default encoded). The seed
/// pfns of this file are all < 4096 (the ZONE_DMA span — the B5
/// backing corpus stays inside it too: MAX_DMA_PFN clamps ZONE_DMA
/// at 4096, so a > 16 MiB fixture would split the seed blocks into
/// ZONE_DMA32 and break the single-ZONE_DMA zonelist).
fn seeded_model() -> Model {
    let mut memory = RegionList::new();
    memory.add(0, 16 << 20).unwrap();
    let spans = zone_spans(&memory, 0x1000);
    let arena = PageArena::new(sparse_backing(&memory));
    let mut m = BuddyObjModel::new(ZONE_BASE, arena, page_window(), &spans, false);
    m.memmap_init(&memory, 0x1000).unwrap();
    m.memmap_init_reserved_pages(&RegionList::new(), 0x1000)
        .unwrap();
    m
}

fn run_scenario(recs: Vec<Rec>) -> String {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            let mut model = seeded_model();
            let mut state = SlubState::new();
            let zonelist = [ZONE_DMA];
            let mut banner = String::new();
            // the A/F runner state (the harness counterpart — the
            // LIFO allocation stack; the O records).
            let mut o_lines: Vec<String> = Vec::new();
            let mut stack: Vec<(String, u64)> = Vec::new();
            for rec in recs {
                match rec {
                    Rec::Seed { pfn, order, mt } => {
                        // The object seed (harness apply_initial_lists:
                        // set_buddy_order + tail insert + accounting +
                        // the pageblock-map coherence write).
                        model
                            .oracle_seed_buddy_block(ZONE_DMA, order as usize, mt as usize, pfn)
                            .unwrap();
                    }
                    Rec::Init => {
                        kmem_cache_init(
                            &mut state,
                            &mut model,
                            &zonelist,
                            &ref_order_cfg(),
                            &mut banner,
                        )
                        .unwrap();
                    }
                    Rec::Alloc { name, count } => {
                        let cache_id = cache_id_by_name(&state, &name);
                        for _ in 0..count {
                            let obj = kmem_cache_alloc(
                                &mut state, &mut model, &zonelist, cache_id, GFP_KERNEL,
                            )
                            .unwrap()
                            .expect(
                                "alloc returned NULL (the corpus discipline: the seeds suffice)",
                            );
                            o_lines.push(format!("O A {name} {obj}"));
                            stack.push((name.clone(), obj));
                        }
                    }
                    Rec::AllocFail { name, count } => {
                        // M-B.22 B5 — the harness E: each alloc MUST
                        // return NULL (the graceful buddy-exhaustion
                        // path: both oo and min attempts fail →
                        // `___slab_alloc → None` — the al3 pin); the O
                        // record carries the -1 NULL sentinel.
                        let cache_id = cache_id_by_name(&state, &name);
                        for _ in 0..count {
                            match kmem_cache_alloc(
                                &mut state, &mut model, &zonelist, cache_id, GFP_KERNEL,
                            )
                            .unwrap()
                            {
                                None => o_lines.push(format!("O E {name} -1")),
                                Some(obj) => panic!(
                                    "E {name} returned a LIVE object {obj} (the corpus discipline: the seeds must be exhausted)"
                                ),
                            }
                        }
                    }
                    Rec::Free { name, index } => {
                        let (top_name, obj) = match index {
                            Some(i) => stack.remove(i),
                            None => stack.pop().expect("F with an empty allocation stack"),
                        };
                        assert_eq!(
                            top_name, name,
                            "F {name} — the stack top is a different cache"
                        );
                        let cache_id = cache_id_by_name(&state, &name);
                        kmem_cache_free(&mut state, &mut model, &zonelist, cache_id, obj).unwrap();
                        o_lines.push(format!("O F {name} {obj}"));
                    }
                    Rec::AllocBulk { name, count } => {
                        // M-B.13f.4a — the bulk alloc (the harness G:
                        // kmem_cache_alloc_bulk_noprof; the O records in
                        // p[] order + the stack push in the same order).
                        let cache_id = cache_id_by_name(&state, &name);
                        let mut objs = vec![0u64; count as usize];
                        let ok = kmem_cache_alloc_bulk(
                            &mut state, &mut model, &zonelist, cache_id, GFP_KERNEL, &mut objs,
                        )
                        .unwrap();
                        assert!(
                            ok,
                            "G {name} returned false (the corpus discipline: the seeds suffice)"
                        );
                        for obj in objs {
                            o_lines.push(format!("O A {name} {obj}"));
                            stack.push((name.clone(), obj));
                        }
                    }
                    Rec::FreeBulk { name, count } => {
                        // M-B.13f.4a — the bulk free (the harness H:
                        // the stack TOP count objects, LIFO as F; the O
                        // records in pop order; the free last).
                        let mut objs = Vec::with_capacity(count as usize);
                        for _ in 0..count {
                            let (top_name, obj) = stack
                                .pop()
                                .expect("H with fewer stack objects than the count");
                            assert_eq!(
                                top_name, name,
                                "H {name} — the stack top is a different cache"
                            );
                            objs.push(obj);
                        }
                        for obj in &objs {
                            o_lines.push(format!("O F {name} {obj}"));
                        }
                        let cache_id = cache_id_by_name(&state, &name);
                        kmem_cache_free_bulk(&mut state, &mut model, cache_id, &mut objs).unwrap();
                    }
                    Rec::Ksize { name, count } => {
                        // M-B.13f.4b — the size query (the harness K:
                        // ksize on the stack TOP count objects — PEEK,
                        // no stack mutation; the Z records in peek
                        // order — top first).
                        for c in 0..count {
                            let (top_name, obj) = stack[stack.len() - 1 - c as usize].clone();
                            assert_eq!(
                                top_name, name,
                                "K {name} — the stack entry is a different cache"
                            );
                            let sz = ksize(&state, &model, obj).unwrap();
                            o_lines.push(format!("Z {name} {obj} {sz}"));
                        }
                    }
                    Rec::Hold { name, lock } => {
                        // M-B.23 smp — the pre-hold (the harness P
                        // record): acquire the model lock BEFORE the op
                        // so the production trylock fast paths decline
                        // exactly as the pin's do under contention.
                        // (The barn lock is self-contained — its own
                        // held/irq/preempt fields, the harness plain
                        // spin_lock pre-hold counterpart.)
                        let cache_id = cache_id_by_name(&state, &name);
                        let acquired = if lock == "sheaf" {
                            state.sheaf_locks[cache_id as usize][state.current_cpu]
                                .trylock(&mut state.cpus[state.current_cpu])
                        } else {
                            let barn = &mut state.barns[cache_id as usize];
                            let free = !barn.lock.held;
                            barn.lock.held = true;
                            free
                        };
                        assert!(
                            acquired,
                            "P {name} {lock}: the lock is already held (corpus discipline)"
                        );
                        o_lines.push(format!("P {name} {lock}"));
                    }
                    Rec::Release { name, lock } => {
                        let cache_id = cache_id_by_name(&state, &name);
                        if lock == "sheaf" {
                            state.sheaf_locks[cache_id as usize][state.current_cpu]
                                .unlock(&mut state.cpus[state.current_cpu])
                                .unwrap();
                        } else {
                            let barn = &mut state.barns[cache_id as usize];
                            assert!(
                                barn.lock.held,
                                "U {name} {lock}: the lock is not held"
                            );
                            barn.lock.held = false;
                        }
                        o_lines.push(format!("U {name} {lock}"));
                    }
                    Rec::SwitchTo { cpu } => {
                        // The migration leg (the harness T record —
                        // the frozen code's this_cpu_ptr follows it;
                        // production SlubState::current_cpu).
                        state.current_cpu = cpu as usize;
                        o_lines.push(format!("T {cpu}"));
                    }
                    Rec::CpuDead { cpu } => {
                        // M-B.24 offline — the CPUHP_SLUB_DEAD
                        // teardown through the PRODUCTION caller
                        // (registration: the init chain's step 13;
                        // the unregistered gate stays a flush_tests
                        // pin — every corpus scenario inits first).
                        slub_cpu_dead(&mut state, &mut model, &zonelist, cpu as usize)
                            .unwrap_or_else(|e| panic!("D {cpu}: {e:?}"));
                        o_lines.push(format!("D {cpu}"));
                    }
                    Rec::RcuSeed { name, cpu } => {
                        // The pin's __kfree_rcu_sheaf promotion
                        // branch (slub.c:6216-6224): rcu_free empty +
                        // spare FULL → spare moves to rcu_free (the
                        // harness's identical seed transition — the
                        // family itself is out of slice).
                        let cache_id = cache_id_by_name(&state, &name);
                        let capacity =
                            state.registry.get(cache_id).unwrap().sheaf_capacity;
                        let pcs = &mut state.cache_sheaves[cache_id as usize].percpu
                            [cpu as usize];
                        assert_eq!(
                            pcs.rcu_free,
                            SHEAF_NONE,
                            "R {name} cpu {cpu}: rcu_free busy"
                        );
                        assert_ne!(pcs.spare, SHEAF_NONE, "R {name} cpu {cpu}: no spare");
                        assert_eq!(
                            state.sheaf_pool.get(pcs.spare).unwrap().size,
                            capacity,
                            "R {name} cpu {cpu}: the spare is not full"
                        );
                        pcs.rcu_free = pcs.spare;
                        pcs.spare = SHEAF_NONE;
                        o_lines.push(format!("R {name} {cpu}"));
                    }
                    Rec::Reader(true) => task::rcu_read_lock(),
                    Rec::Reader(false) => task::rcu_read_unlock(),
                    Rec::RcuAdvance => {
                        match slub::rcu::synchronize_rcu(&mut state, &mut model, &zonelist) {
                            Ok(n) => o_lines.push(format!("X {n}")),
                            Err(slub::slab::SlabError::RcuGracePending) => o_lines.push("X -1".into()),
                            Err(e) => panic!("X: synchronize_rcu: {e:?}"),
                        }
                    }
                    Rec::NolockFree { name, count } => {
                        // M-B.37 irq — the harness J: kfree_nolock
                        // on the stack TOP count objects (the H/F
                        // LIFO discipline). The O echo is the
                        // per-object free audit (the F shape); the
                        // D record follows EACH object (the
                        // fast-vs-deferred transition is per
                        // object).
                        let cache_id = cache_id_by_name(&state, &name);
                        for _ in 0..count {
                            let (top_name, obj) = stack
                                .pop()
                                .expect("J with fewer stack objects than the count");
                            assert_eq!(
                                top_name, name,
                                "J {name} — the stack top is a different cache"
                            );
                            o_lines.push(format!("O J {name} {obj}"));
                            slub::defer::kfree_nolock(
                                &mut state,
                                &mut model,
                                &zonelist,
                                cache_id,
                                obj,
                            )
                            .unwrap_or_else(|e| panic!("J {name}: {e:?}"));
                            o_lines.push(dpw_record(&state));
                        }
                    }
                    Rec::RcuSheafFree { name, count } => {
                        // M-B.37 irq — the harness W:
                        // __kfree_rcu_sheaf(s, obj,
                        // SLAB_FREE_NOLOCK) (the
                        // kfree_call_rcu_nolock sheaf leg minus the
                        // vmalloc/no-slab/NUMA gates). A decline is
                        // the pin's defer_kfree_rcu fallback — the
                        // dead batched-kvfree leg (design §5):
                        // fail loud, the harness's abort.
                        let cache_id = cache_id_by_name(&state, &name);
                        for _ in 0..count {
                            let (top_name, obj) = stack
                                .pop()
                                .expect("W with fewer stack objects than the count");
                            assert_eq!(
                                top_name, name,
                                "W {name} — the stack top is a different cache"
                            );
                            o_lines.push(format!("O W {name} {obj}"));
                            let ok = slub::free::__kfree_rcu_sheaf(
                                &mut state,
                                &mut model,
                                &zonelist,
                                cache_id,
                                obj,
                                slub::slab::SLAB_FREE_NOLOCK,
                            )
                            .unwrap_or_else(|e| panic!("W {name}: {e:?}"));
                            assert!(
                                ok,
                                "W {name} — __kfree_rcu_sheaf declined (the defer_kfree_rcu fallback is a dead leg)"
                            );
                            o_lines.push(dpw_record(&state));
                        }
                    }
                    Rec::SetIrqs { on } => {
                        // The op boundary holds no straddling
                        // irqsave section (the harness's
                        // lock-internal masking stays the frozen
                        // code's own).
                        state.cpus[state.current_cpu].interrupts_enabled = on;
                        o_lines.push(format!("Y {}", on as u32));
                    }
                    Rec::IrqDelivery => {
                        // The pin-queue lengths WALKED BEFORE the
                        // body (the observer; the production
                        // delivery carries the pending gate + the
                        // pre-clear), then the echo + the D record.
                        let cpu = state.current_cpu;
                        let objs = state.deferred[cpu].pending_len();
                        let sheaves = state.deferred[cpu].sheaf_pending_len();
                        slub::defer::run_deferred_work(
                            &mut state,
                            &mut model,
                            &zonelist,
                        )
                        .unwrap_or_else(|e| panic!("M: run_deferred_work: {e:?}"));
                        o_lines.push(format!("M {objs} {sheaves}"));
                        o_lines.push(dpw_record(&state));
                    }
                    Rec::Shrink { name } => {
                        // M-B.38 — kmem_cache_shrink through the
                        // PRODUCTION recomposition (flush_all → the
                        // has_pcs_used-gated online-cpu drain →
                        // __kmem_cache_do_shrink). The drain witness:
                        // the online cpus whose slub_flush skip flag
                        // the gate left false (the C harness reads the
                        // same slub_flush slots post-call).
                        let cache_id = cache_id_by_name(&state, &name);
                        let ret = slub::shrink::kmem_cache_shrink(
                            &mut state,
                            &mut model,
                            &zonelist,
                            cache_id,
                        )
                        .unwrap_or_else(|e| panic!("s {name}: {e:?}"));
                        let drained = (0..NR_POSSIBLE_CPUS)
                            .filter(|&c| state.cpu_online[c] && !state.slub_flush[c].skip)
                            .count();
                        o_lines.push(format!("s {name} {ret} {drained}"));
                    }
                    Rec::FlushRcuSheaves => {
                        // Compare callbacks through the barrier position,
                        // excluding the C marker and later enqueues.
                        let before = state.rcu.n_cbs_invoked;
                        slub::flush::flush_all_rcu_sheaves(&mut state, &mut model, &zonelist)
                            .unwrap_or_else(|e| panic!("r: {e:?}"));
                        let dispatched = state.rcu.n_cbs_invoked - before;
                        o_lines.push(format!("r {dispatched}"));
                        o_lines.push(dpw_record(&state));
                    }
                    Rec::MemOffline => {
                        // M-B.38 — slab_mem_going_offline_callback
                        // (EVERY registry cache: online drain + node
                        // shrink; the callback's constant 0).
                        let ret =
                            slub::flush::slab_mem_going_offline_callback(&mut state, &mut model, &zonelist)
                                .unwrap_or_else(|e| panic!("o: {e:?}"));
                        o_lines.push(format!("o {ret}"));
                    }
                    Rec::Create {
                        name,
                        size,
                        flags,
                        align,
                        ctor,
                        use_freeptr,
                        freeptr,
                    } => {
                        // KmemCache.name is &'static str; the scenario name
                        // is a runtime String — leak it (the test-only
                        // bridge; the oracle's name is the harness_rec
                        // char[], valid for the scenario).
                        let name_static: &'static str = Box::leak(name.into_boxed_str());
                        // M-B.13f.3 — the consumer-cache args (the C
                        // record's trailing fields): align/ctor/use_freeptr/
                        // freeptr_offset (the vfs_caches_init geometry).
                        let mut args = KmemCacheArgs::new();
                        args.align = align;
                        if ctor {
                            args.ctor = Some(harness_marker_ctor);
                        }
                        args.use_freeptr_offset = use_freeptr;
                        args.freeptr_offset = freeptr;
                        kmem_cache_create(
                            &mut state,
                            &mut model,
                            &zonelist,
                            &ref_order_cfg(),
                            name_static,
                            size,
                            &args,
                            flags,
                        )
                        .unwrap_or_else(|e| panic!("kmem_cache_create({name_static}): {e:?}"));
                    }
                }
            }
            let mut out = String::new();
            for l in &o_lines {
                out.push_str(l);
                out.push('\n');
            }
            out.push_str(&dump(&state, &model));
            out
        })
        .unwrap()
        .join()
        .unwrap()
}

// ---------------------------------------------------------------------------
// The dump emission (the harness dump format — oracle_main.c
// harness_dump_QV/L/N authoritative).
// ---------------------------------------------------------------------------

fn dump(state: &SlubState, model: &Model) -> String {
    let mut d = String::new();

    // Q: the consumption summary (the slab count + the buddy remainders).
    let mut slab_pfns: Vec<u64> = Vec::new();
    let mut collect = |p: u64| slab_pfns.push(p);
    slub::slabmem::for_each_slab(model, &mut collect);
    d.push_str(&format!(
        "Q {} {} {}\n",
        slab_pfns.len(),
        list_len(model, 0, MIGRATE_UNMOVABLE as usize),
        list_len(model, 1, MIGRATE_UNMOVABLE as usize),
    ));

    // V: the vmstat (unreclaimable/reclaimable bytes).
    d.push_str(&format!(
        "V {} {}\n",
        state.vmstat.unreclaimable_b, state.vmstat.reclaimable_b
    ));

    // L: the slab rows — base_pfn ASCENDING (the harness iterates the
    // pfn table; the memmap walk is ascending — the sort kept for the
    // invariant witness).
    let mut rows: Vec<u64> = slab_pfns;
    rows.sort_unstable();
    for pfn in &rows {
        let name = state
            .registry
            .get(slub::slabmem::cache_id(model, *pfn).unwrap())
            .unwrap()
            .name;
        d.push_str(&format!(
            "L {} {} {} {} {} {} {}\n",
            pfn,
            slub::slabmem::order(model, *pfn).unwrap(),
            slub::slabmem::objects(model, *pfn).unwrap(),
            slub::slabmem::inuse(model, *pfn).unwrap(),
            slub::slabmem::on_partial(model, *pfn).unwrap() as i32,
            name,
            slub::slabmem::freelist_head(model, *pfn).unwrap(),
        ));
    }

    // N: the node lists — cache NAME byte-order (the harness
    // qsort/strcmp; the slab_caches list order is an internal
    // artifact). The surface = the kernel's slab_caches list: the two
    // DEAD STATIC slots (ids 0,1 — the __initdata statics; the
    // bootstrap moved their state to the copies and reset them; the
    // kernel list_adds ONLY the bootstrap copies — slub.c:8663) are
    // excluded. The insert-order invariant (statics first into the
    // fresh registry) is pinned by ic5 (registry.len() == 43,
    // kmem_cache_id == 2).
    let mut n_rows: Vec<(String, usize, u64, u64, Vec<u64>)> = Vec::new();
    for id in 2..state.registry.len() {
        let c = state.registry.get(id as u32).unwrap();
        let lists = &state.node_lists[id];
        let pfns: Vec<u64> = (0..lists.partial_len())
            .map(|i| lists.partial_at(&*model, i).unwrap())
            .collect();
        n_rows.push((
            c.name.to_string(),
            lists.partial_len(),
            lists.nr_slabs,
            lists.total_objects,
            pfns,
        ));
    }
    n_rows.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, nr_partial, nr_slabs, total, pfns) in &n_rows {
        d.push_str(&format!("N {} {} {} {}", name, nr_partial, nr_slabs, total));
        for p in pfns {
            d.push_str(&format!(" {}", p));
        }
        d.push('\n');
    }

    // S: the per-cache sheaf/barn state (M-B.23 smp — the
    // internal-memory-path witness for the lock-contention corpus: a
    // declined trylock leaves the sheaf untouched while the slow path
    // consumes the node lists; the sizes + barn queues expose the
    // route). Format (harness harness_dump_S authoritative):
    //   S <name> (<main> <spare>)×NR_POSSIBLE_CPUS <nr_full> <nr_empty> <partial>
    // -1 = NULL (the mirror's SHEAF_NONE; the bootstrap sheaf reads 0,
    // its capacity-zero static counterpart). Same cache enumeration +
    // name order as N.
    let mut s_rows: Vec<(String, Vec<i32>, usize, usize, u8)> = Vec::new();
    for id in 2..state.registry.len() {
        let c = state.registry.get(id as u32).unwrap();
        let mut slots = Vec::new();
        for pc in state.cache_sheaves[id].percpu.iter() {
            for sh in [pc.main, pc.spare] {
                slots.push(match sh {
                    SHEAF_NONE => -1,
                    SHEAF_BOOTSTRAP => 0,
                    i => state.sheaf_pool.get(i).unwrap().size as i32,
                });
            }
        }
        let b = &state.barns[id];
        s_rows.push((
            c.name.to_string(),
            slots,
            b.nr_full(),
            b.nr_empty(),
            u8::from(b.sheaf_partial != SHEAF_NONE),
        ));
    }
    s_rows.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, slots, nr_full, nr_empty, partial) in &s_rows {
        d.push_str(&format!("S {}", name));
        for s in slots {
            d.push_str(&format!(" {}", s));
        }
        d.push_str(&format!(" {} {} {}\n", nr_full, nr_empty, partial));
    }

    // W: the pending RCU-work FIFO (M-B.24 offline — the handoff
    // ORDER is the slub_cpu_dead registry walk order, newest-first:
    // the walk-order witness; the harness harness_dump_W
    // authoritative). Format: W <cb> <cache-name> <size|pfn>.
    for item in state.rcu.pending(model) {
        let (kind, _gp) = item.unwrap();
        match kind {
            RcuKind::SheafNoBarn(sheaf_id, cache_id) => {
                let name = state.registry.get(cache_id).unwrap().name;
                let size = state.sheaf_pool.get(sheaf_id).unwrap().size;
                d.push_str(&format!("W nobarn {} {}\n", name, size));
            }
            RcuKind::Sheaf(sheaf_id, cache_id) => {
                let name = state.registry.get(cache_id).unwrap().name;
                let size = state.sheaf_pool.get(sheaf_id).unwrap().size;
                d.push_str(&format!("W sheaf {} {}\n", name, size));
            }
            RcuKind::Slab(pfn, cache_id) => {
                let name = state.registry.get(cache_id).unwrap().name;
                d.push_str(&format!("W slab {} {}\n", name, pfn));
            }
        }
    }

    d
}

// ---------------------------------------------------------------------------
// The test.
// ---------------------------------------------------------------------------

#[test]
fn scenario_corpus_differential_dump() {
    let default_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tools/oracle/slub-init/scenarios.txt"
    );
    // M-B.22 B5 (the backing verification harness — tools/oracle/
    // backing/run.sh): a corpus override drives the SAME mirror
    // machinery in generic mode; the golden profile below is the hand
    // derivation of the committed slub-init corpus and applies to it
    // only (the byte-exact oracle diff remains the authority for
    // every corpus).
    let path = env::var("FERRINUX_SLUBINIT_SCENARIOS").unwrap_or_else(|_| default_path.to_string());
    let scenarios = parse_scenarios(&path);
    assert!(!scenarios.is_empty(), "empty scenario corpus");
    let golden = path == default_path;
    let n_scenarios = scenarios.len();

    let mut dump = String::new();
    for sc in scenarios {
        dump.push_str(&run_scenario(sc));
    }

    if golden {
        assert_eq!(n_scenarios, 22, "corpus drift: expected 22 scenarios");

        // Sanity pins INDEPENDENT of the oracle binary (the hand
        // derivations — the ic6 profile; the oracle dump is the authority
        // for the byte-exact comparison; the recorded instance of the
        // M-B.9c precedent: the cross-check caught the earlier slips).
        let d = &dump;
        // Q: 15 slabs consumed; both buddy queues drained (per scenario —
        // the ic6 anchor first).
        assert!(d.starts_with("Q 15 0 0\n"), "{d}");
        // V: the ic6 vmstat (the golden unreclaimable 86016 — the kobject
        // geometry fix); ×9 scenarios (ic6/of1/of2/of3/of4 + cm1 + vs1
        // dentry + vs4 names_cache + vs6 dquot — the merges add no slab).
        // of5 + cm2 + vs3 filp + vb1 + vk1 are 98304 (86016 + 3 o0 slabs ×
        // 4096 — vb1/vk1: the 2 sheaf-charge kmalloc-256 + the vb1c/vk1c
        // slab). vs2 inode / vs5 bfilp / vs7 mnt / vs8 bdev are 94208
        // (86016 + 2 o0 slabs × 4096). of6's is 110592. M-B.13f.4a: vb2
        // 118784 (86016 + 8 × 4096 — the 2 sheaf-charge + the 6 vb2c
        // slabs); vb3 + M-B.13f.4b vk2 are 102400 (86016 + 4 × 4096 —
        // vb3: the 2 sheaf-charge + the vb3c + the kmalloc-64 slab; vk2:
        // the 3 sheaf-charge kmalloc-512 + the vk2c slab).
        assert_eq!(d.matches("V 86016 0\n").count(), 9, "{d}");
        assert!(d.contains("V 98304 0\n"), "{d}");
        assert!(d.contains("V 94208 0\n"), "{d}");
        assert!(d.contains("V 110592 0\n"), "{d}");
        assert!(d.contains("V 118784 0\n"), "{d}");
        assert!(d.contains("V 102400 0\n"), "{d}");
        // L: the 15-slab profile (the ic6 derivation — sorted by pfn);
        // the A/F flows reuse the partial slabs (no new slabs) → ×5 = 75;
        // of5 adds 3 (18) → 93; of6 adds 6 (21) → 114; cm1 +15 (the init
        // slabs — the merge adds none) → 129; cm2 +18 (15 init + the 3
        // create o0 slabs) → 147; vs1 dentry +15 (merged) → 162; vs2
        // inode +17 (15 + 2 o0) → 179; vs3 filp +18 (15 + 3 o0) → 197;
        // vs4 names_cache +15 (merged) → 212; vs5 bfilp +17 (15 + 2 o0) →
        // 229; vs6 dquot +15 (merged) → 244; vs7 mnt +17 (15 + 2 o0) →
        // 261; vs8 bdev +17 (15 + 2 o0) → 278. M-B.13f.4a: vb1 +18 (15 +
        // the 2 sheaf-charge kmalloc-256 + the vb1c slab) → 296; vb2 +23
        // (15 + 2 + the 6 vb2c slabs) → 319; vb3 +19 (15 + 2 + the vb3c +
        // the kmalloc-64 slab) → 338. M-B.13f.4b: vk1 +18 (15 + the 2
        // sheaf-charge kmalloc-256 + the vk1c slab) → 356; vk2 +19 (15 +
        // the 3 sheaf-charge kmalloc-512 + the vk2c slab) → 375.
        assert!(d.contains("L 1000 0 64 41 1 kmem_cache_node 41\n"), "{d}");
        assert!(d.contains("L 1003 0 16 9 1 kmem_cache 9\n"), "{d}");
        assert!(d.contains("L 1007 0 32 24 1 kmalloc-128 24\n"), "{d}");
        assert!(d.contains("L 2010 1 16 5 1 kmalloc-512 5\n"), "{d}");
        assert_eq!(d.matches("\nL ").count(), 375, "{d}");
        // of5 (the order-fallback): the kmalloc-512 order-0 fallback slabs
        // (the oo o1 → min o0 fallback — slub.c:3470-3480).
        assert!(d.contains("L 3000 0 8 8 0 kmalloc-512 -1\n"), "{d}");
        assert!(d.contains("L 3002 0 8 1 1 kmalloc-512 1\n"), "{d}");
        // of6 (the sheaf-capacity crossing): the partial slab 3005 (the
        // free-side residue — inuse 5, partial flag, freelist head 5).
        assert!(d.contains("L 3005 0 8 5 1 kmalloc-512 5\n"), "{d}");
        // N: the 6 populated node_lists + 35 zero-slab caches (the name
        // byte-order — the harness qsort/strcmp match; the 2 dead static
        // slots excluded — the slab_caches surface); ×7 scenarios (41 each)
        // = 287; cm1 +41 (bar merges) → 328; cm2 +42 (foo created) → 370;
        // vs1 dentry +41 (merges) → 411; vs2 inode +42 → 453; vs3 filp
        // +42 → 495; vs4 names_cache +41 (merges) → 536; vs5 bfilp +42 →
        // 578; vs6 dquot +41 (merges) → 619; vs7 mnt +42 → 661; vs8 bdev
        // +42 → 703. M-B.13f.4a: vb1 +42 (vb1c created — 300 unmergeable)
        // → 745; vb2 +42 → 787; vb3 +42 → 829. M-B.13f.4b: vk1 +42 (vk1c
        // created — 300 unmergeable) → 871; vk2 +42 (vk2c created —
        // TYPESAFE_BY_RCU unmergeable) → 913.
        assert!(d.contains("N kmalloc-256 1 2 32 1008\n"), "{d}");
        assert!(d.contains("N kmalloc-512 1 6 96 2010\n"), "{d}");
        assert!(d.contains("N kmem_cache 1 3 48 1003\n"), "{d}");
        assert!(d.contains("N kmem_cache_node 1 1 64 1000\n"), "{d}");
        assert_eq!(d.matches("\nN ").count(), 913, "{d}");
        // M-B.13f.2b (the create path): cm1 (bar 64 merges with kmalloc-64
        // — the reverse walk; NO "bar" in slab_caches) + cm2 (foo 100 — no
        // merge candidate; "foo" in slab_caches, 0 slabs — no allocation).
        assert!(!d.contains("N bar "), "{d}");
        assert!(d.contains("N foo 0 0 0\n"), "{d}");
        // M-B.13f.3 (the vfs_caches_init consumers — the merge observable):
        // the MERGED consumers (NOT in slab_caches): dentry_cache (192,
        // RECLAIM_ACCOUNT → kmalloc-rcl-192), names_cache (192, merge_same
        // 0 → kmalloc-192), dquot (200 → align grows it to 256 →
        // kmalloc-rcl-256). The CREATED consumers (0 slabs — no alloc):
        // inode_cache (ctor), filp/bfilp (TYPESAFE_BY_RCU → NEVER_MERGE),
        // mnt_cache (size 376 — no merge candidate within 8 bytes),
        // bdev_cache (ctor).
        assert!(!d.contains("N dentry_cache "), "{d}");
        assert!(!d.contains("N names_cache "), "{d}");
        assert!(!d.contains("N dquot "), "{d}");
        assert!(d.contains("N inode_cache 0 0 0\n"), "{d}");
        assert!(d.contains("N filp 0 0 0\n"), "{d}");
        assert!(d.contains("N bfilp 0 0 0\n"), "{d}");
        assert!(d.contains("N mnt_cache 0 0 0\n"), "{d}");
        assert!(d.contains("N bdev_cache 0 0 0\n"), "{d}");
        // O: the object-flow derivations (the hand-derived offsets:
        // 1004 idx 8/7 stride 64 = 4112384+512/448; 1005 idx 61 =
        // 4116480+3904; 1003 idx 9 stride 256 = 4108288+2304; 1007 idx
        // 24/25/26 stride 128 = 4124672+3072/3200/3328). The idx-8 count:
        // of1 ×2 (the A×4 first take + the A×2 re-alloc — the LIFO sheaf
        // return) + of3 ×2 (the interleaved re-alloc) + vk1 ×1 (the A×3
        // first take) = 5 (the M-B.13f.4b vk1 addition — the 4 → 5 drift
        // caught by the differential).
        assert_eq!(d.matches("O A kmalloc-64 4112896\n").count(), 5, "{d}");
        assert!(d.contains("O A kmalloc-64 4120384\n"), "{d}");
        assert!(d.contains("O F kmalloc-64 4120384\n"), "{d}");
        assert!(d.contains("O A kmem_cache 4110592\n"), "{d}");
        assert!(d.contains("O F kmem_cache 4110592\n"), "{d}");
        // of4 (the kmalloc-128 flow — the d.3a-trace-2 mismatch case):
        assert!(d.contains("O A kmalloc-128 4127744\n"), "{d}");
        assert!(d.contains("O A kmalloc-128 4128000\n"), "{d}");
        assert!(d.contains("O F kmalloc-128 4127744\n"), "{d}");
        // of5 (the order-fallback): the kmalloc-512 LIFO fallback-slab pops.
        assert!(d.contains("O A kmalloc-512 12296192\n"), "{d}");
        assert!(d.contains("O A kmalloc-512 12290560\n"), "{d}");
        // of6 (the sheaf-capacity crossing): the A×30 spans the o1 2010 +
        // the o0 fallback slabs; the F×30 LIFO-returns them (the replace
        // boundary at the 29th/30th free — pcs->main->size == cap 28).
        assert!(d.contains("O A kmalloc-512 8235520\n"), "{d}");
        assert!(d.contains("O F kmalloc-512 12310016\n"), "{d}");
        // the O count: of1 (10) + of2 (2) + of3 (8) + of4 (6) + of5 (12)
        // + of6 (60) = 98. M-B.13f.4a: vb1 (8+8+4+4 = 24) + vb2 (70+70+
        // 10+10 = 160) + vb3 (6+6+6+2+6 = 26) = 210 → 308. M-B.13f.4b:
        // vk1 (A 3 + G 4 + H 4 + H 3 = 14) + vk2 (G 3 + H 3 = 6) = 20 →
        // 328.
        assert_eq!(d.matches("\nO ").count(), 328, "{d}");
        // M-B.13f.4a — the bulk-family anchors (the hand derivations):
        // vb1 (the bulk cycle — the sheaf LIFO): the G×8 refill (the new
        // vb1c slab 1102 — the idx 0-7 ascending) + the H×8 (the LIFO
        // sheaf push — idx 7 first) + the G×4 (the sheaf tail-take —
        // idx 3,2,1,0 — 4514704/4514400/4514096/4513792) + the H×4 (the
        // LIFO pop — idx 0 first). The vb1c slab (13 objects — the 304
        // stride; the inuse 8 — the sheaf retention).
        assert!(d.contains("L 1102 0 13 8 1 vb1c 8\n"), "{d}");
        assert!(d.contains("N vb1c 1 1 13 1102\n"), "{d}");
        assert!(d.contains("O A vb1c 4513792\n"), "{d}");
        assert!(d.contains("O F vb1c 4515920\n"), "{d}");
        assert!(d.contains("O A vb1c 4514704\n"), "{d}");
        assert!(d.contains("O F vb1c 4513792\n"), "{d}");
        // vb2 (the bulk overflow — the sheaf/batch split): the G×70 (the
        // 6 vb2c slabs 1102-1107) + the H×70 (the sheaf 28 — the 1107×5 +
        // 1106×13 + 1105×10 LIFO prefix — + the __kmem_cache_free_bulk 42
        // — the 1102/1103/1104 full-return + the 1105 partial) + the G×10
        // (the sheaf tail-take — the 1105 idx 12-3) + the H×10 (the LIFO
        // re-push). The vb2c N (the 5 partial slabs — the sheaf-retention
        // span).
        assert!(d.contains("L 1105 0 13 10 1 vb2c 2\n"), "{d}");
        assert!(
            d.contains("N vb2c 5 6 78 1107 1102 1103 1104 1105\n"),
            "{d}"
        );
        assert!(d.contains("O A vb2c 4513792\n"), "{d}");
        assert!(d.contains("O F vb2c 4535488\n"), "{d}");
        // vb3 (the multi-cache bulk — the partial collect + the new slab):
        // the G kmalloc-64×6 (the 1004 idx 6/7 + the 1005 idx 2-5 partial
        // collect) + the G vb3c×6 (the new vb3c slab 1102) + the H vb3c×6
        // (the LIFO sheaf) + the A kmalloc-64×2 (the new slab 1103) + the
        // H kmalloc-64×6 (the LIFO pop — the 1103 idx 0/1 first).
        assert!(d.contains("N kmalloc-64 1 3 192 1103\n"), "{d}");
        assert!(d.contains("N vb3c 1 1 13 1102\n"), "{d}");
        assert!(d.contains("O A kmalloc-64 4112768\n"), "{d}");
        assert!(d.contains("O F kmalloc-64 4517888\n"), "{d}");
        // M-B.13f.4b — the size-query anchors (the hand derivations):
        // vk1 (the s->size branch): the kmalloc-64 → 64 + the vk1c 304
        // stride → 304 (the peek order — top first: the vk1c G pushed
        // idx 0-3 ascending → the Z idx 3-0 descending). vk2 (the
        // TYPESAFE_BY_RCU inuse branch — the relocated freeptr: size 136,
        // inuse 128 → ksize = 128 ≠ 136 — the branch observable).
        assert!(d.contains("L 1102 0 13 4 1 vk1c 4\n"), "{d}");
        assert!(d.contains("N vk1c 1 1 13 1102\n"), "{d}");
        assert!(d.contains("Z kmalloc-64 4112768 64\n"), "{d}");
        assert!(d.contains("Z vk1c 4514704 304\n"), "{d}");
        assert!(d.contains("L 1103 0 30 3 1 vk2c 3\n"), "{d}");
        assert!(d.contains("N vk2c 1 1 30 1103\n"), "{d}");
        assert!(d.contains("Z vk2c 4518160 128\n"), "{d}");
        // the Z count: vk1 (3 + 4) + vk2 (3) = 10.
        assert_eq!(d.matches("\nZ ").count(), 10, "{d}");
    }

    if let Ok(p) = env::var("FERRINUX_SLUBINIT_DUMP") {
        std::fs::write(&p, &dump).unwrap();
    }
}
