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
        let val = match e.kind {
            Kind::Int => e
                .int()
                .map(|v| format!(" int=0x{v:010x}"))
                .unwrap_or_default(),
            Kind::Str => e
                .str_val(rev)
                .map(|s| format!(" str={}", String::from_utf8_lossy(s)))
                .unwrap_or_default(),
            Kind::Buf => e
                .buf()
                .map(|b| {
                    let h: Vec<String> = b.iter().map(|x| format!("{x:02x}")).collect();
                    format!(" buf=[{}]", h.join(" "))
                })
                .unwrap_or_default(),
            Kind::Method => e
                .method()
                .map(|(f, _)| format!(" flags={f}"))
                .unwrap_or_default(),
            _ => String::new(),
        };
        println!("{:<60} {}{}", e.path_str(), kind_str(e.kind), val);
    }
    eprintln!("total {n}");
}
