#![no_std]
#![forbid(unsafe_code)]

//! Ferrinux in-tree Rust red-black tree core (design `docs/design/
//! rbtree-slice.md` M-B.20b — the vmalloc free-space unlock).
//!
//! Baseline-semantics mirror of `lib/rbtree.c` + `include/linux/
//! rbtree{,_types,_augmented}.h` (frozen tree v7.3.9 `d88db0afbbce`),
//! used by the vmalloc slice (the free-area augmented tree — M-B.20c/e)
//! and the kernel's rbtree consumers.
//!
//! # The node model (open item (iii) RESOLVED — design rbtree-slice.md)
//!
//! The payload has no heap: the C pointer graph maps to the crate's
//! INDEX space (the slab crate's index-space freelist precedent —
//! §3.13 point 8). Encoding (the C pointer → model field):
//!
//! - a node "address" = `id << 2` (C nodes are 8-aligned — `addr & 3`
//!   == 0 mirrors `node & 3 == 0`; bit 1 stays clear so C's
//!   `pc & ~3` parent mask ≡ the model's `pc & !3`);
//! - `parent_color` (pc) = `addr(parent) | color` — C: `(unsigned
//!   long)p + color` (rbtree_augmented.h:203-211); color = bit 0
//!   (`__rb_color(pc) = pc & 1` :197 — RB_RED 0 :191 / RB_BLACK 1
//!   :192);
//! - children = `addr(child)` or `ADDR_NONE` — C: pointer or NULL;
//! - `NODE_NONE` = `u32::MAX >> 2` = 0x3FFFFFFF — the round-trip
//!   invariant `id_of(addr(NONE)) == NONE` (`ADDR_NONE` =
//!   `NONE << 2` = 0xFFFFFFFC; C's NULL ↔ `ADDR_NONE`);
//! - `RB_EMPTY_NODE` (rbtree.h:31-32 — `pc == (unsigned long)node`)
//!   ↔ `pc == addr(id)`; `RB_CLEAR_NODE` (:33-34) ↔ pc = addr(id);
//! - the C `struct rb_node **link` slot ↔ the (parent, left) pair —
//!   the bijection: find_va_links (mm/vmalloc.c:1206-1210) sets parent
//!   NULL ⟺ the root slot, else the deepest node's left/right slot.
//!
//! The topology lives in the crate's fixed array (CAP generic — the
//! [`buddy`] ALLOC_LIST_CAP / slab TEST_CAP precedent); the consumer's
//! node PAYLOAD (va_start/va_end/list/subtree_max_size) lives
//! consumer-side (the object identity — the vmalloc crate maps objects
//! to node ids).
//!
//! # Fail-loud bounds policy
//!
//! The C code trusts the caller (out-of-range node = UB). The model
//! PANICS on an out-of-range id (the fail-loud discipline — a model
//! violation, never silent corruption).
//!
//! # The augmentation hook (M-B.20c — recorded)
//!
//! C's `__rb_insert`/`____rb_erase_color` take an `augment_rotate`
//! function pointer; `rb_insert_color`/`rb_erase` pass the empty
//! `dummy_rotate` (lib/rbtree.c:424-437 — "we want to be able to
//! inline and eliminate the dummy_rotate callback there" :222-224).
//! The CORE lands the loops with the hook points as recorded no-ops
//! (the structural faithfulness); M-B.20c parameterizes them (the
//! `rb_augment_callbacks` {copy, rotate, propagate} — rbtree_
//! augmented.h:29-30 — + the RB_DECLARE_CALLBACKS/_MAX shapes).
//!
//! # Deferred (design rbtree-slice.md §3 — recorded)
//!
//! `rb_replace_node_rcu` (lib/rbtree.c:558 — the RCU variant; no
//! RCU consumer in the slice), the `rb_node_linked` family (:449 +
//! rbtree.h:250-285 — no vmalloc consumer), `rb_root_cached` /
//! `rb_*_cached` (rbtree.h:138-175 — no in-slice consumer), the
//! `rb_add*` search-insert helpers (rbtree.h:180-285 — the consumers
//! implement their own search cores — find_va_links is the vmalloc
//! one, M-B.20e).

// ---------------------------------------------------------------------------
// The constants (rbtree_augmented.h:191-192 + the model encoding).
// ---------------------------------------------------------------------------

/// `RB_RED` (rbtree_augmented.h:191 — `__rb_is_red(pc) = !(pc & 1)`
/// :199 → RED = bit0 clear).
pub const RB_RED: u32 = 0;

/// `RB_BLACK` (rbtree_augmented.h:192 — `__rb_is_black(pc) = pc & 1`
/// :198).
pub const RB_BLACK: u32 = 1;

/// `NODE_NONE` — the model's no-node sentinel (the C NULL at the API
/// level). The round-trip: `addr(NODE_NONE) == ADDR_NONE` and
/// `id_of(ADDR_NONE) == NODE_NONE`.
pub const NODE_NONE: u32 = u32::MAX >> 2; // 0x3FFFFFFF

/// `ADDR_NONE` — the encoded NONE in the pc/child fields (the C NULL
/// pointer slot value).
pub const ADDR_NONE: u32 = NODE_NONE << 2; // 0xFFFFFFFC

/// The node "address" of `id` (the C pointer analogue — `id << 2`;
/// bit 1 clear mirrors the 8-aligned C nodes' `& 3 == 0`).
#[inline]
pub const fn addr(id: u32) -> u32 {
    id << 2
}

/// The node id of an address (the C `(ptr)` cast analogue).
#[inline]
pub const fn id_of(a: u32) -> u32 {
    a >> 2
}

// ---------------------------------------------------------------------------
// The node (rbtree_types.h:6-10 — __rb_parent_color + rb_right +
// rb_left; the 24-byte layout the M-B.16c vmap_area derivation used).
// ---------------------------------------------------------------------------

/// `struct rb_node` (rbtree_types.h:6-10) — the model: the pc/child
/// fields in the addr encoding (the module header). The C zero state
/// (uninitialized memory) ↔ the model's zero init — the caller
/// contract: clear_node/link_node before use (C: RB_EMPTY_NODE on
/// uninitialized memory is UB — the model's zero init is the
/// deterministic baseline, recorded).
#[derive(Clone, Copy, Debug, Default)]
pub struct RbNode {
    /// `__rb_parent_color` — `addr(parent) | color` (the module
    /// header).
    pub parent_color: u32,
    /// `rb_right` — `addr(right)` or `ADDR_NONE`.
    pub right: u32,
    /// `rb_left` — `addr(left)` or `ADDR_NONE`.
    pub left: u32,
}

impl RbNode {
    /// The zeroed node (the const-init constructor — the tree's fresh
    /// slots; the caller contract at [`RbNode`]).
    pub const fn new() -> Self {
        Self {
            parent_color: 0,
            right: 0,
            left: 0,
        }
    }
}

/// The tree (the `rb_root` :17-19 counterpart — the root address;
/// `ADDR_NONE` = `RB_EMPTY_ROOT` :29). The node slots: the fixed
/// array (CAP generic — the caller assigns ids; the topology-only
/// split recorded at the module header).
#[derive(Clone, Copy, Debug)]
pub struct RbTree<const CAP: usize> {
    nodes: [RbNode; CAP],
    root: u32,
}

impl<const CAP: usize> Default for RbTree<CAP> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const CAP: usize> RbTree<CAP> {
    /// The fresh tree (the empty root; the zero-init node slots — the
    /// caller contract at [`RbNode`]).
    pub const fn new() -> Self {
        Self {
            nodes: [const { RbNode::new() }; CAP],
            root: ADDR_NONE,
        }
    }

    /// The bounds-checked node (the fail-loud policy — the module
    /// header).
    #[inline]
    fn node(&self, id: u32) -> &RbNode {
        assert!(
            id < CAP as u32,
            "rbtree: node id {id} out of range (CAP {CAP})"
        );
        &self.nodes[id as usize]
    }

    /// The bounds-checked mutable node.
    #[inline]
    fn node_mut(&mut self, id: u32) -> &mut RbNode {
        assert!(
            id < CAP as u32,
            "rbtree: node id {id} out of range (CAP {CAP})"
        );
        &mut self.nodes[id as usize]
    }

    /// `RB_EMPTY_ROOT` (rbtree.h:29).
    pub fn is_empty_root(&self) -> bool {
        self.root == ADDR_NONE
    }

    /// The root node id (`NODE_NONE` = the empty tree — the C NULL).
    pub fn root(&self) -> u32 {
        id_of(self.root)
    }

    // -----------------------------------------------------------------------
    // The node state (the consumer's slots — rbtree.h:31-34, 91-96).
    // -----------------------------------------------------------------------

    /// `RB_CLEAR_NODE` (rbtree.h:33-34 — `pc = (unsigned long)node`).
    pub fn clear_node(&mut self, id: u32) {
        self.node_mut(id).parent_color = addr(id);
    }

    /// `RB_EMPTY_NODE` (rbtree.h:31-32 — `pc == (unsigned long)node`).
    pub fn is_empty_node(&self, id: u32) -> bool {
        self.node(id).parent_color == addr(id)
    }

    /// `rb_link_node` (rbtree.h:91-96 — `pc = (unsigned long)parent`;
    /// children NULL; `*rb_link = node`). The C `rb_link` slot ↔ the
    /// (parent, left) pair — the bijection at the module header
    /// (parent `NODE_NONE` → the root slot).
    pub fn link_node(&mut self, id: u32, parent: u32, left: bool) {
        let n = self.node_mut(id);
        n.parent_color = addr(parent); // C: (unsigned long)parent (NULL → 0 ↔ ADDR_NONE)
        n.left = ADDR_NONE;
        n.right = ADDR_NONE;
        if parent == NODE_NONE {
            self.root = addr(id);
        } else if left {
            self.node_mut(parent).left = addr(id);
        } else {
            self.node_mut(parent).right = addr(id);
        }
    }

    // -----------------------------------------------------------------------
    // The color/parent accessors (rbtree_augmented.h:197-211 +
    // rbtree.h:26 + rbtree.c:59-67).
    // -----------------------------------------------------------------------

    /// `rb_color` (rbtree_augmented.h:200 — `pc & 1`).
    pub fn color(&self, id: u32) -> u32 {
        self.node(id).parent_color & 1
    }

    /// `rb_is_red` (rbtree_augmented.h:201).
    pub fn is_red(&self, id: u32) -> bool {
        self.node(id).parent_color & 1 == RB_RED
    }

    /// `rb_is_black` (rbtree_augmented.h:202).
    pub fn is_black(&self, id: u32) -> bool {
        self.node(id).parent_color & 1 == RB_BLACK
    }

    /// `rb_parent` (rbtree.h:26 — `pc & ~3`; the model: `(pc & !3) >>
    /// 2` — `NODE_NONE` for the root (the C NULL)).
    pub fn parent(&self, id: u32) -> u32 {
        id_of(self.node(id).parent_color & !3)
    }

    /// `rb_red_parent` (rbtree.c:64-67 — the raw pc as the pointer;
    /// for a RED node pc = addr(parent) | 0 → ≡ [`parent`] — the C
    /// distinction is pointer-arithmetic flavor, recorded).
    pub fn red_parent(&self, id: u32) -> u32 {
        id_of(self.node(id).parent_color)
    }

    /// `rb_set_parent` (rbtree_augmented.h:203-206 — `pc = color + p`).
    pub fn set_parent(&mut self, id: u32, p: u32) {
        let pc = self.node(id).parent_color;
        self.node_mut(id).parent_color = (pc & 1) + addr(p);
    }

    /// `rb_set_parent_color` (rbtree_augmented.h:208-211 —
    /// `pc = p + color`).
    pub fn set_parent_color(&mut self, id: u32, p: u32, color: u32) {
        self.node_mut(id).parent_color = addr(p) + color;
    }

    /// `rb_set_black` (rbtree.c:59-62 — `pc += RB_BLACK`).
    pub fn set_black(&mut self, id: u32) {
        let n = self.node_mut(id);
        n.parent_color += RB_BLACK;
    }

    /// `__rb_change_child` (rbtree_augmented.h:215-225 — the parent
    /// NULL → the root slot; else the left/right by identity).
    fn change_child(&mut self, old: u32, new: u32, parent: u32) {
        if parent == NODE_NONE {
            self.root = addr(new);
        } else if self.node(parent).left == addr(old) {
            self.node_mut(parent).left = addr(new);
        } else {
            self.node_mut(parent).right = addr(new);
        }
    }

    /// `__rb_rotate_set_parents` (rbtree.c:74-82 — old's parent/color
    /// → new; old gets new as parent + `color`; the child swap).
    fn rotate_set_parents(&mut self, old: u32, new: u32, color: u32) {
        let parent = self.parent(old);
        let old_pc = self.node(old).parent_color;
        self.node_mut(new).parent_color = old_pc;
        self.set_parent_color(old, new, color);
        self.change_child(old, new, parent);
    }

    // -----------------------------------------------------------------------
    // The insert core (__rb_insert — rbtree.c:84-224; the augmentation
    // hook points = the recorded no-ops — the module header).
    // -----------------------------------------------------------------------

    /// `__rb_insert` (rbtree.c:84-224 — the rebalance loop; C's
    /// `augment_rotate` hook points (:151/:167/:196/:212) = the
    /// recorded no-ops — M-B.20c parameterizes). The node ids in the
    /// C pointer roles; `rb_red_parent` :87 seeds `parent`.
    fn rb_insert(&mut self, node_in: u32) {
        let mut node = node_in;
        let mut parent = self.red_parent(node);
        loop {
            // The loop invariant: node is red (:93 comment).
            if parent == NODE_NONE {
                // :96-103 — the inserted node is root.
                self.set_parent_color(node, NODE_NONE, RB_BLACK);
                break;
            }
            // :110-111 — black parent → done.
            if self.is_black(parent) {
                break;
            }
            let gparent = self.red_parent(parent);

            let mut tmp = self.node(gparent).right;
            if parent != id_of(tmp) {
                // parent == gparent->rb_left (:114).
                if tmp != ADDR_NONE && self.is_red(id_of(tmp)) {
                    // Case 1 — the uncle is red (:115-137 — the color
                    // flips; recurse at g).
                    let uncle = id_of(tmp);
                    self.set_parent_color(uncle, gparent, RB_BLACK);
                    self.set_parent_color(parent, gparent, RB_BLACK);
                    node = gparent;
                    parent = self.parent(node);
                    self.set_parent_color(node, parent, RB_RED);
                    // augment_rotate — the recorded no-op (:151 site).
                    continue;
                }
                let parent_right = self.node(parent).right;
                if node == id_of(parent_right) {
                    // Case 2 — the node is the parent's right child
                    // (:139-160 — the left rotate at parent).
                    let left_of_node = self.node(node).left;
                    self.node_mut(parent).right = left_of_node;
                    self.node_mut(node).left = addr(parent);
                    if left_of_node != ADDR_NONE {
                        self.set_parent_color(id_of(left_of_node), parent, RB_BLACK);
                    }
                    self.set_parent_color(parent, node, RB_RED);
                    // augment_rotate(parent, node) — no-op (:167 site).
                    parent = node;
                    tmp = self.node(node).right;
                }
                // Case 3 — the right rotate at gparent (:169-190).
                self.node_mut(gparent).left = tmp;
                self.node_mut(parent).right = addr(gparent);
                if tmp != ADDR_NONE {
                    self.set_parent_color(id_of(tmp), gparent, RB_BLACK);
                }
                self.rotate_set_parents(gparent, parent, RB_RED);
                // augment_rotate(gparent, parent) — no-op (:196 site).
                break;
            } else {
                // The mirrored branch — parent == gparent->rb_right
                // (:198-224 — Case 1/2/3 mirrored).
                let mut tmp = self.node(gparent).left;
                if tmp != ADDR_NONE && self.is_red(id_of(tmp)) {
                    // Case 1 — color flips.
                    let uncle = id_of(tmp);
                    self.set_parent_color(uncle, gparent, RB_BLACK);
                    self.set_parent_color(parent, gparent, RB_BLACK);
                    node = gparent;
                    parent = self.parent(node);
                    self.set_parent_color(node, parent, RB_RED);
                    continue;
                }
                let parent_left = self.node(parent).left;
                if node == id_of(parent_left) {
                    // Case 2 — the right rotate at parent (:203-215).
                    let right_of_node = self.node(node).right;
                    self.node_mut(parent).left = right_of_node;
                    self.node_mut(node).right = addr(parent);
                    if right_of_node != ADDR_NONE {
                        self.set_parent_color(id_of(right_of_node), parent, RB_BLACK);
                    }
                    self.set_parent_color(parent, node, RB_RED);
                    // augment_rotate(parent, node) — no-op (:212 site).
                    parent = node;
                    tmp = self.node(node).left;
                }
                // Case 3 — the left rotate at gparent (:217-224).
                self.node_mut(gparent).right = tmp;
                self.node_mut(parent).left = addr(gparent);
                if tmp != ADDR_NONE {
                    self.set_parent_color(id_of(tmp), gparent, RB_BLACK);
                }
                self.rotate_set_parents(gparent, parent, RB_RED);
                // augment_rotate(gparent, parent) — no-op.
                break;
            }
        }
    }

    /// `rb_insert_color` (rbtree.c:434-437 — `__rb_insert(node, root,
    /// dummy_rotate)`; the node must be `rb_link`ed first — the
    /// caller contract).
    pub fn insert_color(&mut self, node: u32) {
        self.rb_insert(node);
    }

    // -----------------------------------------------------------------------
    // The erase core (rb_erase :440-447 + __rb_erase_augmented
    // rbtree_augmented.h:244-343 + ____rb_erase_color rbtree.c:226-
    // 408; the dummy_callbacks :428-431 copy/propagate = the recorded
    // no-ops — M-B.20c).
    // -----------------------------------------------------------------------

    /// `__rb_erase_augmented` (rbtree_augmented.h:244-343 — returns
    /// the rebalance node id (`NODE_NONE` = the C NULL). The
    /// `augment->copy`/`propagate` calls (:294/:320/:341 — the dummy
    /// callbacks :428-431) = the recorded no-ops.
    fn rb_erase_augmented(&mut self, node: u32) -> u32 {
        let child = self.node(node).right;
        let mut tmp = self.node(node).left;
        let mut parent;
        let rebalance;

        if tmp == ADDR_NONE {
            // Case 1 (:252-268 — ≤ 1 child). (The C `tmp = parent`
            // :267 fed the no-op propagate — dropped.)
            let pc = self.node(node).parent_color;
            parent = id_of(pc & !3);
            self.change_child(node, id_of(child), parent);
            if child != ADDR_NONE {
                self.node_mut(id_of(child)).parent_color = pc;
                rebalance = NODE_NONE;
            } else {
                rebalance = if pc & 1 == RB_BLACK { parent } else { NODE_NONE };
            }
        } else if child == ADDR_NONE {
            // Case 1 mirrored (:269-275 — the left child). (The C
            // `tmp = parent` :274 fed the no-op propagate — dropped.)
            let pc = self.node(node).parent_color;
            self.node_mut(id_of(tmp)).parent_color = pc;
            parent = id_of(pc & !3);
            self.change_child(node, id_of(tmp), parent);
            rebalance = NODE_NONE;
        } else {
            // Case 2/3 (:276-338 — the successor splice).
            let mut successor = id_of(child);
            let child2;
            tmp = self.node(successor).left;
            if tmp == ADDR_NONE {
                // Case 2 (:278-295 — the successor is the right child).
                parent = successor;
                child2 = self.node(successor).right;
                // augment->copy(node, successor) — no-op (:294).
            } else {
                // Case 3 (:297-321 — the leftmost under the right child).
                loop {
                    parent = successor;
                    successor = id_of(tmp);
                    tmp = self.node(successor).left;
                    if tmp == ADDR_NONE {
                        break;
                    }
                }
                child2 = self.node(successor).right;
                self.node_mut(parent).left = child2;
                self.node_mut(successor).right = child;
                self.set_parent(id_of(child), successor);
                // augment->copy + propagate — no-ops (:317-318).
            }
            let left_of_node = self.node(node).left;
            self.node_mut(successor).left = left_of_node;
            self.set_parent(id_of(left_of_node), successor);

            let pc = self.node(node).parent_color;
            let tmp_parent = id_of(pc & !3);
            self.change_child(node, successor, tmp_parent);

            if child2 != ADDR_NONE {
                self.set_parent_color(id_of(child2), parent, RB_BLACK);
                rebalance = NODE_NONE;
            } else {
                rebalance = if self.is_black(successor) { parent } else { NODE_NONE };
            }
            self.node_mut(successor).parent_color = pc;
            // (The C `tmp = successor` :337 fed the no-op propagate —
            // dropped.)
        }

        // augment->propagate(tmp, NULL) — no-op (:341).
        rebalance
    }

    /// `____rb_erase_color` (rbtree.c:226-408 — the inline version for
    /// rb_erase; the `augment_rotate` hook points (:257/:317/:340/
    /// :359/:392/:405) = the recorded no-ops — M-B.20c). The C
    /// signature: (parent, root, hook) — the model: the parent id (the
    /// rebalance seed). The C locals (node/sibling/tmp1/tmp2 — addr-
    /// typed) mirror EXACTLY (the Case 3→4 tmp1 carry :318-319 — the
    /// transcription trap the first pass hit; recorded).
    fn rb_erase_color(&mut self, parent_in: u32) {
        let mut node = NODE_NONE; // C: node = NULL (:229)
        let mut parent = parent_in;
        loop {
            // The loop invariants (:231-238 — node black/NULL; not
            // the root; the black-count deficit through parent/node).
            let mut sibling = self.node(parent).right; // ADDR
            if node != id_of(sibling) {
                // node == parent->rb_left (:240).
                if self.is_red(id_of(sibling)) {
                    // Case 1 — the left rotate at parent (:241-259).
                    let tmp1 = self.node(id_of(sibling)).left;
                    self.node_mut(parent).right = tmp1;
                    self.node_mut(id_of(sibling)).left = addr(parent);
                    self.set_parent_color(id_of(tmp1), parent, RB_BLACK);
                    self.rotate_set_parents(parent, id_of(sibling), RB_RED);
                    // augment_rotate(parent, sibling) — no-op (:257).
                    sibling = tmp1; // C: sibling = tmp1 (:258)
                }
                let mut tmp1 = self.node(id_of(sibling)).right; // ADDR
                if tmp1 == ADDR_NONE || self.is_black(id_of(tmp1)) {
                    let tmp2 = self.node(id_of(sibling)).left; // ADDR
                    if tmp2 == ADDR_NONE || self.is_black(id_of(tmp2)) {
                        // Case 2 — the sibling color flip (:261-289).
                        self.set_parent_color(id_of(sibling), parent, RB_RED);
                        if self.is_red(parent) {
                            self.set_black(parent);
                        } else {
                            node = parent;
                            parent = self.parent(node);
                            if parent != NODE_NONE {
                                continue;
                            }
                        }
                        break;
                    }
                    // Case 3 — the right rotate at sibling (:291-323).
                    tmp1 = self.node(id_of(tmp2)).right;
                    self.node_mut(id_of(sibling)).left = tmp1;
                    self.node_mut(id_of(tmp2)).right = addr(id_of(sibling));
                    self.node_mut(parent).right = addr(id_of(tmp2));
                    if tmp1 != ADDR_NONE {
                        self.set_parent_color(id_of(tmp1), id_of(sibling), RB_BLACK);
                    }
                    // augment_rotate(sibling, tmp2) — no-op (:317).
                    tmp1 = addr(id_of(sibling)); // C: tmp1 = sibling (:318)
                    sibling = tmp2; // C: sibling = tmp2 (:319)
                }
                // Case 4 — the left rotate at parent + color flips
                // (:325-347). tmp1 = the Case 3 carry (the old
                // sibling) or the checked sibling->rb_right (red —
                // non-NULL by the Case 2 gate :266).
                let tmp2 = self.node(id_of(sibling)).left;
                self.node_mut(parent).right = tmp2;
                self.node_mut(id_of(sibling)).left = addr(parent);
                self.set_parent_color(id_of(tmp1), id_of(sibling), RB_BLACK);
                if tmp2 != ADDR_NONE {
                    self.set_parent(id_of(tmp2), parent);
                }
                self.rotate_set_parents(parent, id_of(sibling), RB_BLACK);
                // augment_rotate(parent, sibling) — no-op (:340).
                break;
            } else {
                // The mirrored branch — node == parent->rb_right
                // (:349-407).
                let mut sibling_l = self.node(parent).left; // ADDR
                if self.is_red(id_of(sibling_l)) {
                    // Case 1 — the right rotate at parent (:350-361).
                    let tmp1 = self.node(id_of(sibling_l)).right;
                    self.node_mut(parent).left = tmp1;
                    self.node_mut(id_of(sibling_l)).right = addr(parent);
                    self.set_parent_color(id_of(tmp1), parent, RB_BLACK);
                    self.rotate_set_parents(parent, id_of(sibling_l), RB_RED);
                    // augment_rotate(parent, sibling) — no-op.
                    sibling_l = tmp1; // C: sibling = tmp1
                }
                let mut tmp1 = self.node(id_of(sibling_l)).left; // ADDR
                if tmp1 == ADDR_NONE || self.is_black(id_of(tmp1)) {
                    let tmp2 = self.node(id_of(sibling_l)).right; // ADDR
                    if tmp2 == ADDR_NONE || self.is_black(id_of(tmp2)) {
                        // Case 2 — the sibling color flip (:363-380).
                        self.set_parent_color(id_of(sibling_l), parent, RB_RED);
                        if self.is_red(parent) {
                            self.set_black(parent);
                        } else {
                            node = parent;
                            parent = self.parent(node);
                            if parent != NODE_NONE {
                                continue;
                            }
                        }
                        break;
                    }
                    // Case 3 — the left rotate at sibling (:382-397).
                    tmp1 = self.node(id_of(tmp2)).left;
                    self.node_mut(id_of(sibling_l)).right = tmp1;
                    self.node_mut(id_of(tmp2)).left = addr(id_of(sibling_l));
                    self.node_mut(parent).left = addr(id_of(tmp2));
                    if tmp1 != ADDR_NONE {
                        self.set_parent_color(id_of(tmp1), id_of(sibling_l), RB_BLACK);
                    }
                    // augment_rotate(sibling, tmp2) — no-op.
                    tmp1 = addr(id_of(sibling_l)); // C: tmp1 = sibling
                    sibling_l = tmp2; // C: sibling = tmp2
                }
                // Case 4 — the right rotate at parent + color flips
                // (:399-407).
                let tmp2 = self.node(id_of(sibling_l)).right;
                self.node_mut(parent).left = tmp2;
                self.node_mut(id_of(sibling_l)).right = addr(parent);
                self.set_parent_color(id_of(tmp1), id_of(sibling_l), RB_BLACK);
                if tmp2 != ADDR_NONE {
                    self.set_parent(id_of(tmp2), parent);
                }
                self.rotate_set_parents(parent, id_of(sibling_l), RB_BLACK);
                // augment_rotate(parent, sibling) — no-op.
                break;
            }
        }
    }

    /// `__rb_erase_color` (rbtree.c:410-422 — the non-inline version
    /// for rb_erase_augmented; the model: ≡ [`Self::rb_erase_color`]
    /// with the hook no-op — the C's separate function exists for
    /// inlining flavor, recorded).
    fn rb_erase_color_exported(&mut self, parent: u32) {
        self.rb_erase_color(parent);
    }

    /// `rb_erase` (rbtree.c:440-447 — the rebalance seed →
    /// `____rb_erase_color`).
    pub fn erase(&mut self, node: u32) {
        let rebalance = self.rb_erase_augmented(node);
        if rebalance != NODE_NONE {
            self.rb_erase_color(rebalance);
        }
    }

    /// `rb_erase_augmented` (rbtree_augmented.h:346-352 — the public
    /// augmented erase; the dummy callbacks → ≡ [`Self::erase`] —
    /// M-B.20c differentiates).
    pub fn erase_augmented(&mut self, node: u32) {
        let rebalance = self.rb_erase_augmented(node);
        if rebalance != NODE_NONE {
            self.rb_erase_color_exported(rebalance);
        }
    }

    // -----------------------------------------------------------------------
    // The iteration (rbtree.h:55-78 + rbtree.c:480-538).
    // -----------------------------------------------------------------------

    /// `rb_first` (rbtree.h:55-64 — the leftmost descent; `NODE_NONE`
    /// = the C NULL).
    pub fn first(&self) -> u32 {
        let mut n = self.root;
        if n == ADDR_NONE {
            return NODE_NONE;
        }
        while self.node(id_of(n)).left != ADDR_NONE {
            n = self.node(id_of(n)).left;
        }
        id_of(n)
    }

    /// `rb_last` (rbtree.h:70-78 — the rightmost descent).
    pub fn last(&self) -> u32 {
        let mut n = self.root;
        if n == ADDR_NONE {
            return NODE_NONE;
        }
        while self.node(id_of(n)).right != ADDR_NONE {
            n = self.node(id_of(n)).right;
        }
        id_of(n)
    }

    /// `rb_next` (rbtree.c:480-509 — the right-subtree leftmost, else
    /// the ancestor climb; `NODE_NONE` = the C NULL — the EMPTY-node
    /// gate :485-486).
    pub fn next(&self, node: u32) -> u32 {
        if self.is_empty_node(node) {
            return NODE_NONE;
        }
        let mut n = node;
        if self.node(n).right != ADDR_NONE {
            n = id_of(self.node(n).right);
            while self.node(n).left != ADDR_NONE {
                n = id_of(self.node(n).left);
            }
            return n;
        }
        let mut parent = self.parent(n);
        while parent != NODE_NONE && self.node(parent).right == addr(n) {
            n = parent;
            parent = self.parent(n);
        }
        parent
    }

    /// `rb_prev` (rbtree.c:512-538 — the mirrored climb).
    pub fn prev(&self, node: u32) -> u32 {
        if self.is_empty_node(node) {
            return NODE_NONE;
        }
        let mut n = node;
        if self.node(n).left != ADDR_NONE {
            n = id_of(self.node(n).left);
            while self.node(n).right != ADDR_NONE {
                n = id_of(self.node(n).right);
            }
            return n;
        }
        let mut parent = self.parent(n);
        while parent != NODE_NONE && self.node(parent).left == addr(n) {
            n = parent;
            parent = self.parent(n);
        }
        parent
    }

    /// `rb_replace_node` (rbtree.c:541-556 — the pointer/color copy +
    /// the surrounding reparent + the child swap).
    pub fn replace_node(&mut self, victim: u32, new: u32) {
        let parent = self.parent(victim);
        // *new = *victim (:548).
        *self.node_mut(new) = *self.node(victim);
        if self.node(victim).left != ADDR_NONE {
            self.set_parent(id_of(self.node(victim).left), new);
        }
        if self.node(victim).right != ADDR_NONE {
            self.set_parent(id_of(self.node(victim).right), new);
        }
        self.change_child(victim, new, parent);
    }

    /// `rb_left_deepest_node` (rbtree.c:580-589).
    fn left_deepest_node(&self, node: u32) -> u32 {
        let mut n = node;
        loop {
            if self.node(n).left != ADDR_NONE {
                n = id_of(self.node(n).left);
            } else if self.node(n).right != ADDR_NONE {
                n = id_of(self.node(n).right);
            } else {
                return n;
            }
        }
    }

    /// `rb_next_postorder` (rbtree.c:592-609 — `NODE_NONE` = NULL).
    pub fn next_postorder(&self, node: u32) -> u32 {
        if node == NODE_NONE {
            return NODE_NONE;
        }
        let parent = self.parent(node);
        if parent != NODE_NONE
            && self.node(parent).left == addr(node)
            && self.node(parent).right != ADDR_NONE
        {
            self.left_deepest_node(id_of(self.node(parent).right))
        } else {
            parent
        }
    }

    /// `rb_first_postorder` (rbtree.c:611-617 — `NODE_NONE` = NULL).
    pub fn first_postorder(&self) -> u32 {
        if self.root == ADDR_NONE {
            return NODE_NONE;
        }
        self.left_deepest_node(id_of(self.root))
    }

    // -----------------------------------------------------------------------
    // The test/oracle inspection surface (the pins + the M-B.20d
    // corpus — the topology reads).
    // -----------------------------------------------------------------------

    /// The node at `id` (the pins — the topology read).
    pub fn peek(&self, id: u32) -> RbNode {
        *self.node(id)
    }

    /// The child of `id` on the `left` side (`NODE_NONE` = NULL).
    pub fn child(&self, id: u32, left: bool) -> u32 {
        id_of(if left { self.node(id).left } else { self.node(id).right })
    }
}