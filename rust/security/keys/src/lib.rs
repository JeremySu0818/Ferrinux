//! `security/keys/key.c` subset (pinned v7.3.9):
//! `register_key_type` (the `key_types` list; duplicate
//! name → -EEXIST, success prints
//! `Key type %s registered`) and the `keyring_alloc`
//! name allocation used by `dns_resolver_init`.
//!
//! Honest absences: key instantiation, restriction
//! policies, and keyring link semantics. Only the
//! registration-level state exercised at init is modeled.

#![no_std]

pub const EEXIST: i32 = 17;
pub const ENOMEM: i32 = 12;
pub const EINVAL: i32 = 22;

/// A `struct key_type` registration entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyType {
    pub name: [u8; 32],
    pub name_len: usize,
}

/// A `keyring_alloc`'d keyring handle (name only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyringAlloc {
    pub name: [u8; 32],
    pub name_len: usize,
}

#[derive(Clone, Debug)]
pub struct KeyTypes {
    pub types: [Option<KeyType>; 32],
    pub n: usize,
    pub keyrings: [Option<KeyringAlloc>; 16],
    pub n_keyrings: usize,
}

impl Default for KeyTypes {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyTypes {
    pub const fn new() -> Self {
        KeyTypes {
            types: [const { None }; 32],
            n: 0,
            keyrings: [const { None }; 16],
            n_keyrings: 0,
        }
    }

    /// `keyring_alloc` (security/keys/keyring.c): allocate
    /// a named keyring; duplicate names are distinct
    /// allocations in C, so only capacity fails here.
    pub fn keyring_alloc(&mut self, name: &[u8]) -> Result<KeyringAlloc, i32> {
        if name.is_empty() || name.len() >= 32 || self.n_keyrings >= self.keyrings.len() {
            return Err(ENOMEM);
        }
        let mut kr = KeyringAlloc {
            name: [0; 32],
            name_len: 0,
        };
        kr.name[..name.len()].copy_from_slice(name);
        kr.name_len = name.len();
        self.keyrings[self.n_keyrings] = Some(kr);
        self.n_keyrings += 1;
        Ok(kr)
    }

    /// `register_key_type` (key.c:1243): duplicate name →
    /// -EEXIST; on success the payload prints
    /// `Key type <name> registered` (the C print is inside
    /// this function, gated on the store).
    pub fn register_key_type(&mut self, name: &[u8]) -> i32 {
        if name.is_empty() || name.len() >= 32 {
            return EINVAL;
        }
        if self.types[..self.n]
            .iter()
            .flatten()
            .any(|t| &t.name[..t.name_len] == name)
        {
            return -EEXIST;
        }
        if self.n >= self.types.len() {
            return -ENOMEM;
        }
        let mut t = KeyType {
            name: [0; 32],
            name_len: 0,
        };
        t.name[..name.len()].copy_from_slice(name);
        t.name_len = name.len();
        self.types[self.n] = Some(t);
        self.n += 1;
        0
    }

    pub fn is_registered(&self, name: &[u8]) -> bool {
        self.types[..self.n]
            .iter()
            .flatten()
            .any(|t| &t.name[..t.name_len] == name)
    }
}

/// `dns_resolver_init` (net/dns_resolver/dns_key.c:335):
/// allocate the `.dns_resolver` keyring, then register
/// the `dns_resolver` key type.
pub fn dns_resolver_init(keys: &mut KeyTypes) -> i32 {
    if keys.keyring_alloc(b".dns_resolver").is_err() {
        return -ENOMEM;
    }
    keys.register_key_type(b"dns_resolver")
}
