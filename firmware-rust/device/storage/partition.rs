//! Only the exact explicitly provisioned CoreS3 legacy layouts are writable.
use stackchan_super_core::storage::StorageError;

pub fn locate(table: &[u8], capacity: u32) -> Result<(u32, u32), StorageError> {
    if capacity != 0x1000000 || table.len() != 4096 {
        return Err(StorageError::Unavailable);
    }

    let legacy: [(&[u8], u8, u8, u32, u32); 5] = [
        (b"nvs", 1, 2, 0x9000, 0x6000),
        (b"phy_init", 1, 1, 0xf000, 0x1000),
        (b"factory", 0, 0, 0x10000, 0xf90000),
        (b"xs", 0x40, 1, 0xfa0000, 0x40000),
        (b"storage", 1, 0x82, 0xfe0000, 0x10000),
    ];
    let settings = &table[160..192];
    let base = u32::from_le_bytes(settings[4..8].try_into().unwrap());
    // The existing partition is authoritative. Both locations correspond to
    // the same two-sector settings journal and require explicit provisioning.
    if base != 0xff9000 && (!(0xff0000..=0xffe000).contains(&base) || base % 0x2000 != 0) {
        return Err(StorageError::Unavailable);
    }
    let expected = legacy.into_iter().chain([(b"scsettings".as_slice(), 1, 0x40, base, 0x2000)]);
    for (entry, (name, kind, subtype, offset, size)) in table.chunks_exact(32).zip(expected) {
        if entry[..2] != [0xaa, 0x50]
            || entry[2] != kind
            || entry[3] != subtype
            || entry[4..8] != offset.to_le_bytes()
            || entry[8..12] != size.to_le_bytes()
            || &entry[12..12 + name.len()] != name
            || entry[12 + name.len()..28].iter().any(|&byte| byte != 0)
            || entry[28..32] != [0; 4]
        {
            return Err(StorageError::Unavailable);
        }
    }
    if table[192..].iter().any(|&byte| byte != 0xff) {
        return Err(StorageError::Invalid);
    }
    Ok((base, 0x2000))
}
