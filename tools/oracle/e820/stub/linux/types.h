/* SPDX-License-Identifier: GPL-2.0-only */
/* Stub linux/types.h for the M-B.5a e820 oracle harness.
 *
 * The oracle compiles UNMODIFIED frozen-tree sources (lib/sort.c and
 * the e820.c fragments extracted by generate_oracle.py) against this
 * minimal header set. Only the kernel base types used by those sources
 * are provided; everything else is host libc.
 *
 * Provenance: the frozen tree's real include/linux/types.h pulls the
 * full uapi chain (compiler types, etc.) — far more than the oracle
 * needs. This stub is test-only tooling; it never enters the kernel
 * build. Field-for-field type fidelity for the used types:
 *   u8/u16/u32/u64/s8/s16/s32/s64 = stdint equivalents (verified:
 *   kernel u* are exactly-width; see include/uapi/asm-generic/int-ll64.h)
 */
#ifndef _FERRINUX_ORACLE_STUB_LINUX_TYPES_H
#define _FERRINUX_ORACLE_STUB_LINUX_TYPES_H

#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>

typedef uint8_t  u8;
typedef uint16_t u16;
typedef uint32_t u32;
typedef uint64_t u64;
typedef int8_t   s8;
typedef int16_t  s16;
typedef int32_t  s32;
typedef int64_t  s64;

/* Sort callback typedefs — verbatim from the frozen tree's
 * include/linux/types.h:273-277 (the real sort.h/sort.c use them). */
typedef void (*swap_r_func_t)(void *a, void *b, int size, const void *priv);
typedef void (*swap_func_t)(void *a, void *b, int size);

typedef int (*cmp_r_func_t)(const void *a, const void *b, const void *priv);
typedef int (*cmp_func_t)(const void *a, const void *b);

#endif /* _FERRINUX_ORACLE_STUB_LINUX_TYPES_H */