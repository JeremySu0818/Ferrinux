# AHCI banner prefix

Unit id `ahci-banner`. Image `783279b8…`
(`dist/build-record-ahci-banner.json`).

## What landed

`ahci_pci_print_info`'s three `dev_info` banners
(ahci.c) now carry the driver + pci_name prefix
(`ahci 0000:00:1f.2: `, bus 0 / dev 31 / fn 2 =
devfn 0xfa) in `f24_ahci_probe`. The banner bodies
were already functional (crate `ahci_banner_lines`,
live HBA state).

## Verification

- Spot boot: the three banner lines byte-match the
  golden (vers / ports / flags).
- Matrix: `ahci-banner pass=20 fail=0 (of 20)`.
