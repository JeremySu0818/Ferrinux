// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
#![forbid(unsafe_code)]

//! Ferrinux in-tree Rust SLUB slab-allocator subset.
//!
//! Baseline-semantics mirror of the SLUB slab allocator (`mm/slub.c`,
//! `mm/slab.h`, `include/linux/slab.h` — frozen tree v7.3.9
//! `d88db0afbbce`), used by the x86 early-boot memory flow (design
//! `docs/design/x86-memory-slice.md` §3.12, M-B.13).
//!
//! # What is mirrored (M-B.13b — the slab geometry core)
//!
//! [`geometry`] mirrors the slab order-selection core: the object/
//! slab geometry helpers (`get_order`, `fls64`, `order_objects`, the
//! `kmem_cache_order_objects` pack), the order search
//! (`calc_slab_order`, `calculate_order`), and the constants
//! (PAGE_SIZE/SHIFT, PAGE_ALLOC_COSTLY_ORDER, MAX_OBJS_PER_PAGE, the
//! OO_SHIFT/OO_MASK pack). The geometry is the FOUNDATION the cache
//! init + the slab allocation build on (the order selection feeds
//! `allocate_slab` → `alloc_slab_page` → buddy).
//!
//! # Status
//!
//! M-B.13b IN PROGRESS — the geometry core lands first (the most
//! self-contained, testable foundation: pure functions of
//! size/config, hand-derivation-pinnable). The subsequent pieces
//! (the cache/slab/sheaf structures, the init chain `kmem_cache_init`
//! and the "SLUB:" line, the per-CPU sheaf alloc/free paths, the
//! oracle differential, the payload integration, the consumers)
//! follow per the §3.12 decomposition.
//!
//! # Recorded out-of-slice simplifications (design §3.12 point 4)
//!
//! - CONFIG_MEMCG unset (no memcg hooks / obj_exts); CONFIG_
//!   SLAB_FREELIST_RANDOM + SLAB_FREELIST_HARDENED unset (no freelist
//!   obfuscation); CONFIG_SLUB_STATS unset (no cpu_stats); CONFIG_
//!   SLUB_DEBUG=y but SLUB_DEBUG_ON unset (the debug paths compiled,
//!   off by default — red_zone/poison/check dead); CONFIG_SLUB_TINY
//!   unset (slub_max_order = PAGE_ALLOC_COSTLY_ORDER 3); kfence unset.
//! - Single-threaded BSP execution (the per-CPU sheaves are per-CPU
//!   but the early boot runs on the BSP); single node (nr_node_ids 1).

pub mod boot;
pub mod cache;
pub mod create;
pub mod defer;
pub mod flush;
pub mod free;
pub mod geometry;
pub mod gfp;
pub mod init;
pub mod init_chain;
pub mod kmalloc;
pub mod kmalloc_api;
pub mod ksize;
pub mod large;
pub mod lock;
pub mod pool;
pub mod rcu;
pub mod sheaf;
pub mod shrink;
pub mod slab;
pub mod slabmem;
