//! Bounded sector adapter and ordered upload accounting for FAT32.
use lamfat::{IoBase, Read, Seek, SeekFrom, Write};

pub trait Sectors {
    fn read(&self, lba: u32, out: &mut [u8; 512]) -> Result<(), ()>;
    fn write_verified(&self, lba: u32, data: &[u8; 512]) -> Result<(), ()>;
}

pub struct Partition<B> {
    sectors: B,
    first: u32,
    size: u64,
    position: u64,
}

impl<B: Sectors> Partition<B> {
    pub fn new(sectors: B, first: u32, count: u32) -> Option<Self> {
        first.checked_add(count)?;
        if count == 0 { return None; }
        Some(Self { sectors, first, size: u64::from(count) * 512, position: 0 })
    }

    fn span(&self, requested: usize) -> (u32, usize, usize) {
        let offset = (self.position % 512) as usize;
        let count = requested.min(512 - offset).min((self.size - self.position).min(512) as usize);
        (self.first + (self.position / 512) as u32, offset, count)
    }
}

impl<B: Sectors> IoBase for Partition<B> {
    type Error = ();
}

impl<B: Sectors> Read for Partition<B> {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, ()> {
        let (lba, offset, count) = self.span(out.len());
        if count == 0 { return Ok(0); }
        let mut sector = [0; 512];
        self.sectors.read(lba, &mut sector)?;
        out[..count].copy_from_slice(&sector[offset..offset + count]);
        self.position += count as u64;
        Ok(count)
    }
}

impl<B: Sectors> Write for Partition<B> {
    fn write(&mut self, data: &[u8]) -> Result<usize, ()> {
        let (lba, offset, count) = self.span(data.len());
        if count == 0 { return Ok(0); }
        if count == 512 {
            self.sectors.write_verified(lba, data[..512].try_into().map_err(|_| ())?)?;
        } else {
            let mut sector = [0; 512];
            self.sectors.read(lba, &mut sector)?;
            sector[offset..offset + count].copy_from_slice(&data[..count]);
            self.sectors.write_verified(lba, &sector)?;
        }
        self.position += count as u64;
        Ok(count)
    }

    fn flush(&mut self) -> Result<(), ()> {
        // Writes are synchronous and verified by the sector adapter.
        Ok(())
    }
}

impl<B: Sectors> Seek for Partition<B> {
    fn seek(&mut self, position: SeekFrom) -> Result<u64, ()> {
        let offset = match position {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::Current(delta) => self.position.checked_add_signed(delta),
            SeekFrom::End(delta) => self.size.checked_add_signed(delta),
        }.filter(|&offset| offset <= self.size).ok_or(())?;
        self.position = offset;
        Ok(offset)
    }
}

/// A single FAT path component. The library's short-name generator requires
/// an ASCII first byte. The upload endpoint prefixes non-ASCII names.
pub fn valid_basename(name: &str) -> bool {
    name.as_bytes().first().is_some_and(u8::is_ascii) && name.len() <= 96
        && !name.starts_with([' ', '.']) && !name.ends_with([' ', '.'])
        && !name.chars().any(|ch| ch.is_control() || "/\\:\"*?<>|".contains(ch))
}

pub struct Progress {
    expected: u32,
    offset: u32,
    crc: u32,
}

impl Progress {
    pub fn new(expected: u32) -> Self {
        Self { expected, offset: 0, crc: !0 }
    }

    pub fn accepts(&self, offset: u32, size: usize) -> bool {
        offset == self.offset && size > 0 && size <= (self.expected - self.offset) as usize
    }

    /// Call only after the storage write succeeds.
    pub fn written(&mut self, offset: u32, bytes: &[u8]) -> Option<u32> {
        if !self.accepts(offset, bytes.len()) { return None; }
        for &byte in bytes {
            self.crc ^= u32::from(byte);
            for _ in 0..8 {
                self.crc = (self.crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(self.crc & 1));
            }
        }
        self.offset += bytes.len() as u32;
        Some(self.offset)
    }

    pub fn verified(&self, crc32: u32) -> bool {
        self.offset == self.expected && !self.crc == crc32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;
    use lamfat::{FileSystem, FormatVolumeOptions, FsOptions};

    extern crate std;
    struct Memory(RefCell<std::vec::Vec<u8>>);
    impl Sectors for &Memory {
        fn read(&self, lba: u32, out: &mut [u8;512]) -> Result<(), ()> {
            let from = lba as usize * 512;
            out.copy_from_slice(&self.0.borrow()[from..from + 512]);
            Ok(())
        }
        fn write_verified(&self, lba: u32, data: &[u8;512]) -> Result<(), ()> {
            let from = lba as usize * 512;
            self.0.borrow_mut()[from..from + 512].copy_from_slice(data);
            Ok(())
        }
    }

    #[test]
    fn bounded_partition_preserves_neighbors_and_publishes_completed_file() {
        const SECTORS: u32 = 67_000;
        let media = Memory(RefCell::new(std::vec![0x77; (SECTORS as usize + 2) * 512]));
        let mut disk = Partition::new(&media, 1, SECTORS).unwrap();
        lamfat::format_volume(&mut disk, FormatVolumeOptions::new().total_sectors(SECTORS)
            .fat_type(lamfat::FatType::Fat32).bytes_per_cluster(512)).unwrap();
        let fs = FileSystem::new(Partition::new(&media, 1, SECTORS).unwrap(), FsOptions::new()).unwrap();
        let root = fs.root_dir();
        let mut previous = root.create_file("existing.txt").unwrap();
        previous.write_all(b"keep").unwrap();
        previous.flush().unwrap();
        drop(previous);
        let mut stage = root.create_file("SC000001.TMP").unwrap();
        stage.write_all(&[17; 800]).unwrap();
        stage.flush().unwrap();
        drop(stage);
        assert!(root.open_file("file-画像.png").is_err());
        assert!(matches!(root.rename("SC000001.TMP", &root, "existing.txt"), Err(lamfat::Error::AlreadyExists)));
        root.rename("SC000001.TMP", &root, "file-画像.png").unwrap();
        assert!(root.open_file("SC000001.TMP").is_err());
        let mut image = root.open_file("file-画像.png").unwrap();
        let mut bytes = [0; 800];
        image.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes, [17; 800]);
        let mut keep = [0; 4];
        root.open_file("existing.txt").unwrap().read_exact(&mut keep).unwrap();
        assert_eq!(&keep, b"keep");
        assert!(media.0.borrow()[..512].iter().all(|&b| b == 0x77));
        assert!(media.0.borrow()[(SECTORS as usize + 1) * 512..].iter().all(|&b| b == 0x77));
    }

    #[test]
    fn requires_ordered_exact_size_and_checksum() {
        let mut progress = Progress::new(9);
        assert_eq!(progress.written(0, b"1234"), Some(4));
        assert!(!progress.verified(0xcbf43926));
        assert_eq!(progress.written(0, b"1234"), None);
        assert_eq!(progress.written(4, b"56789"), Some(9));
        assert!(progress.verified(0xcbf43926));
        assert!(!progress.verified(0));
        assert!(valid_basename("Supernisite.wav"));
        assert!(valid_basename("file-朝の動画.mp4"));
        assert!(!valid_basename("朝の動画.mp4"));
        assert!(!valid_basename("../escape.txt"));
    }
}
