// SPDX-License-Identifier: GPL-2.0-only
//! M-B.20b — the rbtree core pins (design rbtree-slice.md). The
//! expected values are HAND-DERIVED from the frozen baseline
//! (v7.3.9 `d88db0afbbce`): lib/rbtree.c (__rb_insert :84-220 the
//! Case 1/2/3 diagrams; ____rb_erase_color :226-407 the Case 1-4
//! diagrams; rb_erase :440-446; rb_next/prev :480-538; rb_replace_node
//! :541-555; the postorder :580-617) + rbtree.h (rb_link_node :91-96,
//! RB_EMPTY_NODE/CLEAR :31-34, rb_first/last :55-78) +
//! rbtree_augmented.h (RB_RED 0 :191 / RB_BLACK 1 :192, __rb_color
//! pc&1 :197, __rb_erase_augmented :244-344). The C-cases are traced
//! in each pin's comments (the derivation-first discipline).

use rbtree::{
    addr, id_of, NODE_NONE, ADDR_NONE, RbAugment, RbTree, RB_BLACK, RB_RED,
};

const CAP: usize = 32;
type T = RbTree<CAP>;

// ===========================================================================
// RT0: the encoding constants + the round-trip (the module-header
// derivation: addr(NONE) == ADDR_NONE; id_of(ADDR_NONE) == NODE_NONE).
// ===========================================================================

#[test]
fn rt0_encoding() {
    assert_eq!(RB_RED, 0);
    assert_eq!(RB_BLACK, 1);
    assert_eq!(NODE_NONE, 0x3FFF_FFFF);
    assert_eq!(ADDR_NONE, 0xFFFF_FFFC);
    assert_eq!(addr(NODE_NONE), ADDR_NONE);
    assert_eq!(id_of(ADDR_NONE), NODE_NONE);
    // The bit-1-clear invariant (the C 8-aligned nodes' & 3 == 0
    // mirror — pc & !3 ≡ pc & !1 for valid addrs).
    for id in [0u32, 1, 7, 123, CAP as u32 - 1] {
        assert_eq!(addr(id) & 2, 0);
        assert_eq!(id_of(addr(id)), id);
    }
    // The fresh tree (the empty root — RB_EMPTY_ROOT).
    let t = T::new();
    assert!(t.is_empty_root());
    assert_eq!(t.root(), NODE_NONE);
    assert_eq!(t.first(), NODE_NONE);
    assert_eq!(t.last(), NODE_NONE);
    assert_eq!(t.first_postorder(), NODE_NONE);
}

// ===========================================================================
// The keyed fixture (the test-side BST placement — the consumer's
// find_va_links role, mm/vmalloc.c:1199-1243, duplicated here for the
// pins; M-B.20e lands the vmalloc wrapper proper).
// ===========================================================================

struct Fixture {
    tree: T,
    keys: [u32; CAP],
    used: u32,
}

impl Fixture {
    fn new() -> Self {
        Self {
            tree: T::new(),
            keys: [0; CAP],
            used: 0,
        }
    }

    /// Insert `key` (the BST descent — find_va_links' walk; the link
    /// slot = (parent, left); then insert_color — rb_insert_color).
    fn insert(&mut self, key: u32) -> u32 {
        assert!(
            self.used < CAP as u32,
            "the fixture slot bound (fail-loud)"
        );
        let id = self.used;
        self.used += 1;
        self.keys[id as usize] = key;
        // The descent: (parent, left) of the NULL slot.
        let mut parent = NODE_NONE;
        let mut left = false;
        let mut n = self.tree.root();
        while n != NODE_NONE {
            if key < self.keys[n as usize] {
                parent = n;
                left = true;
                n = self.tree.child(n, true);
            } else {
                parent = n;
                left = false;
                n = self.tree.child(n, false);
            }
        }
        self.tree.link_node(id, parent, left);
        self.tree.insert_color(id);
        id
    }

    /// Erase the node holding `key` (the caller's find — the corpus's
    /// lookup role).
    fn erase_key(&mut self, key: u32) {
        let mut n = self.tree.root();
        while n != NODE_NONE {
            let k = self.keys[n as usize];
            if key < k {
                n = self.tree.child(n, true);
            } else if key > k {
                n = self.tree.child(n, false);
            } else {
                self.tree.erase(n);
                return;
            }
        }
        panic!("erase_key: {key} not found");
    }

    /// The in-order key walk (first + next — rbtree.h:55 / rbtree.c:
    /// 480).
    fn inorder(&self) -> Vec<u32> {
        let mut out = Vec::new();
        let mut n = self.tree.first();
        while n != NODE_NONE {
            out.push(self.keys[n as usize]);
            n = self.tree.next(n);
        }
        out
    }

    /// The invariant suite (the red-black properties 1-5 + the link
    /// consistency — checked after EVERY op in RT10).
    fn check_invariants(&self) {
        check_structure(&self.tree);
        // The in-order keys strictly increasing (property: the BST).
        let keys = self.inorder();
        for w in keys.windows(2) {
            assert!(w[0] < w[1], "the BST in-order");
        }
    }
}

/// The structural invariant walk (the root-black + the link
/// consistency + the no-red-red + the uniform black height — no keys
/// needed; shared by the Fixture + the AugFixture).
fn check_structure(t: &T) {
    let root = t.root();
    if root == NODE_NONE {
        return;
    }
    // Property 1: the root is black (property 4's corollary — the
    // insert loop's root case :94-102).
    assert_eq!(t.color(root), RB_BLACK, "the root is black");
    assert_eq!(t.parent(root), NODE_NONE, "the root's parent");
    // The link consistency + no-red-red (the walk — the ID space:
    // child() returns ids, NODE_NONE = empty).
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        // The parent link consistency (every non-root: parent's
        // child field points back).
        let p = t.parent(n);
        if p != NODE_NONE {
            assert!(
                t.child(p, true) == n || t.child(p, false) == n,
                "the parent link consistency ({n} via {p})"
            );
        }
        // No red-red (property 4).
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
    // The black height (recursive — the uniformity at every node
    // ⟺ all leaf paths equal; the NULL leaf = 0).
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

// ===========================================================================
// RT1: the single insert (rb_insert's root case — :94-102: parent NONE
// → set_parent_color(node, NULL, BLACK)).
// ===========================================================================

#[test]
fn rt1_single_insert() {
    let mut f = Fixture::new();
    let id = f.insert(10);
    assert_eq!(id, 0);
    assert_eq!(f.tree.root(), 0);
    assert_eq!(f.tree.color(0), RB_BLACK, "the root case (:94-102)");
    assert_eq!(f.tree.parent(0), NODE_NONE);
    assert_eq!(f.tree.child(0, true), NODE_NONE);
    assert_eq!(f.tree.child(0, false), NODE_NONE);
    assert!(!f.tree.is_empty_node(0));
    assert_eq!(f.tree.first(), 0);
    assert_eq!(f.tree.last(), 0);
    f.check_invariants();
}

// ===========================================================================
// RT2: the second insert (the black parent → break :110-111 — the red
// left child).
// ===========================================================================

#[test]
fn rt2_two_nodes() {
    let mut f = Fixture::new();
    f.insert(10);
    let id = f.insert(5); // 5 < 10 → left of 0
    assert_eq!(id, 1);
    assert_eq!(f.tree.root(), 0);
    assert_eq!(f.tree.color(0), RB_BLACK);
    assert_eq!(f.tree.child(0, true), 1);
    assert_eq!(f.tree.color(1), RB_RED, "the black parent → break");
    assert_eq!(f.tree.parent(1), 0);
    assert_eq!(f.inorder(), vec![5, 10]);
    assert_eq!(f.tree.first(), 1);
    assert_eq!(f.tree.last(), 0);
    f.check_invariants();
}

// ===========================================================================
// RT3: Case 1 — the uncle is red (:115-137 — the color flips; recurse
// at g; the root case re-blackens). Derived: insert 10 (id 0 black
// root), 5 (id 1 red left), 15 (id 2 red right), 7 (id 3: right of 1 —
// parent 1 RED, gparent 0, uncle 2 RED → Case 1: 2/1 BLACK, node = 0,
// parent NONE → 0 BLACK root).
// ===========================================================================

#[test]
fn rt3_case1_uncle_red() {
    let mut f = Fixture::new();
    f.insert(10);
    f.insert(5);
    f.insert(15);
    f.insert(7);
    assert_eq!(f.tree.root(), 0);
    assert_eq!(f.tree.color(0), RB_BLACK, "Case 1 → the root re-black");
    assert_eq!(f.tree.color(1), RB_BLACK, "the flip (:132)");
    assert_eq!(f.tree.color(2), RB_BLACK, "the flip (:131)");
    assert_eq!(f.tree.color(3), RB_RED, "7 stays red under 5");
    assert_eq!(f.inorder(), vec![5, 7, 10, 15]);
    f.check_invariants();
}

// ===========================================================================
// RT4: Case 2+3 — the straight line (:139-182 — the left rotate at
// parent, then the right rotate at gparent). Derived: insert 30 (id 0
// black root), 20 (id 1 red left), 10 (id 2: left of 1 — parent 1 RED,
// gparent 0, uncle NONE black; node != parent->rb_right → Case 2
// skipped; Case 3: rotate(0→1 up): 1 BLACK root, 2 red left, 0 red
// right).
// ===========================================================================

#[test]
fn rt4_case23_straight() {
    let mut f = Fixture::new();
    f.insert(30);
    f.insert(20);
    f.insert(10);
    assert_eq!(f.tree.root(), 1, "the rotation lifts 20");
    assert_eq!(f.tree.color(1), RB_BLACK);
    assert_eq!(f.tree.child(1, true), 2, "10 left");
    assert_eq!(f.tree.child(1, false), 0, "30 right");
    assert_eq!(f.tree.color(2), RB_RED);
    assert_eq!(f.tree.color(0), RB_RED);
    assert_eq!(f.inorder(), vec![10, 20, 30]);
    f.check_invariants();
}

// ===========================================================================
// RT5: the erase cases — (a) the RED leaf (Case 1 rbtree_augmented.h
// :253-268 — the
// rebalance NONE: pc red → no rebalance); (b) the black leaf with a
// black root + a black sibling-less right (Case 2 rbtree.c :261-291 — the
// sibling flip + the root recursion stop).
// ===========================================================================

#[test]
fn rt5_erase_cases() {
    // (a) The RT3 tree; erase 7 (id 3 — the RED leaf).
    let mut f = Fixture::new();
    f.insert(10);
    f.insert(5);
    f.insert(15);
    f.insert(7);
    f.tree.erase(3);
    // Case 1: child NONE; pc = addr(1)|RED → rebalance = NONE (the
    // pc is red — :268).
    assert_eq!(f.tree.root(), 0);
    assert_eq!(f.tree.child(0, true), 1);
    assert_eq!(f.tree.child(0, false), 2);
    assert_eq!(f.tree.child(1, false), NODE_NONE, "3 unlinked");
    assert_eq!(f.inorder(), vec![5, 10, 15]);
    f.check_invariants();

    // (b) The RT3-shaped tree {0 black root; 1 black left; 2 black
    // right} (no 7); erase 5 (id 1 — the black leaf): Case 1 → the
    // rebalance = parent 0 (pc black) → rb_erase_color(0): sibling 2
    // (the mirrored branch — node NONE == id_of(sibling)? no — node
    // NONE ≠ 2 → the LEFT branch... wait: node = NODE_NONE, sibling =
    // 0->rb_right = 2 → node != sibling → the left branch: sibling
    // 2 is BLACK (Case 1 skipped); tmp1 = 2->rb_right = NONE → the
    // Case 2 gate; tmp2 = 2->rb_left = NONE → Case 2: set_parent_
    // color(2, 0, RED); is_red(0)? NO → node = 0; parent = NONE →
    // break. Result: 0 black root, 2 RED right child.
    let mut f = Fixture::new();
    f.insert(10);
    f.insert(5);
    f.insert(15);
    f.tree.erase(1); // key 5
    assert_eq!(f.tree.root(), 0);
    assert_eq!(f.tree.child(0, true), NODE_NONE, "1 unlinked");
    assert_eq!(f.tree.child(0, false), 2);
    assert_eq!(f.tree.color(2), RB_RED, "the Case 2 sibling flip");
    assert_eq!(f.tree.color(0), RB_BLACK);
    assert_eq!(f.inorder(), vec![10, 15]);
    f.check_invariants();
}

// ===========================================================================
// RT6: the iteration (rb_next :480-509 / rb_prev :512-538 — the
// EMPTY-node gate + the climbs; rb_first/last :55-78).
// ===========================================================================

#[test]
fn rt6_iteration() {
    let mut f = Fixture::new();
    f.insert(10);
    f.insert(5);
    f.insert(15);
    // The EMPTY-node gate (:484-485 — RB_EMPTY_NODE → NULL; the C
    // contract: a VALID (cleared) node — the NULL-pointer input is UB,
    // the model fails loud on the out-of-range id).
    f.tree.clear_node(3);
    assert_eq!(f.tree.next(3), NODE_NONE, "the EMPTY gate");
    assert_eq!(f.tree.prev(3), NODE_NONE);
    f.tree.clear_node(3); // restore (the link_node below re-inits)
    // The in-order climb chain on {5, 10, 15} (root 0 = 10; 1 = 5
    // left; 2 = 15 right — all black-parent-red except the root).
    assert_eq!(f.tree.first(), 1);
    assert_eq!(f.tree.last(), 2);
    assert_eq!(f.tree.next(1), 0, "5 → 10 (the parent — no right child)");
    assert_eq!(f.tree.prev(0), 1);
    assert_eq!(f.tree.next(0), 2, "10 → 15 (the right subtree)");
    assert_eq!(f.tree.prev(2), 0);
    assert_eq!(f.tree.next(2), NODE_NONE, "the last node");
    assert_eq!(f.tree.prev(1), NODE_NONE, "the first node");
    // The subtree descent (next with a right child → the leftmost
    // below — :491-495).
    f.insert(7); // 7 → right of 1 (5)
    assert_eq!(f.tree.next(1), 3, "5 → 7 (the right-subtree leftmost)");
    assert_eq!(f.tree.prev(3), 1, "7 → 5");
    assert_eq!(f.inorder(), vec![5, 7, 10, 15]);
    f.check_invariants();
}

// ===========================================================================
// RT7: rb_replace_node (rbtree.c:541-555 — the copy + the reparent +
// the child swap).
// ===========================================================================

#[test]
fn rt7_replace_node() {
    let mut f = Fixture::new();
    f.insert(10); // id 0 (root black)
    f.insert(5); // id 1 (left red)
    f.tree.clear_node(2); // the replacement slot (the C contract: a valid node)
    f.tree.replace_node(0, 2);
    // The test bookkeeping: the key mapping follows the replacement
    // (id 2 inherits id 0's role — the C consumer's payload side).
    f.keys[2] = f.keys[0];
    // *new = *victim (:548): 2 inherits 0's pc (ADDR_NONE|BLACK) +
    // children; 1 reparented to 2; the root slot → 2.
    assert_eq!(f.tree.root(), 2);
    assert_eq!(f.tree.color(2), RB_BLACK);
    assert_eq!(f.tree.child(2, true), 1);
    assert_eq!(f.tree.parent(1), 2);
    // The victim's stale state (the C contract — victim keeps its
    // fields; the tree no longer references it).
    assert_eq!(f.tree.peek(0).parent_color, ADDR_NONE | RB_BLACK);
    f.check_invariants();
}

// ===========================================================================
// RT8: the postorder family (rbtree.c:580-617 — derived on {0 root,
// 1 left, 2 right}: first_postorder = left_deepest(0) = 1; next(1) =
// left_deepest(0.right) = 2; next(2) = parent 0; next(0) = NONE).
// ===========================================================================

#[test]
fn rt8_postorder() {
    let mut f = Fixture::new();
    f.insert(10);
    f.insert(5);
    f.insert(15);
    assert_eq!(f.tree.first_postorder(), 1);
    assert_eq!(f.tree.next_postorder(1), 2);
    assert_eq!(f.tree.next_postorder(2), 0);
    assert_eq!(f.tree.next_postorder(0), NODE_NONE);
    assert_eq!(f.tree.next_postorder(NODE_NONE), NODE_NONE);
}

// ===========================================================================
// RT9: the node-state primitives (RB_CLEAR_NODE rbtree.h:33-34 /
// RB_EMPTY_NODE :31-32 / rb_link_node :91-96 — the pc encoding).
// ===========================================================================

#[test]
fn rt9_node_state() {
    let mut t = T::new();
    t.clear_node(5);
    assert_eq!(t.peek(5).parent_color, addr(5));
    assert!(t.is_empty_node(5));
    // link_node (the root slot — parent NONE).
    t.link_node(0, NODE_NONE, false);
    assert_eq!(t.root(), 0);
    assert_eq!(t.peek(0).parent_color, ADDR_NONE, "the NULL parent");
    assert_eq!(t.peek(0).left, ADDR_NONE);
    assert_eq!(t.peek(0).right, ADDR_NONE);
    // link_node (the child slot — left).
    t.link_node(1, 0, true);
    assert_eq!(t.peek(0).left, addr(1));
    assert_eq!(t.peek(1).parent_color, addr(0));
    assert!(!t.is_empty_node(1));
    // The child slot (right) + the parent NONE overwrite.
    t.link_node(2, 0, false);
    assert_eq!(t.peek(0).right, addr(2));
    t.link_node(3, 1, true);
    assert_eq!(t.peek(1).left, addr(3));
    assert_eq!(t.peek(3).parent_color, addr(1));
    // The clear/link cycle (the EMPTY protocol).
    t.clear_node(3);
    assert!(t.is_empty_node(3));
}

// ===========================================================================
// RT10: the invariant suite over the deterministic sequences (the
// increasing/decreasing/LCG-random inserts + erases — the invariants
// checked after EVERY op; the M-B.20d oracle extends this to the
// byte-level corpus).
// ===========================================================================

/// The deterministic LCG (the corpus discipline — fixed seed).
struct Lcg(u32);
impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        self.0
    }
}

#[test]
fn rt10_invariant_sequences() {
    // (a) The increasing run (the Case 2/3 rotations every insert).
    let mut f = Fixture::new();
    for k in 1..=20u32 {
        f.insert(k * 100);
        f.check_invariants();
    }
    assert_eq!(f.inorder().first(), Some(&100));
    assert_eq!(f.inorder().last(), Some(&2000));

    // (b) The decreasing run (the mirrored rotations).
    let mut f = Fixture::new();
    for k in (1..=20u32).rev() {
        f.insert(k * 100);
        f.check_invariants();
    }
    assert_eq!(f.inorder().last(), Some(&2000));

    // (c) The LCG-random inserts + erases (the distinct keys — the
    // fixture CAP bound: 24 live nodes).
    let mut f = Fixture::new();
    let mut lcg = Lcg(0xFEE1_01D7);
    let mut live: Vec<u32> = Vec::new();
    while live.len() < 24 {
        let k = lcg.next() % 10000;
        if !live.contains(&k) {
            f.insert(k);
            live.push(k);
            f.check_invariants();
        }
    }
    // Erase half (the LCG picks; the invariants after each).
    let mut i = 0;
    while i < live.len() {
        let pick = lcg.next() % live.len() as u32;
        let k = live[pick as usize];
        f.erase_key(k);
        live.remove(pick as usize);
        f.check_invariants();
        i += 1;
    }
    assert_eq!(f.inorder().len(), live.len());
    for w in f.inorder().windows(2) {
        assert!(w[0] < w[1]);
    }
}
// ===========================================================================
// M-B.20c — the augmented layer pins (AT1-AT7; design rbtree-slice.md).
// The MAX shape = the vmalloc instantiation (vmalloc.c:1086-1087 —
// RB_DECLARE_CALLBACKS_MAX, subtree_max_size = max va_size; va_size
// :1071-1074 = va_end - va_start → the test store's per-node scalar).
// The consumer contract per insert (__link_va :1263-1301 the
// augment branch :1280-1294 + insert_vmap_area_augment :1428-1445):
// set the scalar → link → insert_augmented → subtree = 0 (:1294) →
// propagate(start, NONE) (augment_tree_propagate_from :1401-1414).
// The erase contract: erase_augmented (the internal copy/propagate —
// __unlink_va :1319-1333). The _compute_max shape (:168-186) + the stabilized
// early-exit semantics.
// ===========================================================================

/// The MAX-shape test store (the vmap_area payload side: the scalar
/// = va_size analogue; the subtree = subtree_max_size).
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
    /// `_copy_single` (:147-150).
    fn copy(&mut self, old: u32, new: u32) {
        self.subtree[new as usize] = self.subtree[old as usize];
    }

    /// `_compute_max` (:168-186 — the per-node scalar + the children's
    /// augmented values; the exit-stabilized early return).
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

/// The augmented fixture (the consumer contract above).
struct AugFixture {
    tree: T,
    keys: [u32; CAP],
    store: MaxStore,
    used: u32,
}

impl AugFixture {
    fn new() -> Self {
        Self {
            tree: T::new(),
            keys: [0; CAP],
            store: MaxStore::new(),
            used: 0,
        }
    }

    /// The insert with the full consumer contract.
    fn insert(&mut self, key: u64) -> u32 {
        assert!(self.used < CAP as u32, "the fixture slot bound");
        let id = self.used;
        self.used += 1;
        self.keys[id as usize] = key as u32;
        self.store.scalar[id as usize] = key;
        // The descent (the find_va_links walk — the placement).
        let mut parent = NODE_NONE;
        let mut left = false;
        let mut n = self.tree.root();
        while n != NODE_NONE {
            if key < self.store.scalar[n as usize] {
                parent = n;
                left = true;
                n = self.tree.child(n, true);
            } else {
                parent = n;
                left = false;
                n = self.tree.child(n, false);
            }
        }
        self.tree.link_node(id, parent, left);
        self.tree.insert_augmented(id, &mut self.store);
        // :1294 — the post-insert zeroing (the bottom-up rebuild).
        self.store.subtree[id as usize] = 0;
        // :1443 — augment_tree_propagate_from(va).
        self.tree.propagate_augmented(&mut self.store, id, NODE_NONE);
        id
    }

    /// The erase (the __unlink_va contract — erase_augmented).
    fn erase_key(&mut self, key: u64) {
        let mut n = self.tree.root();
        while n != NODE_NONE {
            let k = self.store.scalar[n as usize];
            if key < k {
                n = self.tree.child(n, true);
            } else if key > k {
                n = self.tree.child(n, false);
            } else {
                self.tree.erase_augmented(n, &mut self.store);
                return;
            }
        }
        panic!("erase_key: {key} not found");
    }

    fn inorder(&self) -> Vec<u64> {
        let mut out = Vec::new();
        let mut n = self.tree.first();
        while n != NODE_NONE {
            out.push(self.store.scalar[n as usize]);
            n = self.tree.next(n);
        }
        out
    }

    /// The augmented consistency (the DEBUG-check shape :1347-1372 —
    /// every node: subtree == max(scalar, children's subtrees)) + the
    /// structural invariants.
    fn check(&self) {
        check_structure(&self.tree);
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
        // The BST in-order.
        let keys = self.inorder();
        for w in keys.windows(2) {
            assert!(w[0] < w[1], "the BST in-order");
        }
    }
}

// ---------------------------------------------------------------------------
// AT1: the single insert (the root case — no rotate; the zero+propagate
// contract: subtree = scalar; the second propagate STABILIZES — the
// AT5 exit-true semantics).
// ---------------------------------------------------------------------------

#[test]
fn at1_single_insert_augmented() {
    let mut f = AugFixture::new();
    f.insert(10);
    assert_eq!(f.tree.root(), 0);
    assert_eq!(f.store.subtree[0], 10, "the root = the scalar");
    f.check();
    // AT5 (inline): the stabilized compute — exit-true, no write.
    let mut s = MaxStore::new();
    s.scalar[0] = 10;
    s.subtree[0] = 10;
    assert!(s.compute(0, NODE_NONE, NODE_NONE, true), "the exit-stabilized");
    assert!(!s.compute(0, NODE_NONE, NODE_NONE, false), "the exit-false writes");
    assert_eq!(s.subtree[0], 10);
    // The inconsistent node → exit-true false + the write.
    s.subtree[0] = 3;
    assert!(!s.compute(0, NODE_NONE, NODE_NONE, true), "the inconsistency → false");
    assert_eq!(s.subtree[0], 10, "the write applied");
}

// ---------------------------------------------------------------------------
// AT2: the Case 1 (uncle red — NO rotate hook; the color flips) + the
// multi-level propagate with the early stabilization. Derived: insert
// 10/5/15/7 (ids 0-3; scalars = keys). After 15: subtree = [15, 5, 15]
// (the root stabilized at 15). Insert 7 (id 3): Case 1 → 1/2 BLACK, 3
// RED (no rotation). subtree[3] = 0 + propagate(3): 3 → 7 (write); 1 →
// max(5, 7) = 7 (write); 0 → max(10, 7, 15) = 15 == stored → STABILIZE
// (the partial-propagation semantics — the vmalloc :1374-1400 comment).
// ---------------------------------------------------------------------------

#[test]
fn at2_case1_no_rotate_propagate() {
    let mut f = AugFixture::new();
    f.insert(10);
    f.insert(5);
    f.insert(15);
    assert_eq!(f.store.subtree[0], 15);
    assert_eq!(f.store.subtree[1], 5);
    assert_eq!(f.store.subtree[2], 15);
    f.insert(7);
    // The Case 1 colors (no rotate — the flips only).
    assert_eq!(f.tree.color(0), RB_BLACK);
    assert_eq!(f.tree.color(1), RB_BLACK, "the flip (:132 shape)");
    assert_eq!(f.tree.color(2), RB_BLACK, "the flip (:131 shape)");
    assert_eq!(f.tree.color(3), RB_RED);
    // The propagate results (the derivation above).
    assert_eq!(f.store.subtree[3], 7);
    assert_eq!(f.store.subtree[1], 7, "the mid-level update");
    assert_eq!(f.store.subtree[0], 15, "the root stabilized");
    assert_eq!(f.store.subtree[2], 15);
    assert_eq!(f.inorder(), vec![5, 7, 10, 15]);
    f.check();
}

// ---------------------------------------------------------------------------
// AT3: the rotate hook FIRES (Case 2+3 straight — the _rotate copy +
// compute(false)). Derived: insert 30/20/10 (ids 0/1/2; scalars =
// keys). After 20: subtree[1] = 20; the root stabilized at 30 (the
// "no any modification required" case — :1394-1396). Insert 10:
// Case 3 rotate(old=0, new=1): copy → subtree[1] = subtree[0] = 30;
// compute(0, false) → 30. Then subtree[2] = 0 + propagate(2): 2 → 10;
// 1 → max(20, 10, 30) = 30 == stored (the copy) → STABILIZE. Final:
// subtree = [30, 30, 10]; root 1 black; 2/0 red.
// ---------------------------------------------------------------------------

#[test]
fn at3_rotate_hook_copy() {
    let mut f = AugFixture::new();
    f.insert(30);
    f.insert(20);
    assert_eq!(f.store.subtree[1], 20);
    assert_eq!(f.store.subtree[0], 30, "the root stabilized");
    f.insert(10);
    // The rotation result (RT4's shape).
    assert_eq!(f.tree.root(), 1);
    assert_eq!(f.tree.child(1, true), 2);
    assert_eq!(f.tree.child(1, false), 0);
    // The hook copy (subtree[1] = the old root's 30) + the propagate.
    assert_eq!(f.store.subtree[2], 10, "the leaf fixup");
    assert_eq!(f.store.subtree[1], 30, "the rotate copy");
    assert_eq!(f.store.subtree[0], 30, "the old root recomputed");
    assert_eq!(f.inorder(), vec![10, 20, 30]);
    f.check();
}

// ---------------------------------------------------------------------------
// AT4: the erase Case 2 successor splice (the copy :294 + the
// rebalance-NONE + the propagate skip — parent == successor). Derived:
// tree {0 black root (20); 1 red (10); 2 red (30)}; subtree = [30, 10,
// 30]. Erase key 20 (id 0 — BOTH children → Case 2: successor = 30
// (id 2, the right child — its left is NONE); copy(0→2): subtree[2] =
// 30; the splice: root = 2 (BLACK — the node's pc), 2.left = 1;
// child2 NONE → rebalance = is_black(2-red)? NO → NONE (no
// erase_color); propagate(2, 2) — start == stop → skip. Final: root 2
// black; 1 red left; subtree[2] = 30 (the copied value — correct:
// max(30, 10) = 30).
// ---------------------------------------------------------------------------

#[test]
fn at4_erase_case2_splice() {
    let mut f = AugFixture::new();
    f.insert(20);
    f.insert(10);
    f.insert(30);
    assert_eq!(f.store.subtree[0], 30);
    assert_eq!(f.store.subtree[1], 10);
    assert_eq!(f.store.subtree[2], 30);
    f.erase_key(20);
    assert_eq!(f.tree.root(), 2, "the successor promoted");
    assert_eq!(f.tree.color(2), RB_BLACK, "the node's pc inherited");
    assert_eq!(f.tree.child(2, true), 1);
    assert_eq!(f.store.subtree[2], 30, "the copy (:294)");
    assert_eq!(f.store.subtree[1], 10);
    assert_eq!(f.inorder(), vec![10, 30]);
    f.check();
}

// ---------------------------------------------------------------------------
// AT7: the vmalloc worked example (:1374-1400 — the partial
// propagation). The tree: root (scalar 4) + two leaf children (2 / 8);
// the initial subtrees: root 8, leaves 2/8. (a) The root scalar 4→2:
// propagate(root): max(2, 2, 8) = 8 == stored → STABILIZE immediately
// ("no any modification required"). (b) The left leaf 2→1: leaf → 1
// (write); root: max(4, 1, 8) = 8 == stored → stabilize ("updated
// only"). (c) The right leaf 8→6: leaf → 6 (write); root: max(4, 1, 6)
// = 6 ≠ 8 → root → 6 ("parent node becomes 4--6"); stop (root).
// ---------------------------------------------------------------------------

#[test]
fn at7_worked_example_partial_propagation() {
    // The tree built directly (the root + two leaf children — the
    // consumer contract per link).
    let mut f = AugFixture::new();
    // (The keys are arbitrary distinct — the scalars drive the pins.)
    f.store.scalar[0] = 4;
    f.tree.link_node(0, NODE_NONE, false);
    f.tree.insert_augmented(0, &mut f.store);
    f.store.subtree[0] = 0;
    f.tree.propagate_augmented(&mut f.store, 0, NODE_NONE);
    f.store.scalar[1] = 2;
    f.tree.link_node(1, 0, true);
    f.tree.insert_augmented(1, &mut f.store);
    f.store.subtree[1] = 0;
    f.tree.propagate_augmented(&mut f.store, 1, NODE_NONE);
    f.store.scalar[2] = 8;
    f.tree.link_node(2, 0, false);
    f.tree.insert_augmented(2, &mut f.store);
    f.store.subtree[2] = 0;
    f.tree.propagate_augmented(&mut f.store, 2, NODE_NONE);
    f.used = 3; // (the scalars drive the pins — the keys array unused)
    // The initial state: root 8; leaves 2/8.
    assert_eq!((f.store.subtree[0], f.store.subtree[1], f.store.subtree[2]), (8, 2, 8));

    // (a) The root scalar 4→2: stabilize at the root (no write).
    f.store.scalar[0] = 2;
    f.tree.propagate_augmented(&mut f.store, 0, NODE_NONE);
    assert_eq!((f.store.subtree[0], f.store.subtree[1], f.store.subtree[2]), (8, 2, 8), "(a) unchanged");

    // (b) The left leaf 2→1: the leaf updates; the root stabilizes.
    f.store.scalar[1] = 1;
    f.tree.propagate_augmented(&mut f.store, 1, NODE_NONE);
    assert_eq!((f.store.subtree[0], f.store.subtree[1], f.store.subtree[2]), (8, 1, 8), "(b) the leaf only");

    // (c) The right leaf 8→6: the leaf + the root update.
    f.store.scalar[2] = 6;
    f.tree.propagate_augmented(&mut f.store, 2, NODE_NONE);
    assert_eq!((f.store.subtree[0], f.store.subtree[1], f.store.subtree[2]), (6, 1, 6), "(c) the root 4--6");
}

// ---------------------------------------------------------------------------
// AT6: the LCG invariant suite (the insert + erase sequences with the
// augmented consistency after EVERY op — the DEBUG-check shape; the
// M-B.20d oracle extends this to the byte-level corpus).
// ---------------------------------------------------------------------------

#[test]
fn at6_augmented_invariant_sequences() {
    // (a) The increasing run.
    let mut f = AugFixture::new();
    for k in 1..=16u64 {
        f.insert(k * 100);
        f.check();
    }
    assert_eq!(f.inorder().first(), Some(&100));
    assert_eq!(f.inorder().last(), Some(&1600));

    // (b) The decreasing run.
    let mut f = AugFixture::new();
    for k in (1..=16u64).rev() {
        f.insert(k * 100);
        f.check();
    }

    // (c) The LCG-random inserts + erases (the distinct keys).
    let mut f = AugFixture::new();
    let mut lcg = Lcg(0xA1D7_0001);
    let mut live: Vec<u64> = Vec::new();
    while live.len() < 20 {
        let k = (lcg.next() % 10000) as u64;
        if !live.contains(&k) {
            f.insert(k);
            live.push(k);
            f.check();
        }
    }
    let mut i = 0;
    while i < live.len() {
        let pick = (lcg.next() % live.len() as u32) as usize;
        let k = live[pick];
        f.erase_key(k);
        live.remove(pick);
        f.check();
        i += 1;
    }
    assert_eq!(f.inorder().len(), live.len());
}

