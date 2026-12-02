use crate::boot::{u16_at, u32_at};
use crate::fat::FileSystem;
use crate::Result;

#[derive(Clone, Debug)]
pub struct Entry {
    pub offset: usize,
    pub raw: [u8; 32],
    pub long_entries: Vec<usize>,
}

impl Entry {
    pub fn name(&self) -> String {
        let base = String::from_utf8_lossy(&self.raw[..8])
            .trim_end()
            .to_string();
        let extension = String::from_utf8_lossy(&self.raw[8..11])
            .trim_end()
            .to_string();
        if extension.is_empty() {
            base
        } else {
            format!("{}.{}", base, extension)
        }
    }

    pub fn is_directory(&self) -> bool {
        self.raw[11] & 0x10 != 0
    }

    pub fn check_writable(&self) -> Result<()> {
        if self.raw[11] & 1 != 0 {
            return Err(format!("{} has the read-only attribute", self.name()));
        }
        Ok(())
    }

    pub fn cluster(&self) -> u32 {
        ((u16_at(&self.raw, 20) as u32) << 16 | u16_at(&self.raw, 26) as u32) & 0x0fff_ffff
    }

    pub fn set_cluster(&mut self, cluster: u32) {
        self.raw[20..22].copy_from_slice(&((cluster >> 16) as u16).to_le_bytes());
        self.raw[26..28].copy_from_slice(&(cluster as u16).to_le_bytes());
    }

    pub fn size(&self) -> u32 {
        u32_at(&self.raw, 28)
    }

    pub fn set_size(&mut self, size: u32) {
        self.raw[28..32].copy_from_slice(&size.to_le_bytes());
    }

    pub fn new(name: [u8; 11], directory: bool, cluster: u32) -> Self {
        let mut entry = Self {
            offset: 0,
            raw: [0; 32],
            long_entries: Vec::new(),
        };
        entry.raw[..11].copy_from_slice(&name);
        entry.raw[11] = if directory { 0x10 } else { 0x20 };
        entry.set_cluster(cluster);
        entry
    }
}

pub fn short_name(name: &str) -> Result<[u8; 11]> {
    let mut parts = name.split('.');
    let base = parts.next().unwrap_or("");
    let extension = parts.next();
    let invalid = |part: &str| {
        part.bytes()
            .any(|byte| !byte.is_ascii_alphanumeric() && !b"$%'-_@~`!(){}^#&".contains(&byte))
    };
    if base.is_empty()
        || base.len() > 8
        || invalid(base)
        || parts.next().is_some()
        || extension.map_or(false, |ext| ext.is_empty() || ext.len() > 3 || invalid(ext))
    {
        return Err("Use a valid short name: 1 to 8 characters, optional 1 to 3 extension".into());
    }
    let mut raw = [b' '; 11];
    raw[..base.len()].copy_from_slice(base.to_ascii_uppercase().as_bytes());
    if let Some(extension) = extension {
        raw[8..8 + extension.len()].copy_from_slice(extension.to_ascii_uppercase().as_bytes());
    }
    Ok(raw)
}

impl FileSystem {
    fn directory_slots(&self, directory: u32) -> Result<Vec<usize>> {
        if directory == 0 {
            return Err("Directory has no allocated cluster".into());
        }
        let mut slots = Vec::new();
        for cluster in self.chain(directory)? {
            let start = self.disk.boot.cluster_offset(cluster)?;
            for offset in (start..start + self.disk.boot.cluster_size()).step_by(32) {
                slots.push(offset);
            }
        }
        Ok(slots)
    }

    pub fn entries(&self, directory: u32) -> Result<Vec<Entry>> {
        let mut entries = Vec::new();
        let mut long_entries = Vec::new();
        for offset in self.directory_slots(directory)? {
            let bytes = self.disk.read(offset, 32)?;
            if bytes[0] == 0 {
                break;
            }
            if bytes[0] == 0xe5 {
                long_entries.clear();
                continue;
            }
            if bytes[11] == 0x0f {
                long_entries.push(offset);
                continue;
            }
            if bytes[11] & 0x08 == 0 {
                let mut raw = [0; 32];
                raw.copy_from_slice(bytes);
                entries.push(Entry {
                    offset,
                    raw,
                    long_entries: std::mem::take(&mut long_entries),
                });
            }
            long_entries.clear();
        }
        Ok(entries)
    }

    pub fn find(&self, directory: u32, name: &str) -> Result<Option<Entry>> {
        Ok(self
            .entries(directory)?
            .into_iter()
            .find(|entry| entry.name().eq_ignore_ascii_case(name)))
    }

    pub fn lookup(&self, directory: u32, name: &str) -> Result<Entry> {
        self.find(directory, name)?
            .ok_or_else(|| format!("{} does not exist", name))
    }

    pub fn save_entry(&mut self, entry: &Entry) -> Result<()> {
        self.disk.write(entry.offset, &entry.raw)
    }

    pub fn add_entry(&mut self, directory: u32, raw: &[u8; 32]) -> Result<()> {
        let slots = self.directory_slots(directory)?;
        for (index, offset) in slots.iter().enumerate() {
            let marker = self.disk.read(*offset, 1)?[0];
            if marker == 0 || marker == 0xe5 {
                // A zero entry ends the directory. Keep that marker after the inserted entry.
                if marker == 0 {
                    if let Some(next) = slots.get(index + 1) {
                        self.disk.write(*next, &[0])?;
                    }
                }
                return self.disk.write(*offset, raw);
            }
        }
        if slots.len() >= 65536 {
            return Err("Directory has reached the FAT limit of 65536 entries".into());
        }
        let chain = self.chain(directory)?;
        let cluster = self.allocate(1)?[0];
        self.set_next(*chain.last().ok_or("Directory has no clusters")?, cluster)?;
        let offset = self.disk.boot.cluster_offset(cluster)?;
        self.disk.write(offset, raw)
    }

    pub fn create(&mut self, parent: u32, name: &str, directory: bool) -> Result<()> {
        let name_bytes = short_name(name)?;
        if self.find(parent, name)?.is_some() {
            return Err(format!("{} already exists", name));
        }
        let cluster = if directory { self.allocate(1)?[0] } else { 0 };
        let entry = Entry::new(name_bytes, directory, cluster);
        if directory {
            let offset = self.disk.boot.cluster_offset(cluster)?;
            let dot = Entry::new(*b".          ", true, cluster);
            let parent_cluster = if parent == self.disk.boot.root_cluster {
                0
            } else {
                parent
            };
            let dotdot = Entry::new(*b"..         ", true, parent_cluster);
            self.disk.write(offset, &dot.raw)?;
            self.disk.write(offset + 32, &dotdot.raw)?;
        }
        self.add_entry(parent, &entry.raw)
    }

    pub fn remove_long_entries(&mut self, entry: &Entry) -> Result<()> {
        for offset in &entry.long_entries {
            self.disk.write(*offset, &[0xe5])?;
        }
        Ok(())
    }

    pub fn erase_entry(&mut self, entry: &Entry) -> Result<()> {
        self.remove_long_entries(entry)?;
        self.disk.write(entry.offset, &[0xe5])
    }

    pub fn file_chain(&self, entry: &Entry) -> Result<Vec<u32>> {
        let chain = self.chain(entry.cluster())?;
        if entry.size() as u64 > chain.len() as u64 * self.disk.boot.cluster_size() as u64 {
            return Err(format!(
                "Corrupt file: {} is larger than its cluster chain",
                entry.name()
            ));
        }
        Ok(chain)
    }

    pub fn read_file(&self, entry: &Entry, offset: u32, count: u64) -> Result<Vec<u8>> {
        if offset > entry.size() {
            return Err("Offset is past the end of the file".into());
        }
        let chain = self.file_chain(entry)?;
        let length = count.min((entry.size() - offset) as u64) as usize;
        let mut data = Vec::with_capacity(length);
        let cluster_size = self.disk.boot.cluster_size();
        let mut position = offset as usize;
        while data.len() < length {
            let within = position % cluster_size;
            let count = (length - data.len()).min(cluster_size - within);
            let start = self
                .disk
                .boot
                .cluster_offset(chain[position / cluster_size])?;
            data.extend_from_slice(self.disk.read(start + within, count)?);
            position += count;
        }
        Ok(data)
    }

    pub fn write_file(&mut self, entry: &mut Entry, offset: u32, bytes: &[u8]) -> Result<()> {
        entry.check_writable()?;
        if offset > entry.size() {
            return Err("Offset is past the end of the file".into());
        }
        let end = offset as u64 + bytes.len() as u64;
        if end > u32::MAX as u64 {
            return Err("Write would exceed the FAT32 file size limit".into());
        }
        let mut chain = self.file_chain(entry)?;
        if bytes.is_empty() {
            return Ok(());
        }
        let cluster_size = self.disk.boot.cluster_size();
        let needed = (end as usize + cluster_size - 1) / cluster_size;
        if needed > chain.len() {
            let extra = self.allocate(needed - chain.len())?;
            if let Some(last) = chain.last() {
                self.set_next(*last, extra[0])?;
            } else {
                entry.set_cluster(extra[0]);
            }
            chain.extend(extra);
        }
        let mut written = 0;
        while written < bytes.len() {
            let position = offset as usize + written;
            let within = position % cluster_size;
            let count = (bytes.len() - written).min(cluster_size - within);
            let start = self
                .disk
                .boot
                .cluster_offset(chain[position / cluster_size])?;
            self.disk
                .write(start + within, &bytes[written..written + count])?;
            written += count;
        }
        entry.set_size(entry.size().max(end as u32));
        entry.raw[11] |= 0x20;
        self.save_entry(entry)
    }
}
