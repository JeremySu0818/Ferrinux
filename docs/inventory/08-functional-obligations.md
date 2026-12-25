# Functional obligations

Start with the [dependency register](dependency-tracking.md) and
[current foundation gaps](foundations.md). For a subsystem locate
its row below, then compare the cited source and Rust consumers. Register new
dependencies there and link detailed findings here. Preserve historical records.
Use descriptive filenames for additions. Digit-prefixed files in obligations/
are the immutable archive through 2088.

## Earlier audit and outstanding work by subsystem

These are verbatim segments of inventory 08 at af5a7cc, indexed by original
lines. Status words, sequencing and task prompts inside are historical.
F/P/A there describe implementation depth. A means announcement only.
The later [recurrence audit](09-recurrence-audit-f24-f27.md) corrects
F.24–27 claims. Check [integration notes](10-integration-classification.md)
separately. A matching message alone never closes an obligation.

- [mb-verdicts](obligations/0001-mb-verdicts.md) · 1–63
- [f01-02-memory-printk](obligations/0064-f01-02-memory-printk.md) · 64–108
- [f03ab-pages](obligations/0109-f03ab-pages.md) · 109–203
- [f03c-sparsemem](obligations/0204-f03c-sparsemem.md) · 204–266
- [f03de-page-consumers](obligations/0267-f03de-page-consumers.md) · 267–382
- [f04-05-buddy-slub-initcalls](obligations/0383-f04-05-buddy-slub-initcalls.md) · 383–437
- [f06ab-clock](obligations/0438-f06ab-clock.md) · 438–528
- [f06cd-timekeeping](obligations/0529-f06cd-timekeeping.md) · 529–626
- [f07ab-interrupts](obligations/0627-f07ab-interrupts.md) · 627–720
- [f07c-clockevents](obligations/0721-f07c-clockevents.md) · 721–770
- [f08-devices](obligations/0771-f08-devices.md) · 771–823
- [f09-resources-pci](obligations/0824-f09-resources-pci.md) · 824–940
- [f10ab-acpi-scan](obligations/0941-f10ab-acpi-scan.md) · 941–1012
- [f10c-resources](obligations/1013-f10c-resources.md) · 1013–1066
- [f13-acpi-runtime](obligations/1067-f13-acpi-runtime.md) · 1067–1153
- [f14-rtc](obligations/1154-f14-rtc.md) · 1154–1205
- [f15-acpi-tables](obligations/1206-f15-acpi-tables.md) · 1206–1271
- [f16-boot-features](obligations/1272-f16-boot-features.md) · 1272–1350
- [f16d-pm-pci-memory](obligations/1351-f16d-pm-pci-memory.md) · 1351–1419
- [f17-percpu-accounting](obligations/1420-f17-percpu-accounting.md) · 1420–1469
- [f18-perf-signals](obligations/1470-f18-perf-signals.md) · 1470–1542
- [f19-feature-bits](obligations/1543-f19-feature-bits.md) · 1543–1593
- [f20-swiotlb](obligations/1594-f20-swiotlb.md) · 1594–1621
- [f21-smp](obligations/1622-f21-smp.md) · 1622–1700
- [f22-23-mtrr-loop](obligations/1701-f22-23-mtrr-loop.md) · 1701–1736
- [f24-pci-drivers](obligations/1737-f24-pci-drivers.md) · 1737–1778
- [f25-drivers-net](obligations/1779-f25-drivers-net.md) · 1779–1835
- [f26-tail](obligations/1836-f26-tail.md) · 1836–1883
- [f11ab-serial](obligations/1884-f11ab-serial.md) · 1884–1943
- [f11c-input](obligations/1944-f11c-input.md) · 1944–1992
- [fvt-console](obligations/1993-fvt-console.md) · 1993–2013
- [f12-block-net](obligations/2014-f12-block-net.md) · 2014–2087
- [cross-cutting](obligations/2088-cross-cutting.md) · 2088–2127
- [irq-row-out-of-slice](obligations/live-2089-irq-row-out-of-slice.md) · new at M-B.37 (batched kvfree_call_rcu subsystem; real irq_work machinery; WARN_ONCE announcement)
- [flush-mem-offline-witness-gap](obligations/live-2090-flush-mem-offline-witness-gap.md) · paired sheafless partials now distinguish skipped shrink
