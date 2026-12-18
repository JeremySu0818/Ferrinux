/* SPDX-License-Identifier: GPL-2.0-only */
/* Stub linux/types.h for the M-B.5b bootparam (sanitize_boot_params)
 * oracle harness.
 *
 * The oracle compiles the UNMODIFIED frozen-tree headers
 * (arch/x86/include/asm/bootparam_utils.h + arch/x86/include/uapi/asm/
 * bootparam.h + their uapi include chain) against this minimal header
 * set. The uapi chain needs exactly the kernel base types below
 * (verified: __u8/__u16/__u32/__u64 across bootparam.h, setup_data.h,
 * ist.h, screen_info.h, apm_bios.h, edd.h) plus offsetof (stddef).
 *
 * Test-only tooling; never enters the kernel build.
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

/* uapi fixed-width types (include/uapi/asm-generic/int-ll64.h
 * equivalents — exact-width on any LP64/LL64 host). */
typedef uint8_t  __u8;
typedef uint16_t __u16;
typedef uint32_t __u32;
typedef uint64_t __u64;
typedef int8_t   __s8;
typedef int16_t  __s16;
typedef int32_t  __s32;
typedef int64_t  __s64;

#endif /* _FERRINUX_ORACLE_STUB_LINUX_TYPES_H */