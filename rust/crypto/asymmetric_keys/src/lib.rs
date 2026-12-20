//! X.509 certificate parsing + keyring registry —
//! `crypto/asymmetric_keys/x509_cert_parser.c` (DER walk,
//! name fabrication, serial/skid extraction),
//! `x509_loader.c` (`x509_load_certificate_list`),
//! `x509_public_key.c` (description proposal),
//! `certs/system_keyring.c` (keyring allocation), pinned
//! v7.3.9.
//!
//! Scope: parse enough of a certificate to register it —
//! the outer SEQUENCE, tbsCertificate (serial, issuer,
//! subject, subjectPublicKeyInfo algorithm, extensions
//! for the subject key identifier), and the proposed
//! description `<subject>: <hex(skid|serial)>`. Public-key
//! math and signature verification are the recorded
//! honest absence (boot-invisible: nothing verifies a
//! signature before userspace).

#![no_std]

pub mod certs;

/// `-EINVAL` (errno.h).
pub const EINVAL: i32 = -22;
/// `-ENOMEM` (errno.h).
pub const ENOMEM: i32 = -12;
/// `-EKEYREJECTED` (errno.h).
pub const EKEYREJECTED: i32 = -126;

/// Maximum keyring entries modeled.
pub const KEYRING_MAX: usize = 32;

/// One DER element header: tag byte + content slice.
struct Der<'a> {
    tag: u8,
    value: &'a [u8],
    /// Byte offset just past this element.
    next: usize,
}

fn read_der(data: &[u8], pos: usize) -> Result<Der<'_>, i32> {
    if pos + 2 > data.len() {
        return Err(EINVAL);
    }
    let tag = data[pos];
    let mut i = pos + 1;
    let mut len = data[i] as usize;
    i += 1;
    if len & 0x80 != 0 {
        let n = len & 0x7f;
        if n == 0 || n > 4 || i + n > data.len() {
            return Err(EINVAL);
        }
        len = 0;
        for _ in 0..n {
            len = (len << 8) | data[i] as usize;
            i += 1;
        }
    }
    if i + len > data.len() {
        return Err(EINVAL);
    }
    Ok(Der {
        tag,
        value: &data[i..i + len],
        next: i + len,
    })
}

/// Decode an OBJECT IDENTIFIER into its dotted form.
fn oid_dotted(value: &[u8]) -> Result<[u8; 32], i32> {
    if value.is_empty() {
        return Err(EINVAL);
    }
    let mut out = [0u8; 32];
    let mut n = 0usize;
    let push = |out: &mut [u8; 32], n: &mut usize, byte: u8| {
        if *n >= out.len() {
            return Err(ENOMEM);
        }
        out[*n] = byte;
        *n += 1;
        Ok(())
    };
    push(&mut out, &mut n, b'0' + (value[0] / 40).min(9))?;
    push(&mut out, &mut n, b'.')?;
    push(&mut out, &mut n, b'0' + (value[0] % 40))?;
    let mut i = 1usize;
    while i < value.len() {
        let mut v: u32 = 0;
        loop {
            if i >= value.len() {
                return Err(EINVAL);
            }
            v = (v << 7) | (value[i] & 0x7f) as u32;
            let cont = value[i] & 0x80 != 0;
            i += 1;
            if !cont {
                break;
            }
        }
        push(&mut out, &mut n, b'.')?;
        // Decimal digits, most significant first.
        let mut digits = [0u8; 10];
        let mut nd = 0usize;
        let mut x = v;
        if x == 0 {
            digits[0] = b'0';
            nd = 1;
        } else {
            while x > 0 {
                digits[nd] = b'0' + (x % 10) as u8;
                x /= 10;
                nd += 1;
            }
        }
        for d in digits[..nd].iter().rev() {
            push(&mut out, &mut n, *d)?;
        }
    }
    Ok(out)
}

/// A parsed certificate (the fields registration needs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct X509Cert {
    /// Fabricated subject name (`x509_fabricate_name`).
    pub subject: [u8; 64],
    pub subject_len: usize,
    /// Raw serial number bytes (the INTEGER content).
    pub raw_serial: [u8; 32],
    pub raw_serial_len: usize,
    /// Raw subject key identifier (extension 2.5.29.14),
    /// if present.
    pub raw_skid: Option<[u8; 32]>,
    pub raw_skid_len: usize,
    /// SubjectPublicKeyInfo algorithm OID, dotted.
    pub key_algo_oid: [u8; 32],
    pub key_algo_len: usize,
}

impl X509Cert {
    pub const fn empty() -> Self {
        X509Cert {
            subject: [0; 64],
            subject_len: 0,
            raw_serial: [0; 32],
            raw_serial_len: 0,
            raw_skid: None,
            raw_skid_len: 0,
            key_algo_oid: [0; 32],
            key_algo_len: 0,
        }
    }

    /// The key description proposed by `x509_public_key.c`:
    /// `<subject>: <hex(skid or serial)>`.
    pub fn description(&self) -> ([u8; 128], usize) {
        let mut out = [0u8; 128];
        let mut n = 0usize;
        out[..self.subject_len].copy_from_slice(&self.subject[..self.subject_len]);
        n += self.subject_len;
        out[n] = b':';
        n += 1;
        out[n] = b' ';
        n += 1;
        let (bytes, len): (&[u8; 32], usize) = if self.raw_skid.is_some() {
            (&self.raw_skid.unwrap_or([0; 32]), self.raw_skid_len)
        } else {
            (&self.raw_serial, self.raw_serial_len)
        };
        for &b in &bytes[..len] {
            out[n] = hex_digit(b >> 4);
            n += 1;
            out[n] = hex_digit(b & 0xf);
            n += 1;
        }
        (out, n)
    }
}

fn hex_digit(v: u8) -> u8 {
    if v < 10 {
        b'0' + v
    } else {
        b'a' + (v - 10)
    }
}

/// Fabricate a name from the first CN / O / email RDN
/// attributes (`x509_fabricate_name`): `O: CN` when both
/// are present and CN does not start with O (first 7
/// bytes rule), else the single available component.
fn fabricate_name(
    cn: Option<(&[u8], usize)>,
    o: Option<(&[u8], usize)>,
    email: Option<(&[u8], usize)>,
) -> Result<([u8; 64], usize), i32> {
    let mut out = [0u8; 64];
    match (cn, o) {
        (Some((cn_b, cn_len)), Some((o_b, o_len))) => {
            let cn_starts_with_o = cn_len >= o_len && &cn_b[..o_len] == o_b;
            let cn_starts_with_o7 = cn_len >= 7 && o_len >= 7 && cn_b[..7] == o_b[..7];
            if cn_starts_with_o || cn_starts_with_o7 {
                if cn_len > out.len() {
                    return Err(ENOMEM);
                }
                out[..cn_len].copy_from_slice(&cn_b[..cn_len]);
                return Ok((out, cn_len));
            }
            if o_len + 2 + cn_len > out.len() {
                return Err(ENOMEM);
            }
            out[..o_len].copy_from_slice(&o_b[..o_len]);
            let mut n = o_len;
            out[n] = b':';
            n += 1;
            out[n] = b' ';
            n += 1;
            out[n..n + cn_len].copy_from_slice(&cn_b[..cn_len]);
            n += cn_len;
            Ok((out, n))
        }
        (Some((cn_b, cn_len)), _) => {
            if cn_len > out.len() {
                return Err(ENOMEM);
            }
            out[..cn_len].copy_from_slice(&cn_b[..cn_len]);
            Ok((out, cn_len))
        }
        (_, Some((o_b, o_len))) => {
            if o_len > out.len() {
                return Err(ENOMEM);
            }
            out[..o_len].copy_from_slice(&o_b[..o_len]);
            Ok((out, o_len))
        }
        (_, _) => match email {
            Some((e_b, e_len)) => {
                if e_len > out.len() {
                    return Err(ENOMEM);
                }
                out[..e_len].copy_from_slice(&e_b[..e_len]);
                Ok((out, e_len))
            }
            None => Ok((out, 0)),
        },
    }
}

/// Walk an RDNSequence, collecting the first CN (2.5.4.3),
/// O (2.5.4.10), and email (1.2.840.113549.1.9.1) values.
fn parse_name(value: &[u8]) -> Result<([u8; 64], usize), i32> {
    let mut cn: Option<(&[u8], usize)> = None;
    let mut o: Option<(&[u8], usize)> = None;
    let mut email: Option<(&[u8], usize)> = None;
    let mut pos = 0usize;
    while pos < value.len() {
        let rdn = read_der(value, pos)?;
        if rdn.tag != 0x31 {
            return Err(EINVAL);
        }
        pos = rdn.next;
        let mut m = 0usize;
        while m < rdn.value.len() {
            let atv = read_der(rdn.value, m)?;
            if atv.tag != 0x30 {
                return Err(EINVAL);
            }
            m = atv.next;
            let oid_el = read_der(atv.value, 0)?;
            if oid_el.tag != 0x06 {
                return Err(EINVAL);
            }
            let oid = oid_dotted(oid_el.value)?;
            let oid_len = oid.iter().position(|&c| c == 0).unwrap_or(oid.len());
            let val_el = read_der(atv.value, oid_el.next)?;
            let slot = match &oid[..oid_len] {
                b"2.5.4.3" => &mut cn,
                b"2.5.4.10" => &mut o,
                b"1.2.840.113549.1.9.1" => &mut email,
                _ => continue,
            };
            if slot.is_none() {
                *slot = Some((val_el.value, val_el.value.len()));
            }
        }
    }
    fabricate_name(cn, o, email)
}

/// Parse an X.509 certificate (the `x509_cert_parse`
/// subset): outer SEQUENCE, tbsCertificate, signature
/// algorithm, signature value.
pub fn parse_certificate(data: &[u8]) -> Result<X509Cert, i32> {
    let outer = read_der(data, 0)?;
    if outer.tag != 0x30 || outer.next != data.len() {
        return Err(EINVAL);
    }
    let mut cert = X509Cert::empty();
    let mut pos = 0usize;
    // tbsCertificate.
    let tbs = read_der(outer.value, pos)?;
    if tbs.tag != 0x30 {
        return Err(EINVAL);
    }
    pos = tbs.next;
    let mut p = 0usize;
    // Optional explicit version [0].
    let first = read_der(tbs.value, p)?;
    if first.tag == 0xa0 {
        p = first.next;
    }
    // Serial number INTEGER.
    let serial = read_der(tbs.value, p)?;
    if serial.tag != 0x02 || serial.value.len() > cert.raw_serial.len() {
        return Err(EINVAL);
    }
    cert.raw_serial[..serial.value.len()].copy_from_slice(serial.value);
    cert.raw_serial_len = serial.value.len();
    p = serial.next;
    // Signature algorithm (skip).
    p = read_der(tbs.value, p)?.next;
    // Issuer (skip; fabricate only the subject).
    p = read_der(tbs.value, p)?.next;
    // Validity (skip; the subject follows it).
    p = read_der(tbs.value, p)?.next;
    // Subject.
    let subject = read_der(tbs.value, p)?;
    if subject.tag != 0x30 {
        return Err(EINVAL);
    }
    let (name, nlen) = parse_name(subject.value)?;
    cert.subject = name;
    cert.subject_len = nlen;
    p = subject.next;
    // SubjectPublicKeyInfo.
    let spki = read_der(tbs.value, p)?;
    if spki.tag != 0x30 {
        return Err(EINVAL);
    }
    let alg = read_der(spki.value, 0)?;
    if alg.tag != 0x30 {
        return Err(EINVAL);
    }
    let oid_el = read_der(alg.value, 0)?;
    if oid_el.tag != 0x06 {
        return Err(EINVAL);
    }
    let oid = oid_dotted(oid_el.value)?;
    let oid_len = oid.iter().position(|&c| c == 0).unwrap_or(oid.len());
    cert.key_algo_oid = oid;
    cert.key_algo_len = oid_len;
    p = spki.next;
    // Remaining tbs elements: issuerUniqueID / subjectUniqueID
    // ([1]/[2]) and extensions ([3]).
    while p < tbs.value.len() {
        let el = read_der(tbs.value, p)?;
        if el.tag == 0xa3 {
            let ext_seq = read_der(el.value, 0)?;
            if ext_seq.tag != 0x30 {
                return Err(EINVAL);
            }
            let mut q = 0usize;
            while q < ext_seq.value.len() {
                let ext = read_der(ext_seq.value, q)?;
                if ext.tag != 0x30 {
                    return Err(EINVAL);
                }
                q = ext.next;
                let ext_oid = read_der(ext.value, 0)?;
                if ext_oid.tag != 0x06 {
                    return Err(EINVAL);
                }
                let oid = oid_dotted(ext_oid.value)?;
                let oid_len = oid.iter().position(|&c| c == 0).unwrap_or(oid.len());
                if &oid[..oid_len] == b"2.5.29.14" {
                    // extnValue OCTET STRING wrapping an
                    // OCTET STRING of the identifier bytes.
                    let r = ext_oid.next;
                    if r < ext.value.len() {
                        let v = read_der(ext.value, r)?;
                        if v.tag == 0x04 {
                            let inner = read_der(v.value, 0)?;
                            if inner.tag == 0x04 && inner.value.len() <= 32 {
                                cert.raw_skid = Some({
                                    let mut arr = [0u8; 32];
                                    arr[..inner.value.len()].copy_from_slice(inner.value);
                                    arr
                                });
                                cert.raw_skid_len = inner.value.len();
                            }
                        }
                    }
                }
            }
        }
        p = el.next;
    }
    // Outer signatureAlgorithm + signatureValue must exist
    // and consume the rest of the certificate.
    let sig_alg = read_der(outer.value, pos)?;
    let sig_val = read_der(outer.value, sig_alg.next)?;
    if sig_val.tag != 0x03 || sig_val.next != outer.value.len() {
        return Err(EINVAL);
    }
    Ok(cert)
}

/// One keyring entry (the registration record).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEntry {
    pub description: [u8; 128],
    pub description_len: usize,
}

/// A keyring (keyring_alloc + key_create_or_update model):
/// entries keyed by description; a duplicate description
/// updates in place instead of adding a second entry.
#[derive(Clone, Debug)]
pub struct Keyring {
    pub name: [u8; 32],
    pub name_len: usize,
    pub entries: [Option<KeyEntry>; KEYRING_MAX],
    pub n_entries: usize,
}

impl Keyring {
    pub const fn new() -> Self {
        Keyring {
            name: [0; 32],
            name_len: 0,
            entries: [const { None }; KEYRING_MAX],
            n_entries: 0,
        }
    }

    pub fn alloc(name: &[u8]) -> Result<Self, i32> {
        if name.is_empty() || name.len() >= 32 {
            return Err(EINVAL);
        }
        let mut kr = Keyring::new();
        kr.name[..name.len()].copy_from_slice(name);
        kr.name_len = name.len();
        Ok(kr)
    }

    /// Const equivalent of `alloc` for static initializers.
    pub const fn alloc_const(name: &[u8]) -> Self {
        let mut kr = Keyring::new();
        let mut i = 0;
        while i < name.len() && i < 32 {
            kr.name[i] = name[i];
            i += 1;
        }
        kr.name_len = name.len();
        kr
    }

    /// `key_create_or_update`: insert by description, or
    /// update the existing entry. `-ENOMEM` when full.
    pub fn create_or_update(
        &mut self,
        description: &[u8; 128],
        description_len: usize,
    ) -> Result<(), i32> {
        for entry in self.entries[..self.n_entries].iter().flatten() {
            if entry.description_len == description_len
                && entry.description[..description_len] == description[..description_len]
            {
                return Ok(());
            }
        }
        if self.n_entries >= KEYRING_MAX {
            return Err(ENOMEM);
        }
        let mut e = KeyEntry {
            description: [0; 128],
            description_len,
        };
        e.description[..description_len].copy_from_slice(&description[..description_len]);
        self.entries[self.n_entries] = Some(e);
        self.n_entries += 1;
        Ok(())
    }
}

impl Default for Keyring {
    fn default() -> Self {
        Self::new()
    }
}

/// `x509_load_certificate_list` (x509_loader.c): walk
/// certificates framed by `0x30 0x82` long-form lengths,
/// parse each and register it in `keyring`. Descriptions
/// are written in order into `descriptions`; the return
/// value is the count loaded. A malformed frame stops the
/// walk with the parse error.
pub fn x509_load_certificate_list(
    data: &[u8],
    keyring: &mut Keyring,
    descriptions: &mut [([u8; 128], usize); 8],
) -> Result<usize, i32> {
    let mut p = 0usize;
    let mut loaded = 0usize;
    while p < data.len() {
        if data.len() - p < 4 || data[p] != 0x30 || data[p + 1] != 0x82 {
            return Err(EINVAL);
        }
        let plen = ((data[p + 2] as usize) << 8) | data[p + 3] as usize;
        let total = plen + 4;
        if p + total > data.len() {
            return Err(EINVAL);
        }
        let cert = parse_certificate(&data[p..p + total])?;
        let (desc, dlen) = cert.description();
        keyring.create_or_update(&desc, dlen)?;
        if loaded >= descriptions.len() {
            return Err(ENOMEM);
        }
        descriptions[loaded] = (desc, dlen);
        loaded += 1;
        p += total;
    }
    Ok(loaded)
}
