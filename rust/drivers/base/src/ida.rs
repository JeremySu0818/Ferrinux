//! The ID allocator (`lib/idr.c`'s `ida` subset):
//! `ida_alloc` (lowest free), `ida_free`, `ida_destroy`.
//! Fixed-capacity bitmap: 256 words = 16384 ids.

pub const IDA_MAX: usize = 16384;

#[derive(Clone, Debug)]
pub struct Ida {
    pub bits: [u64; IDA_MAX / 64],
}

impl Default for Ida {
    fn default() -> Self {
        Ida {
            bits: [0; IDA_MAX / 64],
        }
    }
}

impl Ida {
    pub fn new() -> Self {
        Ida::default()
    }

    /// `ida_alloc()` (lib/idr.c): the lowest free id, or
    /// `-ENOMEM` when the bitmap is exhausted.
    pub fn ida_alloc(&mut self) -> i32 {
        for (wi, word) in self.bits.iter_mut().enumerate() {
            if *word != u64::MAX {
                let bit = (!*word).trailing_zeros() as usize;
                *word |= 1u64 << bit;
                return (wi * 64 + bit) as i32;
            }
        }
        -12 // -ENOMEM
    }

    /// `ida_free()` (lib/idr.c): clear the bit.
    pub fn ida_free(&mut self, id: i32) {
        if id >= 0 && (id as usize) < IDA_MAX {
            self.bits[id as usize / 64] &= !(1u64 << (id as usize % 64));
        }
    }

    /// `ida_destroy()` (lib/idr.c): clear all bits.
    pub fn ida_destroy(&mut self) {
        self.bits = [0; IDA_MAX / 64];
    }

    pub fn is_allocated(&self, id: i32) -> bool {
        id >= 0 && (id as usize) < IDA_MAX && (self.bits[id as usize / 64] >> (id as usize % 64)) & 1 == 1
    }
}
