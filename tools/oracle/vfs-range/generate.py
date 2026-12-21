# SPDX-License-Identifier: GPL-2.0-only
"""Emit x86-64 rw_verify_area arithmetic cases from the pinned C source."""
from pathlib import Path
import subprocess
import sys
import tempfile

PIN = "d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5"
ref = sys.argv[1]
source = subprocess.check_output(
    ["git", "-C", ref, "show", PIN + ":fs/read_write.c"], text=True
)
start = source.index("int rw_verify_area(")
end = source.index("ret = security_file_permission(", start)
# Stop at the first permission hook. Only the arithmetic prefix is under test.
program = """
#include <errno.h>
#include <limits.h>
#include <stdio.h>
#include <sys/types.h>
_Static_assert(sizeof(size_t)==8 && sizeof(loff_t)==8, "requires LP64");
#define READ 0
#define MAY_READ 4
#define MAY_WRITE 2
#define unlikely(x) (x)
struct file { int flag; };
#define unsigned_offsets(f) ((f)->flag)
""" + source[start:end] + """
    return 0;
}
int main(void) {
    loff_t positions[] = {LLONG_MIN, LLONG_MIN+1, -10, -1, 0, 1, LLONG_MAX-1, LLONG_MAX};
    size_t counts[] = {0, 1, 2, 9, 10, LLONG_MAX-1, LLONG_MAX, 1ULL<<63, ~0ULL};
    for (int f=0; f<2; ++f)
        for (size_t p=0; p<sizeof positions / sizeof *positions; ++p)
            for (size_t c=0; c<sizeof counts / sizeof *counts; ++c) {
                struct file file = {f};
                printf("%d %lld %zu %d\\n", f, (long long)positions[p], counts[c],
                    rw_verify_area(READ, &file, &positions[p], counts[c]));
            }
}
"""
with tempfile.TemporaryDirectory() as directory:
    binary = Path(directory) / "range"
    subprocess.run(["gcc", "-O2", "-fwrapv", "-x", "c", "-", "-o", binary],
                   input=program, text=True, check=True)
    subprocess.run([binary], check=True)
