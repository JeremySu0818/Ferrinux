/* SPDX-License-Identifier: GPL-2.0-only */
/* Stub linux/sched.h for the M-B.5a e820 oracle harness.
 *
 * lib/sort.c includes <linux/sched.h> mid-file (sort.c:189) and calls
 * cond_resched() (sort.c:268, inside the may_schedule path that plain
 * sort() never takes). The oracle is single-threaded host tooling:
 * no-op. Test-only tooling; never enters the kernel build.
 */
#ifndef _FERRINUX_ORACLE_STUB_LINUX_SCHED_H
#define _FERRINUX_ORACLE_STUB_LINUX_SCHED_H

#define cond_resched() do { } while (0)

#endif /* _FERRINUX_ORACLE_STUB_LINUX_SCHED_H */