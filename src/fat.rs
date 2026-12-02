use std::collections::HashSet;
use std::path::Path;

use crate::boot::u32_at;
use crate::disk::Disk;
use crate::Result;

pub const EOC: u32 = 0x0fff_ffff;

pub struct FileSystem {
    pub disk: Disk,
    fat_changed: bool,
}

impl FileSystem {
    pub fn open(path: &Path) -> Result<Self> {
        let fs = Self {
            disk: Disk::open(path)?,
            fat_changed: false,
        };
        if fs.disk.boot.mirrored {
            for fat in 1..fs.disk.boot.fat_count {
                for cluster in 0..=fs.disk.boot.cluster_count + 1 {
                    if fs.fat_value(fat, cluster)? != fs.next_cluster(cluster)? {
                        return Err(
                            "Mirrored FATs disagree; repair a copy of the image first".into()
                        );
                    }
                }
            }
        }
        fs.validate_tree()?;
        Ok(fs)
    }

    fn validate_tree(&self) -> Result<()> {
        let root = self.disk.boot.root_cluster;
        let mut used = HashSet::new();
        for cluster in self.chain(root)? {
            used.insert(cluster);
        }
        let mut pending = vec![(root, root)];
        while let Some((directory, parent)) = pending.pop() {
            let entries = self.entries(directory)?;
            if directory != root {
                let dot = entries.iter().find(|entry| entry.name() == ".");
                let dotdot = entries.iter().find(|entry| entry.name() == "..");
                let parent_cluster = if parent == root { 0 } else { parent };
                if !dot.map_or(false, |e| e.is_directory() && e.cluster() == directory)
                    || !dotdot.map_or(false, |e| e.is_directory() && e.cluster() == parent_cluster)
                {
                    return Err("Corrupt directory: invalid . or .. entry".into());
                }
            }
            let mut names = HashSet::new();
            for entry in entries {
                let name = entry.name();
                if !names.insert(name.to_ascii_uppercase()) {
                    return Err("Corrupt directory: duplicate short name".into());
                }
                if name == "." || name == ".." {
                    continue;
                }
                if entry.is_directory() && (entry.cluster() == 0 || entry.size() != 0) {
                    return Err("Corrupt directory: invalid cluster or size".into());
                }
                for cluster in self.file_chain(&entry)? {
                    if !used.insert(cluster) {
                        return Err("Corrupt image: files or directories share a cluster".into());
                    }
                }
                if entry.is_directory() {
                    pending.push((entry.cluster(), directory));
                }
            }
        }
        Ok(())
    }

    fn fat_value(&self, fat: usize, cluster: u32) -> Result<u32> {
        let offset = self.disk.boot.fat_offset(fat, cluster);
        Ok(u32_at(self.disk.read(offset, 4)?, 0) & 0x0fff_ffff)
    }

    pub fn next_cluster(&self, cluster: u32) -> Result<u32> {
        self.fat_value(self.disk.boot.active_fat, cluster)
    }

    pub fn chain(&self, start: u32) -> Result<Vec<u32>> {
        if start == 0 {
            return Ok(Vec::new());
        }
        let mut chain = Vec::new();
        let mut visited = HashSet::new();
        let mut current = start;
        loop {
            self.disk.boot.cluster_offset(current)?;
            if !visited.insert(current) {
                return Err("Corrupt FAT: cluster chain contains a loop".into());
            }
            chain.push(current);
            let next = self.next_cluster(current)?;
            if next >= 0x0fff_fff8 {
                return Ok(chain);
            }
            if !(2..0x0fff_fff0).contains(&next) {
                return Err(format!("Corrupt FAT: invalid link at cluster {}", current));
            }
            current = next;
        }
    }

    pub fn set_next(&mut self, cluster: u32, next: u32) -> Result<()> {
        self.disk.boot.cluster_offset(cluster)?;
        let boot = self.disk.boot.clone();
        for fat in 0..boot.fat_count {
            if boot.mirrored || fat == boot.active_fat {
                let offset = boot.fat_offset(fat, cluster);
                let reserved = u32_at(self.disk.read(offset, 4)?, 0) & 0xf000_0000;
                self.disk
                    .write(offset, &(reserved | (next & EOC)).to_le_bytes())?;
            }
        }
        self.fat_changed = true;
        Ok(())
    }

    pub fn allocate(&mut self, count: usize) -> Result<Vec<u32>> {
        if count == 0 {
            return Ok(Vec::new());
        }
        let mut free = Vec::new();
        for cluster in 2..=self.disk.boot.cluster_count + 1 {
            if self.next_cluster(cluster)? == 0 {
                free.push(cluster);
                if free.len() == count {
                    break;
                }
            }
        }
        if free.len() != count {
            return Err("Not enough free clusters in the image".into());
        }
        let zeros = vec![0; self.disk.boot.cluster_size()];
        for (index, cluster) in free.iter().enumerate() {
            self.set_next(*cluster, *free.get(index + 1).unwrap_or(&EOC))?;
            let offset = self.disk.boot.cluster_offset(*cluster)?;
            self.disk.write(offset, &zeros)?;
        }
        Ok(free)
    }

    pub fn free_chain(&mut self, start: u32) -> Result<()> {
        for cluster in self.chain(start)? {
            self.set_next(cluster, 0)?;
        }
        Ok(())
    }

    fn update_fsinfo(&mut self) -> Result<()> {
        let mut free_count = 0u32;
        let mut first_free = u32::MAX;
        for cluster in 2..=self.disk.boot.cluster_count + 1 {
            if self.next_cluster(cluster)? == 0 {
                free_count += 1;
                if first_free == u32::MAX {
                    first_free = cluster;
                }
            }
        }
        let boot = self.disk.boot.clone();
        let mut sectors = vec![boot.fsinfo_sector];
        if boot.backup_sector != 0 && boot.backup_sector != 0xffff {
            sectors.push(boot.backup_sector + boot.fsinfo_sector);
        }
        for sector in sectors {
            if sector == 0 || sector >= boot.reserved_sectors {
                continue;
            }
            let offset = sector * boot.bytes_per_sector;
            let info = self.disk.read(offset, 512)?;
            if u32_at(info, 0) == 0x4161_5252
                && u32_at(info, 484) == 0x6141_7272
                && u32_at(info, 508) == 0xaa55_0000
            {
                self.disk.write(offset + 488, &free_count.to_le_bytes())?;
                self.disk.write(offset + 492, &first_free.to_le_bytes())?;
            }
        }
        Ok(())
    }

    pub fn commit(&mut self) -> Result<()> {
        if self.fat_changed {
            self.update_fsinfo()?;
        }
        self.disk.commit()?;
        self.fat_changed = false;
        Ok(())
    }

    pub fn rollback(&mut self) {
        self.disk.rollback();
        self.fat_changed = false;
    }
}
