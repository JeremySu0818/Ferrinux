# Processor thermal cooling state math

Unit id `proc-thermal`. Image `6c4a54a9…`
(`dist/build-record-proc-thermal.json`).

## What landed

`acpi-parse::processor_thermal`
(drivers/acpi/processor_thermal.c:80-310): max-state
composition, current-state sum, set-state split
(cpufreq vs throttling), max-step derivation from
the arch percentage, thermal-limit frequency math.

## Verification

- Host cells (`acpi-parse/tests/processor_thermal.rs`,
  5/5): composition, sum, split order, rejection,
  result propagation, config/limit math.
- Matrix: `proc-thermal pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.

## Recorded absences

`acpi_processor_thermal_init` cooling-device
registration + sysfs links, cpufreq policy / freq_qos
legs, `acpi_arch_thermal_cpufreq_pctg` arch seam.
