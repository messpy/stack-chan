#[path = "../device/storage/partition.rs"]
mod partition;

fn legacy_table() -> [u8; 4096] {
    let mut table = [0xff; 4096];
    let partitions = [
        ("nvs", 1, 2, 0x9000u32, 0x6000u32),
        ("phy_init", 1, 1, 0xf000, 0x1000),
        ("factory", 0, 0, 0x10000, 0xf90000),
        ("xs", 0x40, 1, 0xfa0000, 0x40000),
        ("storage", 1, 0x82, 0xfe0000, 0x10000),
    ];
    for (entry, (name, kind, subtype, offset, size)) in table.chunks_exact_mut(32).zip(partitions) {
        entry.fill(0);
        entry[..4].copy_from_slice(&[0xaa, 0x50, kind, subtype]);
        entry[4..8].copy_from_slice(&offset.to_le_bytes());
        entry[8..12].copy_from_slice(&size.to_le_bytes());
        entry[12..12 + name.len()].copy_from_slice(name.as_bytes());
    }
    table
}

fn with_settings(mut table: [u8; 4096], offset: u32) -> [u8; 4096] {
    table[160..192].fill(0);
    table[160..164].copy_from_slice(&[0xaa, 0x50, 1, 0x40]);
    table[164..168].copy_from_slice(&offset.to_le_bytes());
    table[168..172].copy_from_slice(&0x2000u32.to_le_bytes());
    table[172..182].copy_from_slice(b"scsettings");
    table
}

#[test]
fn uses_the_recorded_offset_for_either_existing_settings_layout() {
    for base in (0xff0000..=0xffe000).step_by(0x2000).chain([0xff9000]) {
        assert_eq!(
            partition::locate(&with_settings(legacy_table(), base), 16 << 20),
            Ok((base, 8192))
        );
    }
}

#[test]
fn refuses_missing_unknown_or_corrupted_settings_layouts() {
    assert!(partition::locate(&legacy_table(), 16 << 20).is_err());
    assert!(partition::locate(&with_settings(legacy_table(), 0xff1000), 16 << 20).is_err());
    let mut corrupt = with_settings(legacy_table(), 0xff9000);
    corrupt[191] = 1;
    assert!(partition::locate(&corrupt, 16 << 20).is_err());
    corrupt[191] = 0;
    corrupt[192] = 0;
    assert!(partition::locate(&corrupt, 16 << 20).is_err());
}
