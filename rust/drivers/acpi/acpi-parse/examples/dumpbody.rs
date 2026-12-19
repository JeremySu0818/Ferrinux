//! Dev tool: dump namespace entries with their recorded payloads
//! (Method bodies, OperationRegion info, NamedField geometry) for a
//! fixture DSDT.
use acpi_parse::aml::Namespace;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x} ")).collect()
}

fn main() {
    let path = std::env::args().nth(1).unwrap();
    let filter: Option<String> = std::env::args().nth(2);
    let t = std::fs::read(&path).unwrap();
    let rev = t[8];
    let mut ns: Namespace = Namespace::new();
    acpi_parse::aml::parse_namespace(&t[36..], rev, &mut ns).expect("parse");
    for e in ns.iter() {
        let p = e.path_str();
        if let Some(f) = &filter {
            if !p.contains(f.as_str()) {
                continue;
            }
        }
        let mut line = format!("{p:<44} {:?}", e.kind);
        if let Some((flags, body)) = e.method() {
            line.push_str(&format!(
                " flags={flags:#04x} body[{}]= {}",
                body.len(),
                hex(body)
            ));
        }
        if let Some((space, addr, len)) = e.region_info() {
            line.push_str(&format!(" space={space} addr={addr:#x} len={len:#x}"));
        }
        if let Some((region, off, width)) = e.field_info() {
            line.push_str(&format!(
                " region='{}' off={off} bits={width}",
                String::from_utf8_lossy(region)
            ));
        }
        if !e.raw.is_empty()
            && e.method().is_none()
            && e.region_info().is_none()
            && e.field_info().is_none()
        {
            line.push_str(&format!(" raw={}", hex(e.raw)));
        }
        println!("{line}");
    }
}
