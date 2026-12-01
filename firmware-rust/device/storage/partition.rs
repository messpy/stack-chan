//! Validate ESP-IDF partition entries before allowing settings writes.
use stackchan_super_core::storage::StorageError;
pub fn locate(table:&[u8],capacity:u32)->Result<(u32,u32),StorageError>{
    let mut found=None;
    let mut ended=false;
    for e in table.chunks_exact(32){
        if e[..2]==[0xff,0xff] || e[..2]==[0xeb,0xeb]{ended=true;break;}
        if e[..2]!=[0xaa,0x50]{return Err(StorageError::Invalid);}
        let offset=u32::from_le_bytes(e[4..8].try_into().map_err(|_|StorageError::Invalid)?);
        let size=u32::from_le_bytes(e[8..12].try_into().map_err(|_|StorageError::Invalid)?);
        if size==0 || offset<0x9000 || offset.checked_add(size).ok_or(StorageError::Invalid)?>capacity{return Err(StorageError::Invalid);}
        if &e[12..22]==b"scsettings" && e[22]==0 {
            if found.is_some() || e[2]!=1 || e[3]!=0x40 || offset<0x10000 || offset%4096!=0 || size!=8192 || e[28..32]!=[0;4] {
                return Err(StorageError::Invalid);
            }
            found=Some((offset,size));
        }
    }
    if !ended{return Err(StorageError::Invalid);}
    let (base,len)=found.ok_or(StorageError::Unavailable)?;
    for e in table.chunks_exact(32){
        if e[..2]!=[0xaa,0x50]{break;}
        if &e[12..22]==b"scsettings" && e[22]==0{continue;}
        let o=u32::from_le_bytes(e[4..8].try_into().map_err(|_|StorageError::Invalid)?);
        let n=u32::from_le_bytes(e[8..12].try_into().map_err(|_|StorageError::Invalid)?);
        if o<base+len && base<o+n{return Err(StorageError::Invalid);}
    }
    Ok((base,len))
}
