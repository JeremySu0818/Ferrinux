# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.

**Active ID `flush`** remains in recheck. The interrupted patch and
[repairs](docs/evidence/repair/README.md) cover reader-blocked reclamation,
barrier ordering, retry ownership and the sheafless offline sweep on host.
The earlier grace cycle and irq acceptance records are historical.
Check [dependencies](docs/inventory/dependency-tracking.md) before closure.

Next trace queue_work_on through the flush worker on each online CPU.
Pause a worker after queueing and prove shrink waits while CPUHP_SLUB_DEAD
drains the removed CPU separately. Delivery is currently synchronous.
Use QEMU 11.1.4 via FERRINUX_QEMU. One intermediate timer IRQ failure
remains unexplained. The final matrix passed without retries.

```sh
python3 tools/tests/context.py flush mm/slub.c:4077-4104 rust/mm/slub/src/flush.rs:212-239 rust/mm/slub/tests/grace_reader.rs:52-76
```
