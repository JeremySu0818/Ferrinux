// SPDX-License-Identifier: GPL-2.0-only
//! M-B.20d Rust side of the rbtree-aug differential: parses the
//! SHARED scenario corpus (tools/oracle/rbtree-aug/scenarios.txt) and
//! runs every scenario through the rbtree crate primitives + the
//! vmalloc consumer contract (the __link_va augment path —
//! mm/vmalloc.c:1278-1297/:1401-1414), emitting the canonical dump
//! that the C oracle (tools/oracle/rbtree-aug/) must match
//! byte-for-byte (run.sh diffs them).
//!
//! DESIGN BOUNDARY (design rbtree-slice.md §6): the dump side mirrors
//! the frozen C consumer flow on top of the crate primitives; the
//! invariants guard every op on BOTH sides (the C side aborts, the
//! Rust side panics — a violation = corpus/harness bug, never silent).
//! The M op (scalar change + propagate) = the AT7 semantics; the real
//! vmalloc resize path (__merge_or_add_vmap_area) is M-B.20e.

use rbtree::{NODE_NONE, RbAugment, RbTree, RB_BLACK};
use std::env;

const CAP: usize = 64;
type T = RbTree<CAP>;

// ---------------------------------------------------------------------------
// The MAX-shape store (the vmap_area payload side — mirrors the C
// harness's struct vmap_area + the RB_DECLARE_CALLBACKS_MAX
// instantiation vmalloc.c:1086-1087; the store's scalar = the
// va_size analogue, the subtree = subtree_max_size).
// ---------------------------------------------------------------------------

struct MaxStore {
    scalar: [u64; CAP],
    subtree: [u64; CAP],
}

impl MaxStore {
    fn new() -> Self {
        Self {
            scalar: [0; CAP],
            subtree: [0; CAP],
        }
    }
}

impl RbAugment for MaxStore {
    /// `_copy_single` (rbtree_augmented.h:146-150).
    fn copy(&mut self, old: u32, new: u32) {
        self.subtree[new as usize] = self.subtree[old as usize];
    }

    /// `_compute_max` (rbtree_augmented.h:168-186 — the per-node
    /// scalar + the children's augmented values; the exit-stabilized
    /// early return).
    fn compute(&mut self, node: u32, left: u32, right: u32, exit: bool) -> bool {
        let mut max = self.scalar[node as usize];
        if left != NODE_NONE && self.subtree[left as usize] > max {
            max = self.subtree[left as usize];
        }
        if right != NODE_NONE && self.subtree[right as usize] > max {
            max = self.subtree[right as usize];
        }
        if exit && self.subtree[node as usize] == max {
            return true;
        }
        self.subtree[node as usize] = max;
        false
    }
}

// ---------------------------------------------------------------------------
// The fixture (the corpus state — ids sequential, never reused; the
// C side's pool likewise).
// ---------------------------------------------------------------------------

struct Fixture {
    tree: T,
    keys: [u64; CAP],
    store: MaxStore,
    used: u32,
}

impl Fixture {
    fn new() -> Self {
        Self {
            tree: T::new(),
            keys: [0; CAP],
            store: MaxStore::new(),
            used: 0,
        }
    }

    fn alloc(&mut self, key: u64, size: u64) -> u32 {
        assert!(self.used < CAP as u32, "the fixture slot bound");
        let id = self.used;
        self.used += 1;
        self.keys[id as usize] = key;
        self.store.scalar[id as usize] = size;
        self.tree.clear_node(id); // the C contract (RT7 precedent)
        id
    }

    fn key(&self, id: u32) -> u64 {
        self.keys[id as usize]
    }

    /// The lookup (the C find_va compares va_start — the KEY).
    fn find(&self, key: u64) -> u32 {
        let mut n = self.tree.root();
        while n != NODE_NONE {
            let kn = self.key(n);
            if key < kn {
                n = self.tree.child(n, true);
            } else if key > kn {
                n = self.tree.child(n, false);
            } else {
                return n;
            }
        }
        NODE_NONE
    }

    /// The insert (the __link_va augment contract —
    /// mm/vmalloc.c:1278-1297 + :1401-1414).
    fn insert(&mut self, key: u64, size: u64) {
        // The placement walk (find_va_links :1199-1243 — the
        // va_start comparison; strictly-less goes left).
        let mut parent = NODE_NONE;
        let mut left = false;
        let mut n = self.tree.root();
        while n != NODE_NONE {
            if key < self.key(n) {
                parent = n;
                left = true;
                n = self.tree.child(n, true);
            } else {
                parent = n;
                left = false;
                n = self.tree.child(n, false);
            }
        }
        let id = self.alloc(key, size);
        self.tree.link_node(id, parent, left);
        self.tree.insert_augmented(id, &mut self.store);
        // :1294 — the post-insert zeroing (the bottom-up rebuild).
        self.store.subtree[id as usize] = 0;
        // :1409 — augment_tree_propagate_from.
        self.tree.propagate_augmented(&mut self.store, id, NODE_NONE);
    }

    /// The M op (the AT7 semantics — scalar change + propagate).
    fn modify(&mut self, key: u64, newsize: u64) {
        let id = self.find(key);
        assert!(id != NODE_NONE, "modify: {key} not found");
        self.store.scalar[id as usize] = newsize;
        self.tree.propagate_augmented(&mut self.store, id, NODE_NONE);
    }

    /// The erase (the __unlink_va augment contract — :1319-1333).
    fn erase(&mut self, key: u64) {
        let id = self.find(key);
        assert!(id != NODE_NONE, "erase: {key} not found");
        self.tree.erase_augmented(id, &mut self.store);
        self.tree.clear_node(id); // :1332
    }

    /// The replace probe (the synthetic op — rb_replace_node
    /// lib/rbtree.c:541-555 + clear + propagate).
    fn replace(&mut self, victim_key: u64, newsize: u64) {
        let victim = self.find(victim_key);
        assert!(victim != NODE_NONE, "replace: {victim_key} not found");
        let fresh = self.alloc(victim_key, newsize);
        self.tree.replace_node(victim, fresh);
        self.tree.clear_node(victim);
        self.store.subtree[fresh as usize] = 0;
        self.tree.propagate_augmented(&mut self.store, fresh, NODE_NONE);
    }

    // -- the invariants (the C side aborts; this side panics) --

    fn check(&self) {
        check_structure(&self.tree);
        // The augmented consistency (the DEBUG-check shape —
        // vmalloc.c:1347-1372).
        let mut stack = vec![self.tree.root()];
        while let Some(n) = stack.pop() {
            if n == NODE_NONE {
                continue;
            }
            let l = self.tree.child(n, true);
            let r = self.tree.child(n, false);
            let mut max = self.store.scalar[n as usize];
            if l != NODE_NONE {
                max = max.max(self.store.subtree[l as usize]);
            }
            if r != NODE_NONE {
                max = max.max(self.store.subtree[r as usize]);
            }
            assert_eq!(
                self.store.subtree[n as usize], max,
                "the augmented consistency (node {n})"
            );
            if l != NODE_NONE {
                stack.push(l);
            }
            if r != NODE_NONE {
                stack.push(r);
            }
        }
        // The BST in-order strictly increasing.
        let keys = self.inorder();
        for w in keys.windows(2) {
            assert!(w[0] < w[1], "the BST in-order");
        }
    }

    fn inorder(&self) -> Vec<u64> {
        let mut out = Vec::new();
        let mut n = self.tree.first();
        while n != NODE_NONE {
            out.push(self.key(n));
            n = self.tree.next(n);
        }
        out
    }

    // -- the dump (the canonical format — byte-identical vs C) --

    fn dump(&self, out: &mut String) {
        let mut n = self.tree.first();
        while n != NODE_NONE {
            out.push_str(&format!(
                "D {} {} {} {}\n",
                self.key(n),
                self.store.scalar[n as usize],
                if self.tree.is_red(n) { 'R' } else { 'B' },
                self.store.subtree[n as usize]
            ));
            n = self.tree.next(n);
        }
        let f = self.tree.first();
        out.push_str(&format!(
            "F {}\n",
            if f == NODE_NONE {
                "-".to_string()
            } else {
                self.key(f).to_string()
            }
        ));
        let l = self.tree.last();
        out.push_str(&format!(
            "L {}\n",
            if l == NODE_NONE {
                "-".to_string()
            } else {
                self.key(l).to_string()
            }
        ));
        // The postorder walk (rb_first_postorder + rb_next_postorder).
        let mut n = self.tree.first_postorder();
        if n == NODE_NONE {
            out.push_str("P -\n");
        } else {
            let mut parts: Vec<String> = Vec::new();
            while n != NODE_NONE {
                parts.push(self.key(n).to_string());
                n = self.tree.next_postorder(n);
            }
            out.push_str(&format!("P {}\n", parts.join(",")));
        }
        // The N/V probes (key-sorted — the in-order walk; the C
        // format: "N <key>:<next|->" — no space after the colon).
        let mut n = self.tree.first();
        while n != NODE_NONE {
            let nx = self.tree.next(n);
            out.push_str(&format!(
                "N {}:{}\n",
                self.key(n),
                if nx == NODE_NONE {
                    "-".to_string()
                } else {
                    self.key(nx).to_string()
                }
            ));
            n = self.tree.next(n);
        }
        let mut n = self.tree.first();
        while n != NODE_NONE {
            let pv = self.tree.prev(n);
            out.push_str(&format!(
                "V {}:{}\n",
                self.key(n),
                if pv == NODE_NONE {
                    "-".to_string()
                } else {
                    self.key(pv).to_string()
                }
            ));
            n = self.tree.next(n);
        }
    }
}

/// The structural invariant walk (the root-black + the link
/// consistency + the no-red-red + the uniform black height — shared
/// shape with the AT fixture's check_structure).
fn check_structure(t: &T) {
    let root = t.root();
    if root == NODE_NONE {
        return;
    }
    assert_eq!(t.color(root), RB_BLACK, "the root is black");
    assert_eq!(t.parent(root), NODE_NONE, "the root's parent");
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        let p = t.parent(n);
        if p != NODE_NONE {
            assert!(
                t.child(p, true) == n || t.child(p, false) == n,
                "the parent link consistency ({n} via {p})"
            );
        }
        if t.is_red(n) {
            assert!(p != NODE_NONE && t.is_black(p), "no red-red");
        }
        let l = t.child(n, true);
        let r = t.child(n, false);
        if l != NODE_NONE {
            stack.push(l);
        }
        if r != NODE_NONE {
            stack.push(r);
        }
    }
    fn black_h(t: &T, n: u32) -> u32 {
        if n == NODE_NONE {
            return 0;
        }
        let self_black = if t.is_black(n) { 1 } else { 0 };
        let hl = black_h(t, t.child(n, true));
        let hr = black_h(t, t.child(n, false));
        assert_eq!(hl, hr, "the uniform black height");
        self_black + hl
    }
    black_h(t, root);
}

// ---------------------------------------------------------------------------
// The corpus runner (line-streaming; the grammar = scenarios.txt
// header; the C harness oracle_main.c is authoritative).
// ---------------------------------------------------------------------------

#[test]
fn scenario_corpus_differential_dump() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tools/oracle/rbtree-aug/scenarios.txt"
    );
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("read {path}: {e}"));

    let mut dump = String::new();
    let mut f = Fixture::new();
    let mut n_scenarios = 0;

    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let tag = line.as_bytes()[0] as char;
        let args = line[1..].trim_start();
        match tag {
            'S' => {
                let mut it = args.split_whitespace();
                let name = it.next().expect("S name");
                let _family = it.next().expect("S family");
                // Scenario isolation (both sides reset on S).
                f = Fixture::new();
                n_scenarios += 1;
                dump.push_str(&format!("== S {name}\n"));
            }
            'I' => {
                let mut it = args.split_whitespace();
                let k: u64 = it.next().expect("I key").parse().expect("I key num");
                let s: u64 = it.next().expect("I size").parse().expect("I size num");
                dump.push_str(&format!("OP I {k} {s}\n"));
                f.insert(k, s);
                f.check();
            }
            'M' => {
                let mut it = args.split_whitespace();
                let k: u64 = it.next().expect("M key").parse().expect("M key num");
                let s: u64 = it.next().expect("M size").parse().expect("M size num");
                dump.push_str(&format!("OP M {k} {s}\n"));
                f.modify(k, s);
                f.check();
            }
            'E' => {
                let k: u64 = args.parse().expect("E key num");
                dump.push_str(&format!("OP E {k}\n"));
                f.erase(k);
                f.check();
            }
            'R' => {
                let mut it = args.split_whitespace();
                let k: u64 = it.next().expect("R key").parse().expect("R key num");
                let s: u64 = it.next().expect("R size").parse().expect("R size num");
                dump.push_str(&format!("OP R {k} {s}\n"));
                f.replace(k, s);
                f.check();
            }
            'D' => f.dump(&mut dump),
            other => panic!("unknown tag {other}: {line}"),
        }
    }
    assert!(n_scenarios >= 9, "the corpus must carry the H + R families");

    // Sanity assertions independent of the oracle:
    // - the worked-example scenario reproduces the AT7 derivation
    //   (vmalloc.c:1374-1400 — the (c) end state: root 4--6, leaves
    //   1/6).
    assert!(
        dump.contains("D 2 1 R 1\nD 4 2 B 6\nD 8 6 R 6\n"),
        "the worked-example end state missing"
    );
    // - the empty-boundary scenario: the first D emits NO D lines and
    //   the F/L/P empty markers.
    let after_empty = dump.find("== S empty-boundary").expect("scenario");
    let tail = &dump[after_empty..];
    assert!(
        tail.starts_with("== S empty-boundary\nF -\nL -\nP -\n"),
        "the empty-state markers missing: {}",
        &tail[..tail.len().min(80)]
    );

    if let Ok(p) = env::var("FERRINUX_RBTREE_DUMP") {
        std::fs::write(&p, &dump)
            .unwrap_or_else(|e| panic!("write {p}: {e}"));
        eprintln!("wrote {} dump bytes to {p}", dump.len());
    }
}