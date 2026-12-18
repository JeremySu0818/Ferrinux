//! Dev tool: dump the flat namespace parse of a fixture DSDT body
//! (path + kind) for cross-checking against the offline AML walker.
use acpi_parse::aml::{Kind, Namespace};

fn kind_str(k: Kind) -> &'static str {
    match k {
        Kind::Scope => "scope",
        Kind::Device => "device",
        Kind::Processor => "proc",
        Kind::PowerRes => "power",
        Kind::Thermal => "therm",
        Kind::Method => "method",
        Kind::Field => "field",
        Kind::Region => "region",
        Kind::Alias => "alias",
        Kind::External => "extern",
        Kind::Mutex => "mutex",
        Kind::Event => "event",
        Kind::Int => "int",
        Kind::Str => "str",
        Kind::Buf => "buf",
        Kind::Pkg => "pkg",
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: dumpns <dsdt.aml>");
    let t = std::fs::read(&path).unwrap();
    let rev = t[8];
    let body = &t[36..];
    let mut ns: Namespace = Namespace::new();
    let n = acpi_parse::aml::parse_namespace(body, rev, &mut ns).expect("parse");
    for e in ns.iter() {
        println!("{:<60} {}", e.path_str(), kind_str(e.kind));
    }
    eprintln!("total {n}");
}
