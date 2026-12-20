//! Dev tool: hex-dump AML bodies of named methods in a fixture DSDT.
use acpi_parse::aml::Namespace;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let t = std::fs::read(&args[1]).unwrap();
    let rev = t[8];
    let body = &t[36..];
    let mut ns: Namespace = Namespace::new();
    acpi_parse::aml::parse_namespace(body, rev, &mut ns).expect("parse");
    for want in &args[2..] {
        for e in ns.iter() {
            if e.path_str() == want.as_str() {
                let (f, b) = e.method().expect("method");
                println!("{want}: flags={f} len={} body={:02x?}", b.len(), b);
            }
        }
    }
}
