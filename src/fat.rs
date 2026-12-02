//! File allocation table: following cluster chains, allocating and freeing clusters, and
//! keeping the FSInfo free-cluster count accurate.

use std::collections::HashSet;
use std::path::Path;

use crate::boot::u32_at;
use crate::disk::Disk;
use crate::Result;

/// End-of-chain marker written to the last cluster of a file or directory.
pub const EOC: u32 = 0x0fff_ffff;

/// A mounted FAT32 volume. Directory and file operations are added in `directory.rs`.
pub struct FileSystem {
    pub disk: Disk,
    /// True when the current command changed a FAT entry, so FSInfo needs updating.
    fat_changed: bool,
}

impl FileSystem {
    /// Mounts the image. Refuses images whose FAT copies disagree or whose directory tree
    /// is corrupt, since editing those could damage them further.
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

    /// Walks every directory from the root and checks `.`/`..` links, duplicate names,
    /// and that no two entries share a cluster.
    fn validate_tree(&self) -> Result<()> {
        let root = self.disk.boot.root_cluster;
        let mut used = HashSet::new();
        for cluster in self.chain(root)? {
            used.insert(cluster);
        }
        // Each item is (directory cluster, parent directory cluster).
        let mut pending = vec![(root, root)];
        while let Some((directory, parent)) = pending.pop() {
            let entries = self.entries(directory)?;
            if directory != root {
                let dot = entries.iter().find(|entry| entry.name() == ".");
                let dotdot = entries.iter().find(|entry| entry.name() == "..");
                // A `..` entry that points at the root stores cluster 0.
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

    /// Reads a cluster's entry from FAT copy `fat`. Only the low 28 bits are meaningful.
    fn fat_value(&self, fat: usize, cluster: u32) -> Result<u32> {
        let offset = self.disk.boot.fat_offset(fat, cluster);
        Ok(u32_at(self.disk.read(offset, 4)?, 0) & 0x0fff_ffff)
    }

    /// Next cluster in a chain according to the active FAT. 0 means the cluster is free.
    pub fn next_cluster(&self, cluster: u32) -> Result<u32> {
        self.fat_value(self.disk.boot.active_fat, cluster)
    }

    /// Every cluster in the chain that starts at `start`, in order. Cluster 0 means an empty
    /// file and gives an empty chain. Loops and invalid links are reported as corruption.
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
            // 0x0FFFFFF8 and above mark the end of the chain.
            if next >= 0x0fff_fff8 {
                return Ok(chain);
            }
            if !(2..0x0fff_fff0).contains(&next) {
                return Err(format!("Corrupt FAT: invalid link at cluster {}", current));
            }
            current = next;
        }
    }

    /// Sets a cluster's FAT entry in every FAT copy that should change, keeping the top
    /// four reserved bits as they were.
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

    /// Finds `count` free clusters, links them into one chain ending in EOC, and zeroes
    /// them. Fails without changing anything if there is not enough space.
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

    /// Marks every cluster in a chain as free (FAT entry 0).
    pub fn free_chain(&mut self, start: u32) -> Result<()> {
        for cluster in self.chain(start)? {
            self.set_next(cluster, 0)?;
        }
        Ok(())
    }

    /// Recounts free clusters from the FAT and stores the count and first free cluster in
    /// each FSInfo sector that has valid signatures.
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
            // Lead, structure, and trail signatures from the FAT32 specification.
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

    /// Saves the current command's changes to the image file.
    pub fn commit(&mut self) -> Result<()> {
        if self.fat_changed {
            self.update_fsinfo()?;
        }
        self.disk.commit()?;
        self.fat_changed = false;
        Ok(())
    }

    /// Discards the current command's changes.
    pub fn rollback(&mut self) {
        self.disk.rollback();
        self.fat_changed = false;
    }
}
