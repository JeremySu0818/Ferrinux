# NODE_DATA(0) allocation

Unit id `node-data`. Image `9bed75ea…`
(`dist/build-record-node-data.json`).

## What landed

`alloc_node_data(0)` (mm/numa.c:13-33) in
`mb9_numa_fallback_prints`: the pgdat is allocated
through the live memblock (`alloc_range`,
top-down, SMP_CACHE_BYTES align) and zeroed, and
the print reports the actual allocation.
`nd_size` = `roundup(sizeof(pg_data_t), 64)` with
`sizeof(pglist_data)` = 0x3980 pinned from the
reference build DWARF (btf-20261218T135138Z).

## Verification

- 2048 MiB: `NODE_DATA(0) allocated [mem
  0x7ffdb680-0x7ffdefff]` — byte-identical to the
  golden (the live reserved state at that era
  reproduces the golden allocation exactly).
- Address scales top-down with RAM size (256 MiB
  `0x0ffdb680`, 4096 MiB `0x17fffc680`).
- Matrix: `node-data pass=20 fail=0 (of 20)`.
