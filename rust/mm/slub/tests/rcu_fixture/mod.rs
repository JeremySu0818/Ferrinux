// SPDX-License-Identifier: GPL-2.0-only
use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, PageArena, SectionTable, NR_SECTION_ROOTS,
    PAGES_PER_SECTION, SECTION_MAP_SIZE,
};
use memblock::RegionList;
use slub::cache::KmemCache;
use slub::geometry::KmemCacheOrderObjects;
use slub::gfp;
pub type Model<'a> = BuddyObjModel<'a>;
pub const ZONE_BASE: u64 = 0x3000_0000_0000;
const PMD_ALIGN: u64 = 2 << 20;

#[derive(Default)]
pub struct Storage {
    bytes: Vec<u8>,
    backing: Vec<u64>,
    maps: Vec<MemmapSpan>,
}

fn sparse_backing<'a>(
    memory: &RegionList,
    backing: &'a mut Vec<u64>,
    maps: &'a mut Vec<MemmapSpan>,
) -> SectionTable<'a> {
    let max_pfn = memory
        .iter()
        .map(|r| (r.base + r.size) >> 12)
        .max()
        .unwrap_or(0);
    let nsec = max_pfn.div_ceil(PAGES_PER_SECTION).max(1);
    let need = NR_SECTION_ROOTS * 8
        + (nsec as usize + 4) * SECTION_MAP_SIZE as usize
        + (nsec as usize) * 64
        + 65536;
    *backing = vec![0; need.div_ceil(8) + PMD_ALIGN as usize / 8];
    let raw = backing.as_mut_ptr() as u64;
    let base = (raw + PMD_ALIGN - 1) & !(PMD_ALIGN - 1);
    let roots = &mut backing[((base - raw) / 8) as usize..][..NR_SECTION_ROOTS];
    maps.resize(64, MemmapSpan::ZERO);
    let end = base + need as u64;
    let mut cursor = base + (NR_SECTION_ROOTS * 8) as u64;
    let mut alloc = move |size: u64, align: u64, _min: u64| -> u64 {
        cursor = (cursor + align - 1) & !(align - 1);
        let a = cursor;
        cursor += size;
        assert!(cursor <= end);
        a
    };
    let mut table = SectionTable::new(roots, maps);
    table
        .memblocks_present(memory, &mut alloc)
        .expect("memblocks_present");
    table.sparse_init(memory, &mut alloc).expect("sparse_init");
    table
}

impl Storage {
    pub fn seeded_model(&mut self, pages: u64) -> Model<'_> {
        assert!(self.bytes.is_empty());
        self.bytes = vec![0; 16 << 20];
        let mut memory = RegionList::new();
        memory.add(0, pages << 12).unwrap();
        let spans = zone_spans(&memory, pages);
        let arena = PageArena::new(sparse_backing(&memory, &mut self.backing, &mut self.maps));
        let mut m = BuddyObjModel::new(
            ZONE_BASE,
            arena,
            buddy::PageData::new(0, &mut self.bytes),
            &spans,
            false,
        );
        m.memmap_init(&memory, pages).unwrap();
        m.memmap_init_reserved_pages(&RegionList::new(), pages)
            .unwrap();
        m
    }
}

pub fn test_cache(flags: u32) -> KmemCache {
    let mut c = KmemCache::new_zero();
    c.name = "rcu";
    c.object_size = 64;
    c.size = 64;
    c.offset = 32;
    c.flags = flags;
    c.allocflags = gfp::GFP_COMP;
    c.oo = KmemCacheOrderObjects { x: 64 };
    c.min = c.oo;
    c
}
