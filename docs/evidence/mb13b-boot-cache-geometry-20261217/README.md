# M-B.13b — boot-cache creation geometry: evidence (2026-12-17)

The `create_boot_cache` inputs for the two bootstrap caches, derived
from the frozen baseline (v7.3.9 `d88db0afbbce`) source + the reference
build's compiled binary (the reference vmlinux carries no BTF/DWARF, so
the sizes/flags are the compiled immediates at the call sites —
`kmem_cache_init.asm` in this directory).

## The call sites (mm/slub.c:8768-8781, kmem_cache_init)

Source:

```c
create_boot_cache(kmem_cache_node, "kmem_cache_node",
        sizeof(struct kmem_cache_node),
        SLAB_HWCACHE_ALIGN | SLAB_NO_SHEAVES | SLAB_NO_OBJ_EXT,
        0, 0);
...
slab_state = PARTIAL;
create_boot_cache(kmem_cache, "kmem_cache",
        offsetof(struct kmem_cache, per_node) +
                nr_node_ids * sizeof(struct kmem_cache_per_node_ptrs),
        SLAB_HWCACHE_ALIGN | SLAB_NO_SHEAVES | SLAB_NO_OBJ_EXT,
        0, 0);
```

Disassembly (kmem_cache_init+0x124..+0x16c; `kmem_cache_init.asm`):

| instruction | fact |
|---|---|
| `mov $0x20010,%ecx` (×2) | flags = 0x20010 = `SLAB_HWCACHE_ALIGN` (1<<4) \| `SLAB_NO_SHEAVES` (1<<17). `SLAB_NO_OBJ_EXT` = `__SLAB_FLAG_UNUSED` = 0 — CONFIG_SLAB_OBJ_EXT unset (include/linux/slab.h:249-253). |
| `mov $0x40,%edx` | `sizeof(struct kmem_cache_node)` = **64** |
| `mov nr_node_ids,%edx; shl $0x4,%edx; add $0xb8,%edx` | kmem_cache boot size = `nr_node_ids * 16 + 184`: `offsetof(struct kmem_cache, per_node)` = **0xb8 = 184**, `sizeof(struct kmem_cache_per_node_ptrs)` = **16** (two pointers: `barn` + `node`, mm/slab.h:232-235). Single-node boot (nr_node_ids 1) → **200**. |
| `movl $0x1, slab_state` (between the calls) | `slab_state = PARTIAL` (1) — the per-node structures become allocatable between the two boot caches. |
| `.rodata` "kmem_cache_node\0" / "kmem_cache\0" | the name strings (0xffffffff82cbf81d / 0xffffffff82cbf82d). |

## Cross-check: sizeof(struct kmem_cache_node) = 64 (mm/slub.c:458-468)

CONFIG_SLUB_DEBUG=y (reference config) → the debug fields are present:

| field | size | offset |
|---|---|---|
| `spinlock_t list_lock` (x86 qspinlock, 4 B) | 4 | 0 |
| (padding to 8) | 4 | 4 |
| `unsigned long nr_partial` | 8 | 8 |
| `struct list_head partial` | 16 | 16 |
| `atomic_long_t nr_slabs` (SLUB_DEBUG) | 8 | 32 |
| `atomic_long_t total_objects` (SLUB_DEBUG) | 8 | 40 |
| `struct list_head full` (SLUB_DEBUG) | 16 | 48 |
| **total** | **64** | |

Matches the disassembly immediate 0x40. (Without SLUB_DEBUG the struct
would be 32 — the config matters.)

## The alignment constants (include/linux/slab.h)

- `ARCH_SLAB_MINALIGN` (:633-634): generic default
  `__alignof__(unsigned long long)` = **8**; x86 defines no override
  (verified: no `ARCH_SLAB_MINALIGN` in arch/x86).
- `arch_slab_minalign()` (:643-646): returns `ARCH_SLAB_MINALIGN` = 8
  (x86 takes the non-`ARCH_SLAB_MINALIGN`-function path).
- `ARCH_KMALLOC_MINALIGN` (:610-627): x86 defines neither
  `ARCH_HAS_DMA_MINALIGN` nor `ARCH_DMA_MINALIGN` (verified) → the
  generic `__alignof__(unsigned long long)` = **8**.
- `cache_line_size()` (include/linux/cache.h:104) = `L1_CACHE_BYTES` =
  64 (CONFIG_X86_L1_CACHE_SHIFT=6).

## kmem_cache_flags identity (mm/slub.c:1982-2050)

CONFIG_SLUB_DEBUG=y → the parsing variant is compiled, but for the
reference boot it is the IDENTITY: `slub_debug` = 0 (slub.c:1016-1020 —
`DEBUG_DEFAULT_FLAGS` only under CONFIG_SLUB_DEBUG_ON, unset; no
`slub_debug=` cmdline) + `slub_debug_string` = NULL (no cmdline) → the
parse loop is skipped → `flags | 0` = `flags`. So `do_kmem_cache_create`'s
`s->flags = kmem_cache_flags(flags, name)` (slub.c:8824) stores the
passed flags unchanged.

## create_boot_cache failure path (mm/slab_common.c:711-740)

`do_kmem_cache_create` returns the initial `err = -EINVAL` (slub.c:8817)
on the `calculate_sizes` failure `goto out` path (the -ENOMEM/sheaf
paths are M-B.13c) → `panic("Creation of kmalloc slab %s size=%u failed.
Reason %d\n", name, size, -22)`.

## The do_kmem_cache_create geometry path (mm/slub.c:8815-8864)

`create_boot_cache` → `do_kmem_cache_create` sets `s->name`,
`s->size = s->object_size = size`, `s->flags` (identity above),
`s->align = args->align`, `s->ctor = args->ctor` (None —
create_boot_cache leaves it), then `calculate_sizes`. The remaining
parts (`disable_higher_order_debug` — 0, no slub_debug= cmdline;
`system_has_freelist_aba`; `min_partial`; `alloc_percpu(cpu_sheaves)`;
node init; sysfs) are M-B.13c / out-of-slice.
`CONFIG_HARDENED_USERCOPY` unset → the useroffset/usersize parameters
are inert (slab_common.c:728-731).