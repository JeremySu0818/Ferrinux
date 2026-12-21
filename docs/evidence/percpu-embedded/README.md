# percpu: Embedded (F.17 follow-on)

Unit id `percpu-embedded`. Image `6879aa3d…`
(`dist/build-record-percpu-embedded.json`).

## What landed

The deferred M-B.15 `percpu: Embedded` announcement
is now printed by the real `pcpu_embed_first_chunk`
flow in `mb18f3_percpu_setup` (mm/percpu.c:3116),
in C order: areas alloc → group alloc → template
copies + tail frees → base_offsets → **print** →
`pcpu_setup_first_chunk`. Values are the live
computed ones: `PFN_DOWN(size_sum)`, the real
`__per_cpu_start..__per_cpu_end` extent, the pinned
`PERCPU_FIRST_CHUNK_RESERVE` (8192) and the
`build_alloc_info` dyn/unit outputs. Own-ELF
values (`s144 … d32624`) — the reference kernel's
176920 B `.data..percpu` layout / d31976 are not
reproduced.

## Verification

- Spot boot (2048): setup_percpu announce + 
  `percpu: Embedded 10 pages/cpu s144 r8192
  d32624 u524288`.
- Matrix: `percpu-embedded pass=20 fail=0 (of 20)`.
