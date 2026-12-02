use std::fs::{self, File};
use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use filesys::boot::u32_at;
use filesys::shell::Shell;

static NEXT_IMAGE: AtomicUsize = AtomicUsize::new(0);

pub struct Image {
    pub path: PathBuf,
}

impl Image {
    pub fn new(sectors_per_cluster: u8, root: u32, flags: u16) -> Self {
        let image = Self::path();
        let mut file = File::create(&image.path).unwrap();
        let clusters = 65525u32;
        let sectors = 32 + 2 * 512 + clusters * sectors_per_cluster as u32;
        file.set_len(sectors as u64 * 512).unwrap();
        let mut boot = [0; 512];
        boot[..3].copy_from_slice(&[0xeb, 0x58, 0x90]);
        boot[3..11].copy_from_slice(b"MSWIN4.1");
        boot[11..13].copy_from_slice(&512u16.to_le_bytes());
        boot[13] = sectors_per_cluster;
        boot[14..16].copy_from_slice(&32u16.to_le_bytes());
        boot[16] = 2;
        boot[21] = 0xf8;
        boot[24..26].copy_from_slice(&32u16.to_le_bytes());
        boot[26..28].copy_from_slice(&64u16.to_le_bytes());
        boot[32..36].copy_from_slice(&sectors.to_le_bytes());
        boot[36..40].copy_from_slice(&512u32.to_le_bytes());
        boot[40..42].copy_from_slice(&flags.to_le_bytes());
        boot[44..48].copy_from_slice(&root.to_le_bytes());
        boot[48..50].copy_from_slice(&1u16.to_le_bytes());
        boot[50..52].copy_from_slice(&6u16.to_le_bytes());
        boot[64] = 0x80;
        boot[66] = 0x29;
        boot[67..71].copy_from_slice(&12345u32.to_le_bytes());
        boot[71..82].copy_from_slice(b"NO NAME    ");
        boot[82..90].copy_from_slice(b"FAT32   ");
        boot[510..512].copy_from_slice(&[0x55, 0xaa]);
        put(&mut file, 0, &boot);
        put(&mut file, 6 * 512, &boot);
        let mut info = [0; 512];
        info[0..4].copy_from_slice(&0x41615252u32.to_le_bytes());
        info[484..488].copy_from_slice(&0x61417272u32.to_le_bytes());
        info[488..492].copy_from_slice(&(clusters - 1).to_le_bytes());
        info[492..496].copy_from_slice(&2u32.to_le_bytes());
        info[508..512].copy_from_slice(&0xaa550000u32.to_le_bytes());
        put(&mut file, 512, &info);
        put(&mut file, 7 * 512, &info);
        for fat in 0..2 {
            let offset = (32 + fat * 512) * 512;
            put(&mut file, offset, &0x0ffffff8u32.to_le_bytes());
            put(&mut file, offset + 4, &0x0fffffffu32.to_le_bytes());
            put(
                &mut file,
                offset + root as u64 * 4,
                &0x0fffffffu32.to_le_bytes(),
            );
        }
        image
    }

    pub fn path() -> Self {
        let number = NEXT_IMAGE.fetch_add(1, Ordering::Relaxed);
        Self {
            path: std::env::temp_dir().join(format!(
                "filesys-test-{}-{}.img",
                std::process::id(),
                number
            )),
        }
    }

    pub fn shell(&self) -> Shell {
        Shell::open(&self.path).unwrap()
    }

    pub fn bytes(&self) -> Vec<u8> {
        fs::read(&self.path).unwrap()
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub fn put(file: &mut File, offset: u64, bytes: &[u8]) {
    file.seek(SeekFrom::Start(offset)).unwrap();
    file.write_all(bytes).unwrap();
}

pub fn command(shell: &mut Shell, line: &str) -> String {
    let result = shell
        .execute(line)
        .unwrap_or_else(|error| panic!("{}: {}", line, error));
    String::from_utf8(result.bytes).unwrap()
}

pub fn write_text(shell: &mut Shell, name: &str, text: &str) {
    command(shell, &format!("write {} \"{}\"", name, text));
}

pub fn free_clusters(shell: &Shell) -> u32 {
    (2..=shell.fs.disk.boot.cluster_count + 1)
        .filter(|&cluster| shell.fs.next_cluster(cluster).unwrap() == 0)
        .count() as u32
}

pub fn check_fats_and_fsinfo(shell: &Shell) {
    let boot = &shell.fs.disk.boot;
    if boot.mirrored {
        let size = boot.fat_sectors * boot.bytes_per_sector;
        assert_eq!(
            shell.fs.disk.read(boot.fat_offset(0, 0), size).unwrap(),
            shell.fs.disk.read(boot.fat_offset(1, 0), size).unwrap()
        );
    }
    for sector in [boot.fsinfo_sector, boot.backup_sector + boot.fsinfo_sector] {
        let info = shell
            .fs
            .disk
            .read(sector * boot.bytes_per_sector, 512)
            .unwrap();
        if u32_at(info, 0) == 0x4161_5252
            && u32_at(info, 484) == 0x6141_7272
            && u32_at(info, 508) == 0xaa55_0000
        {
            assert_eq!(u32_at(info, 488), free_clusters(shell));
        }
    }
}
