#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-only
# Compile the same frozen tree RCU bodies as the standalone RCU oracle.
set -euo pipefail
here="$(cd "$(dirname "$0")/../rcu" && pwd)"
out="$1"
config="${FERRINUX_CONFIG:-/home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z/.config}"
mkdir -p "$out/rcu"
python3 "$here/generate_oracle.py" --ref "$2" --config "$config" --out "$out/rcu" >/dev/null
gcc -std=gnu11 -O1 -Wall -DCONFIG_XARRAY_MULTI=1 -DCONFIG_PREEMPT_RCU=1 \
    -DCONFIG_PREEMPT_COUNT=1 -I "$out/rcu" -c "$here/slub.c" -o "$out/rcu.o"
gcc "$out/oracle_main.o" "$out/rcu.o" -o "$out/oracle" -Wl,--gc-sections
