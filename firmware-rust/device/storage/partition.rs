//! Only the exact explicitly provisioned CoreS3 legacy layout is writable.
use stackchan_super_core::storage::StorageError;
pub fn locate(table:&[u8],capacity:u32)->Result<(u32,u32),StorageError>{
    if capacity!=0x1000000||table.len()!=4096{return Err(StorageError::Unavailable);}
    let settings_base=u32::from_le_bytes(table[164..168].try_into().map_err(|_|StorageError::Invalid)?);
    if !(0xff0000..=0xffe000).contains(&settings_base)||settings_base%0x2000!=0{return Err(StorageError::Unavailable);}
    let entries:[(&[u8],u8,u8,u32,u32);6]=[
        (b"nvs",1,2,0x9000,0x6000),(b"phy_init",1,1,0xf000,0x1000),
        (b"factory",0,0,0x10000,0xf90000),(b"xs",0x40,1,0xfa0000,0x40000),
        (b"storage",1,0x82,0xfe0000,0x10000),(b"scsettings",1,0x40,settings_base,0x2000)];
    for (i,(name,kind,sub,base,len)) in entries.into_iter().enumerate(){
        let e=&table[i*32..i*32+32];
        if e[..2]!=[0xaa,0x50]||e[2]!=kind||e[3]!=sub||e[4..8]!=base.to_le_bytes()||e[8..12]!=len.to_le_bytes()||&e[12..12+name.len()]!=name||e[12+name.len()..28].iter().any(|&b|b!=0)||e[28..32]!=[0;4]{return Err(StorageError::Unavailable);}
    }
    if table[192..].iter().any(|&b|b!=0xff){return Err(StorageError::Invalid);}
    Ok((settings_base,0x2000))
}
