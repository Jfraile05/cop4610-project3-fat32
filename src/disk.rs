//! In-memory copy of the image file. Each write remembers the original contents of the
//! sectors it touches, so a failed command can be undone before anything reaches the file.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::boot::BootSector;
use crate::Result;

pub struct Disk {
    file: File,
    /// Entire image contents.
    bytes: Vec<u8>,
    pub boot: BootSector,
    /// Sector start offset mapped to that sector's contents before the current command.
    original_sectors: BTreeMap<usize, Vec<u8>>,
    /// Set when writing to the image file fails; the shell stops after that.
    pub failed: bool,
}

impl Disk {
    /// Opens the image for reading and writing, loads it into memory, and parses the boot
    /// sector. Fails if the file is missing, unreadable, or not FAT32.
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|error| format!("Cannot open {}: {}", path.display(), error))?;
        if !file.metadata().map_err(|e| e.to_string())?.is_file() {
            return Err("The image must be a regular file".into());
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        let boot = BootSector::parse(&bytes)?;
        Ok(Self {
            file,
            bytes,
            boot,
            original_sectors: BTreeMap::new(),
            failed: false,
        })
    }

    /// Size of the image file in bytes.
    pub fn size(&self) -> usize {
        self.bytes.len()
    }

    /// Borrows `length` bytes at `offset`, refusing reads past the end of the volume.
    pub fn read(&self, offset: usize, length: usize) -> Result<&[u8]> {
        let end = offset.checked_add(length).ok_or("Image offset overflow")?;
        if end > self.boot.volume_bytes {
            return Err("Attempt to read outside the FAT32 volume".into());
        }
        Ok(&self.bytes[offset..end])
    }

    /// Changes bytes in memory only. The first time a sector is touched in a command, its
    /// old contents are saved for `rollback` and so `commit` knows what to write.
    pub fn write(&mut self, offset: usize, bytes: &[u8]) -> Result<()> {
        self.read(offset, bytes.len())?;
        if bytes.is_empty() {
            return Ok(());
        }
        let sector_size = self.boot.bytes_per_sector;
        let last = (offset + bytes.len() - 1) / sector_size;
        for sector in offset / sector_size..=last {
            let start = sector * sector_size;
            self.original_sectors
                .entry(start)
                .or_insert_with(|| self.bytes[start..start + sector_size].to_vec());
        }
        self.bytes[offset..offset + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    /// Restores every sector changed since the last commit.
    pub fn rollback(&mut self) {
        for (start, original) in &self.original_sectors {
            self.bytes[*start..*start + original.len()].copy_from_slice(original);
        }
        self.original_sectors.clear();
    }

    /// Writes the changed sectors to the image file and syncs it. If the host write fails,
    /// tries to put the old sectors back and marks the disk as failed.
    pub fn commit(&mut self) -> Result<()> {
        if self.original_sectors.is_empty() {
            return Ok(());
        }
        // Command errors never reach the image. Keep old sectors for I/O failure recovery too.
        let result = (|| -> std::io::Result<()> {
            for (start, old) in &self.original_sectors {
                self.file.seek(SeekFrom::Start(*start as u64))?;
                self.file
                    .write_all(&self.bytes[*start..*start + old.len()])?;
            }
            self.file.sync_all()
        })();
        if let Err(error) = result {
            self.failed = true;
            let mut restored = true;
            for (start, old) in &self.original_sectors {
                let result = self.file.seek(SeekFrom::Start(*start as u64));
                if result.is_err() || self.file.write_all(old).is_err() {
                    restored = false;
                }
            }
            restored &= self.file.sync_all().is_ok();
            self.rollback();
            let recovery = if restored {
                "original sectors restored"
            } else {
                "recovery failed; check the image before using it"
            };
            return Err(format!("Image write failed: {}; {}", error, recovery));
        }
        self.original_sectors.clear();
        Ok(())
    }
}
