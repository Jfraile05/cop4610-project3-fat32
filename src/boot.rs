//! Boot sector (BIOS Parameter Block) parsing and FAT32 address calculations.

use crate::Result;

/// Reads a little-endian 16-bit value at `offset`.
pub fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

/// Reads a little-endian 32-bit value at `offset`.
pub fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

/// Boot sector fields, plus values derived from them, used by the rest of the program.
#[derive(Clone, Debug)]
pub struct BootSector {
    pub bytes_per_sector: usize,
    pub sectors_per_cluster: usize,
    /// Sectors before the first FAT (boot sector, FSInfo, backup boot sector).
    pub reserved_sectors: usize,
    /// Number of FAT copies, usually 2.
    pub fat_count: usize,
    /// Size of one FAT in sectors.
    pub fat_sectors: usize,
    pub root_cluster: u32,
    /// Number of clusters in the data region.
    pub cluster_count: u32,
    /// Number of 4-byte entries that fit in one FAT.
    pub fat_entries: usize,
    /// Byte offset where the data region (cluster 2) starts.
    pub data_start: usize,
    pub volume_bytes: usize,
    /// FAT copy that reads use; writes go to every copy when `mirrored` is true.
    pub active_fat: usize,
    pub mirrored: bool,
    pub fsinfo_sector: usize,
    pub backup_sector: usize,
}

impl BootSector {
    /// Parses the first sector of the image and rejects anything that is not a usable FAT32
    /// volume, so later code can trust these numbers.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 512 || bytes[510..512] != [0x55, 0xaa] {
            return Err("Invalid FAT32 boot sector signature".into());
        }
        let bytes_per_sector = u16_at(bytes, 11) as usize;
        let sectors_per_cluster = bytes[13] as usize;
        let reserved_sectors = u16_at(bytes, 14) as usize;
        let fat_count = bytes[16] as usize;
        let fat_sectors = u32_at(bytes, 36) as usize;
        let total_sectors = u32_at(bytes, 32) as u64;
        if ![512, 1024, 2048, 4096].contains(&bytes_per_sector)
            || !sectors_per_cluster.is_power_of_two()
            || sectors_per_cluster > 128
            || reserved_sectors == 0
            || fat_count == 0
            || fat_sectors == 0
        {
            return Err("Invalid FAT32 sector, cluster, or FAT dimensions".into());
        }
        // FAT32 requires zero root entries, zero 16-bit sector counts, and version 0.
        if u16_at(bytes, 17) != 0
            || u16_at(bytes, 19) != 0
            || u16_at(bytes, 22) != 0
            || u16_at(bytes, 42) != 0
        {
            return Err("Only FAT32 version 0 volumes are supported".into());
        }
        let data_sector = reserved_sectors as u64 + fat_count as u64 * fat_sectors as u64;
        let volume_bytes = total_sectors * bytes_per_sector as u64;
        if total_sectors <= data_sector || volume_bytes > bytes.len() as u64 {
            return Err("Image is truncated or has an invalid data region".into());
        }
        let clusters = (total_sectors - data_sector) / sectors_per_cluster as u64;
        let fat_entries = fat_sectors as u64 * bytes_per_sector as u64 / 4;
        if !(65525..0x0fff_ffef).contains(&clusters) || fat_entries < clusters + 2 {
            return Err("Invalid FAT32 cluster count or FAT capacity".into());
        }
        let root_cluster = u32_at(bytes, 44);
        if root_cluster < 2 || root_cluster as u64 > clusters + 1 {
            return Err("Root directory cluster is outside the data region".into());
        }
        // Bit 7 of the extended flags turns mirroring off; bits 0-3 then pick the active FAT.
        let flags = u16_at(bytes, 40);
        let mirrored = flags & 0x80 == 0;
        let active_fat = if mirrored { 0 } else { (flags & 0x0f) as usize };
        if active_fat >= fat_count {
            return Err("Active FAT number is outside the FAT region".into());
        }
        Ok(Self {
            bytes_per_sector,
            sectors_per_cluster,
            reserved_sectors,
            fat_count,
            fat_sectors,
            root_cluster,
            cluster_count: clusters as u32,
            fat_entries: fat_entries as usize,
            data_start: (data_sector * bytes_per_sector as u64) as usize,
            volume_bytes: volume_bytes as usize,
            active_fat,
            mirrored,
            fsinfo_sector: u16_at(bytes, 48) as usize,
            backup_sector: u16_at(bytes, 50) as usize,
        })
    }

    /// Bytes in one cluster.
    pub fn cluster_size(&self) -> usize {
        self.bytes_per_sector * self.sectors_per_cluster
    }

    /// Byte offset of a data cluster in the image. Cluster numbering starts at 2.
    pub fn cluster_offset(&self, cluster: u32) -> Result<usize> {
        if cluster < 2 || cluster > self.cluster_count + 1 {
            return Err(format!("Invalid cluster number: {}", cluster));
        }
        Ok(self.data_start + (cluster as usize - 2) * self.cluster_size())
    }

    /// Byte offset of a cluster's 4-byte entry in FAT copy number `fat`.
    pub fn fat_offset(&self, fat: usize, cluster: u32) -> usize {
        (self.reserved_sectors + fat * self.fat_sectors) * self.bytes_per_sector
            + cluster as usize * 4
    }
}
