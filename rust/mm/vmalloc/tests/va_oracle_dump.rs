// SPDX-License-Identifier: GPL-2.0-only
//! M-B.20e Rust side of the va-wrapper differential: parses the
//! SHARED scenario corpus (tools/oracle/va-wrapper/scenarios.txt) and
//! runs every scenario through the vmalloc crate's wrapper family
//! (the frozen C consumer flow — vmalloc.c:1198-1558/:5407-5447),
//! emitting the canonical dump that the C oracle
//! (tools/oracle/va-wrapper/) must match byte-for-byte (run.sh diffs
//! them).
//!
//! DESIGN BOUNDARY (design rbtree-slice.md §6): the id spaces are
//! identical by construction (the C pool bump + LIFO free stack ≡ the
//! Rust VmapAreaState's alloc_va/free_va); the dump compares the
//! OBSERVABLE state (the tree + the list + the WARN counters). The
//! invariants guard every op on BOTH sides (the C side aborts, the
//! Rust side panics).

use rbtree::NODE_NONE;
use std::env;
use vmalloc::{VmapAreaState, LIST_HEAD};

const CAP: usize = 32;
type S = VmapAreaState<CAP>;

struct Runner {
    s: S,
    vmlist: Vec<(u64, u64)>,
    linked: Vec<bool>,
}

impl Runner {
    fn new() -> Self {
        Self {
            s: S::new(),
            vmlist: Vec::new(),
            linked: vec![false; CAP],
        }
    }

    fn rebuild_linked(&mut self) {
        self.linked = vec![false; CAP];
        let mut n = self.s.tree.first();
        while n != NODE_NONE {
            self.linked[n as usize] = true;
            n = self.s.tree.next(n);
        }
    }

    fn list_walk(&self) -> Vec<u32> {
        let mut out = Vec::new();
        let mut cur = self.s.head.next;
        while cur != LIST_HEAD {
            out.push(cur);
            assert!(out.len() <= CAP, "the list cycle (fail-loud)");
            cur = self.s.areas[cur as usize].list_next;
        }
        out
    }

    fn check(&self) {
        // The red-black suite + the augmented consistency (the same
        // shape as the vmap_area_tests' invariants).
        let root = self.s.tree.root();
        if root != NODE_NONE {
            assert_eq!(
                self.s.tree.color(root),
                rbtree::RB_BLACK,
                "the root is black"
            );
            assert_eq!(self.s.tree.parent(root), NODE_NONE, "the root's parent");
        }
        let mut prev: Option<u64> = None;
        let mut inorder: Vec<u64> = Vec::new();
        let mut n = self.s.tree.first();
        while n != NODE_NONE {
            let a = &self.s.areas[n as usize];
            if let Some(p) = prev {
                assert!(p < a.va_start, "the BST in-order");
            }
            prev = Some(a.va_start);
            inorder.push(a.va_start);
            let p = self.s.tree.parent(n);
            if p != NODE_NONE {
                assert!(
                    self.s.tree.child(p, true) == n || self.s.tree.child(p, false) == n,
                    "the parent link consistency"
                );
            }
            if self.s.tree.is_red(n) {
                assert!(p != NODE_NONE && self.s.tree.is_black(p), "no red-red");
            }
            // The augmented consistency.
            let l = self.s.tree.child(n, true);
            let r = self.s.tree.child(n, false);
            let mut max = a.va_end - a.va_start;
            if l != NODE_NONE {
                max = max.max(self.s.store.subtree[l as usize]);
            }
            if r != NODE_NONE {
                max = max.max(self.s.store.subtree[r as usize]);
            }
            assert_eq!(
                self.s.store.subtree[n as usize], max,
                "the augmented consistency (node {n})"
            );
            n = self.s.tree.next(n);
        }
        // The black height (recursive).
        fn black_h(s: &S, n: u32) -> u32 {
            if n == NODE_NONE {
                return 0;
            }
            let self_black = if s.tree.is_black(n) { 1 } else { 0 };
            let hl = black_h(s, s.tree.child(n, true));
            let hr = black_h(s, s.tree.child(n, false));
            assert_eq!(hl, hr, "the uniform black height");
            self_black + hl
        }
        if root != NODE_NONE {
            black_h(&self.s, root);
        }
        // The list ≡ tree in-order.
        let walk = self.list_walk();
        let list_keys: Vec<u64> = walk
            .iter()
            .map(|&id| self.s.areas[id as usize].va_start)
            .collect();
        assert_eq!(list_keys, inorder, "the list ≡ tree in-order");
        // The list/tree length + the sentinel consistency.
        assert_eq!(walk.len(), inorder.len(), "the list/tree length");
        assert_eq!(
            self.s.head.next,
            *walk.first().unwrap_or(&LIST_HEAD),
            "the head_next"
        );
        assert_eq!(
            self.s.head.prev,
            *walk.last().unwrap_or(&LIST_HEAD),
            "the head_prev"
        );
    }

    fn dump(&self, out: &mut String) {
        let mut n = self.s.tree.first();
        while n != NODE_NONE {
            let a = &self.s.areas[n as usize];
            out.push_str(&format!(
                "D {} {} {} {} {} {}\n",
                n,
                a.va_start,
                a.va_end,
                a.va_end - a.va_start,
                if self.s.tree.is_red(n) { 'R' } else { 'B' },
                self.s.store.subtree[n as usize]
            ));
            n = self.s.tree.next(n);
        }
        // The L line.
        let walk = self.list_walk();
        if walk.is_empty() {
            out.push_str("L -\n");
        } else {
            let ids: Vec<String> = walk.iter().map(|id| id.to_string()).collect();
            out.push_str(&format!("L {}\n", ids.join(",")));
        }
        // The W line (the zalloc counter: the Rust side has none —
        // fail-loud panic ≡ 0 by construction, recorded).
        out.push_str(&format!(
            "W {} {} 0\n",
            self.s.warn_overlap, self.s.warn_unlink_empty
        ));
        // The V line.
        if self.vmlist.is_empty() {
            out.push_str("V -\n");
        } else {
            // The C's V format: idx:size (the addr implied by the
            // corpus order).
            let entries: Vec<String> = self
                .vmlist
                .iter()
                .enumerate()
                .map(|(i, &(_, size))| format!("{i}:{size}"))
                .collect();
            out.push_str(&format!("V {}\n", entries.join(",")));
        }
    }
}

#[test]
fn scenario_corpus_differential_dump() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../tools/oracle/va-wrapper/scenarios.txt"
    );
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path}: {e}"));

    let mut dump = String::new();
    let mut r = Runner::new();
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
                r = Runner::new(); // scenario isolation (both sides)
                n_scenarios += 1;
                dump.push_str(&format!("== S {name}\n"));
            }
            'A' => {
                let mut it = args.split_whitespace();
                let st: u64 = it.next().expect("A start").parse().expect("num");
                let en: u64 = it.next().expect("A end").parse().expect("num");
                dump.push_str(&format!("OP A {st} {en}\n"));
                r.s.alloc_va(st, en);
                r.check();
            }
            'I' => {
                let id: u32 = args.parse().expect("I id");
                dump.push_str(&format!("OP I {id}\n"));
                assert!(!r.linked[id as usize], "I on a linked area");
                r.s.insert_vmap_area_augment(id, NODE_NONE);
                r.rebuild_linked();
                r.check();
            }
            'M' => {
                let id: u32 = args.parse().expect("M id");
                dump.push_str(&format!("OP M {id}\n"));
                assert!(!r.linked[id as usize], "M on a linked area");
                r.s.merge_or_add_vmap_area_augment(id);
                r.rebuild_linked();
                r.check();
            }
            'U' => {
                let id: u32 = args.parse().expect("U id");
                dump.push_str(&format!("OP U {id}\n"));
                assert!(r.linked[id as usize], "U on an unlinked area");
                r.s.unlink_va_augment(id);
                r.rebuild_linked();
                r.check();
            }
            'B' => {
                let mut it = args.split_whitespace();
                let addr: u64 = it.next().expect("B addr").parse().expect("num");
                let size: u64 = it.next().expect("B size").parse().expect("num");
                dump.push_str(&format!("OP B {addr} {size}\n"));
                r.vmlist.push((addr, size));
            }
            'F' => {
                dump.push_str("OP F\n");
                r.s.vmap_init_free_space(&r.vmlist);
                r.rebuild_linked();
                r.check();
            }
            'D' => r.dump(&mut dump),
            other => panic!("unknown tag {other}: {line}"),
        }
    }
    assert!(
        n_scenarios >= 10,
        "the corpus must carry the H + LCG families"
    );

    if let Ok(p) = env::var("FERRINUX_VA_DUMP") {
        std::fs::write(&p, &dump).unwrap_or_else(|e| panic!("write {p}: {e}"));
        eprintln!("wrote {} dump bytes to {p}", dump.len());
    }
}
