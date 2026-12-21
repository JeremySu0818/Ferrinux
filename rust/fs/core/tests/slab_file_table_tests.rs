// SPDX-License-Identifier: GPL-2.0-only
//! SlabFileTable pins: records live in SLUB backing, handles map
//! to object addresses, fget/fput reference counts, -ENOMEM on
//! exhaustion, and object recycling after the last fput.

use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, MIGRATE_UNMOVABLE, PageArena,
    SectionTable, NR_SECTION_ROOTS, PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA,
};
use fs_core::mount::Path;
use fs_core::open::O_RDWR;
use fs_core::slab_file_table::{
    deserialize, serialize, SlabFileTable, FILE_RECORD_LEN,
};
use fs_core::MAX_FILES;
use memblock::RegionList;
use slub::cache::KmemCache;
use slub::geometry::KmemCacheOrderObjects;
use slub::gfp;
use slub::slab::{NUMA_NO_NODE, SLAB_ALLOC_DEFAULT};

type Model = BuddyObjModel<'static>;
const ZONE_BASE: u64 = 0x3000_0000_0000;
const PMD_ALIGN: u64 = 2 << 20;

fn sparse_backing(memory: &RegionList) -> SectionTable<'static> {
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
    let mut backing = vec![0u64; need.div_ceil(8) + PMD_ALIGN as usize / 8];
    let raw = backing.as_mut_ptr() as u64;
    let base = (raw + PMD_ALIGN - 1) & !(PMD_ALIGN - 1);
    std::mem::forget(backing);
    let roots = unsafe {
        core::slice::from_raw_parts_mut(base as *mut u64, NR_SECTION_ROOTS)
    };
    let memmaps = Box::leak(vec![MemmapSpan::ZERO; 64].into_boxed_slice());
    let mut cursor = base + (NR_SECTION_ROOTS * 8) as u64;
    let mut alloc = move |size: u64, align: u64, _min: u64| -> u64 {
        cursor = (cursor + align - 1) & !(align - 1);
        let a = cursor;
        cursor += size;
        a
    };
    let mut table = SectionTable::new(roots, memmaps);
    table.memblocks_present(memory, &mut alloc).expect("memblocks_present");
    table.sparse_init(memory, &mut alloc).expect("sparse_init");
    table
}

fn seeded_model() -> Model {
    let mut memory = RegionList::new();
    memory.add(0, 256 << 20).unwrap();
    let spans = zone_spans(&memory, 0x10000);
    let arena = PageArena::new(sparse_backing(&memory));
    let mut m = BuddyObjModel::new(ZONE_BASE, arena, &spans, false);
    m.memmap_init(&memory, 0x10000).unwrap();
    m.memmap_init_reserved_pages(&RegionList::new(), 0x10000).unwrap();
    m
}

fn file_cache() -> KmemCache {
    let mut c = KmemCache::new_zero();
    c.name = "file";
    c.object_size = 64;
    c.size = 64;
    c.offset = 32;
    c.allocflags = gfp::GFP_COMP;
    c.oo = KmemCacheOrderObjects { x: 64 };
    c.min = c.oo;
    c
}

fn new_table(model: &mut Model) -> SlabFileTable {
    SlabFileTable::new(
        model,
        &[ZONE_DMA],
        0,
        &file_cache(),
        0,
        gfp::GFP_ALLOWED_MASK_BOOT,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .expect("table")
}

#[test]
fn record_roundtrip() {
    use fs_core::open::File;
    let f = File {
        f_path: Path { mnt: 7, dentry: 42 },
        f_pos: -12345,
        f_inode: 9,
        f_mode: 3,
        f_flags: O_RDWR,
        f_op: 5,
        ra_pages: 32,
        count: 3,
        can_poll: true,
        allocated: true,
    };
    let buf = serialize(&f);
    assert_eq!(buf.len(), FILE_RECORD_LEN);
    assert_eq!(deserialize(&buf), f);
}

#[test]
fn alloc_get_fget_fput_recycle() {
    // The table holds a 530 KiB SlabTable: 8 MiB worker thread.
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            let mut model = seeded_model();
            model
                .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 600)
                .unwrap();
            let mut table = new_table(&mut model);
            assert_eq!(table.inuse(), 0);

            let h0 = table.alloc_empty_file(O_RDWR).unwrap();
            let h1 = table.alloc_empty_file(0).unwrap();
            assert_eq!((h0, h1), (0, 1));
            let f = table.get(h0).unwrap();
            assert_eq!(f.f_mode, 3, "O_RDWR -> READ|WRITE");
            assert_eq!(f.f_flags, O_RDWR);
            assert_eq!(f.count, 1);
            assert!(f.allocated);
            assert_eq!(table.get(h1).unwrap().f_mode, 1, "O_RDONLY -> READ");

            // Mutate through the backing record.
            table.update(h0, |f| {
                f.f_pos = 99;
                f.f_inode = 12;
            });
            assert_eq!(table.get(h0).unwrap().f_pos, 99);

            // fget/fput reference counting.
            assert!(table.fget(h0));
            assert_eq!(table.get(h0).unwrap().count, 2);
            assert!(table.fput(h0));
            assert_eq!(table.get(h0).unwrap().count, 1);
            assert!(table.fput(h0), "last fput frees the object");
            assert!(table.get(h0).is_none());
            assert_eq!(table.inuse(), 1, "only h1 remains backed");

            // The handle and the object are recycled.
            let h2 = table.alloc_empty_file(0).unwrap();
            assert_eq!(h2, 0, "the freed handle slot is reused");
            assert_eq!(table.inuse(), 2);
            assert!(!table.fget(99));
            assert!(!table.fput(99));

            // Release the slab: the buddy page returns.
            table.free_table(&mut model).unwrap();
            assert_eq!(table.inuse(), 0);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn alloc_exhaustion_is_enomem() {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            let mut model = seeded_model();
            model
                .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 601)
                .unwrap();
            let mut table = new_table(&mut model);
            for _ in 0..MAX_FILES {
                table.alloc_empty_file(0).unwrap();
            }
            assert_eq!(table.alloc_empty_file(0), Err(-12), "-ENOMEM");
        })
        .unwrap()
        .join()
        .unwrap();
}
