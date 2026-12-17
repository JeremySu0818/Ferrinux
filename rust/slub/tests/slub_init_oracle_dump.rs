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

use buddy::{BuddyAllocModel, MIGRATE_UNMOVABLE, ZONE_NORMAL};
use slub::geometry::OrderConfig;
use std::env;
use slub::init_chain::kmem_cache_init;
use slub::sheaf::SlubState;

/// The host-test buddy instantiation (the M-B.11d-d TEST_CAP pattern).
const TEST_CAP: usize = 64;
type Model = BuddyAllocModel<TEST_CAP>;

// ---------------------------------------------------------------------------
// Corpus parsing (grammar: scenarios.txt header; oracle_main.c main is
// authoritative — S scenario start, B buddy seed block, I init chain).
// ---------------------------------------------------------------------------

#[derive(Debug)]
enum Rec {
    Seed { pfn: u64, order: u32, mt: u32 },
    Init,
}

fn parse_scenarios(path: &str) -> Vec<Vec<Rec>> {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("read {path}: {e}"));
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

fn run_scenario(recs: Vec<Rec>) -> String {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            let mut model = Model::new();
            model.set_zone_range(ZONE_NORMAL, 0, 0x10000).unwrap();
            let mut state = SlubState::new();
            let zonelist = [ZONE_NORMAL];
            let mut banner = String::new();
            for rec in recs {
                match rec {
                    Rec::Seed { pfn, order, mt } => {
                        model
                            .push_tail(
                                ZONE_NORMAL,
                                order as usize,
                                mt as usize,
                                pfn,
                            )
                            .unwrap();
                        model.seed_pageblock_mt(pfn, mt as u8).unwrap();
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
                }
            }
            dump(&state, &model)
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
    d.push_str(&format!(
        "Q {} {} {}\n",
        state.table.len(),
        model.len(ZONE_NORMAL, 0, MIGRATE_UNMOVABLE as usize),
        model.len(ZONE_NORMAL, 1, MIGRATE_UNMOVABLE as usize),
    ));

    // V: the vmstat (unreclaimable/reclaimable bytes).
    d.push_str(&format!(
        "V {} {}\n",
        state.vmstat.unreclaimable_b, state.vmstat.reclaimable_b
    ));

    // L: the slab rows — base_pfn ASCENDING (the harness iterates the
    // pfn table; the mirror's slot order is insertion order, so sort).
    let mut rows: Vec<(u64, &slub::slab::SlabEntry)> = Vec::new();
    for slot in 0..state.table.slots_used() {
        let e = state.table.entry(slot).unwrap();
        if e.allocated {
            rows.push((e.base_pfn, e));
        }
    }
    rows.sort_by_key(|(pfn, _)| *pfn);
    for (pfn, e) in &rows {
        let name = state.registry.get(e.cache_id).unwrap().name;
        d.push_str(&format!(
            "L {} {} {} {} {} {} {}\n",
            pfn,
            e.order,
            e.objects,
            e.inuse,
            e.on_partial as i32,
            name,
            e.freelist_head,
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
            .map(|i| lists.partial_at(i).unwrap())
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
        d.push_str(&format!(
            "N {} {} {} {}",
            name, nr_partial, nr_slabs, total
        ));
        for p in pfns {
            d.push_str(&format!(" {}", p));
        }
        d.push('\n');
    }

    d
}

// ---------------------------------------------------------------------------
// The test.
// ---------------------------------------------------------------------------

#[test]
fn scenario_corpus_differential_dump() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/oracle/slub-init/scenarios.txt"
    );
    let scenarios = parse_scenarios(path);
    assert!(!scenarios.is_empty(), "empty scenario corpus");
    assert_eq!(scenarios.len(), 1, "corpus drift: expected 1 scenario");

    let mut dump = String::new();
    for sc in scenarios {
        dump.push_str(&run_scenario(sc));
    }

    // Sanity pins INDEPENDENT of the oracle binary (the hand
    // derivations — the ic6 profile; the oracle dump is the authority
    // for the byte-exact comparison; the recorded instance of the
    // M-B.9c precedent: the cross-check caught the earlier slips).
    let d = &dump;
    // Q: 15 slabs consumed; both buddy queues drained.
    assert!(d.starts_with("Q 15 0 0\n"), "{d}");
    // V: the ic6 vmstat (the golden unreclaimable 86016 — the kobject
    // geometry fix).
    assert!(d.contains("V 86016 0\n"), "{d}");
    // L: the 15-slab profile (the ic6 derivation — sorted by pfn).
    assert!(d.contains("L 1000 0 64 41 1 kmem_cache_node 41\n"), "{d}");
    assert!(d.contains("L 1003 0 16 9 1 kmem_cache 9\n"), "{d}");
    assert!(d.contains("L 1007 0 32 24 1 kmalloc-128 24\n"), "{d}");
    assert!(d.contains("L 2010 1 16 5 1 kmalloc-512 5\n"), "{d}");
    assert_eq!(d.matches("\nL ").count(), 15, "{d}");
    // N: the 6 populated node_lists + 35 zero-slab caches (the name
    // byte-order — the harness qsort/strcmp match; the 2 dead static
    // slots excluded — the slab_caches surface).
    assert!(d.contains("N kmalloc-256 1 2 32 1008\n"), "{d}");
    assert!(d.contains("N kmalloc-512 1 6 96 2010\n"), "{d}");
    assert!(d.contains("N kmem_cache 1 3 48 1003\n"), "{d}");
    assert!(d.contains("N kmem_cache_node 1 1 64 1000\n"), "{d}");
    assert_eq!(d.matches("\nN ").count(), 41, "{d}");

    if let Ok(p) = env::var("FERRINUX_SLUBINIT_DUMP") {
        std::fs::write(&p, &dump).unwrap();
    }
}
