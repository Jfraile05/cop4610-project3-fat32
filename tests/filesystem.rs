mod common;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::process::{Command, Stdio};

use common::*;
use filesys::boot::{u16_at, u32_at};
use filesys::shell::Shell;

#[test]
fn boot_navigation_and_argument_errors() {
    let image = Image::new(1, 2, 0);
    let mut shell = image.shell();
    let info = command(&mut shell, "info");
    assert!(info.contains("Root cluster: 2\n"));
    assert!(info.contains("Bytes per sector: 512\n"));
    assert!(info.contains("Total clusters in data region: 65525\n"));
    assert!(info.contains("Entries in one FAT: 65536\n"));
    command(&mut shell, "mkdir ONE");
    command(&mut shell, "creat FILE");
    command(&mut shell, "cd one");
    assert!(shell.prompt().ends_with("/ONE/> "));
    assert_eq!(command(&mut shell, "ls"), ".\n..\n");
    command(&mut shell, "cd .");
    command(&mut shell, "cd ..");
    command(&mut shell, "cd ..");
    assert_eq!(command(&mut shell, "ls"), ".\n..\nONE\nFILE\n");
    let before = image.bytes();
    for invalid in [
        "cd FILE",
        "cd MISSING",
        "creat ONE",
        "mkdir file",
        "creat toolongname",
        "mkdir ../X",
        "creat .",
        "rmdir .",
        "rmdir ..",
        "mv .. NEW",
        "unknown",
        "info extra",
        "exit extra",
        "ls extra",
        "cd",
        "mkdir",
        "creat",
        "open",
        "close",
        "lsof extra",
        "lseek",
        "read",
        "write",
        "mv",
        "rm",
        "rmdir",
        "dump",
        "rm -r",
        "rm -r ONE extra",
        "write FILE \"unterminated",
        "open FILE rw",
    ] {
        assert!(shell.execute(invalid).is_err(), "{}", invalid);
    }
    assert_eq!(before, image.bytes());
    assert!(shell.execute("exit").unwrap().exit);
}

#[test]
fn fragmented_writes_overwrites_eof_and_persistence() {
    let image = Image::new(1, 2, 0);
    let mut shell = image.shell();
    for name in ["A", "B"] {
        command(&mut shell, &format!("creat {}", name));
        command(&mut shell, &format!("open {} -rw", name));
        write_text(&mut shell, name, &name.repeat(512));
    }
    write_text(&mut shell, "A", &"x".repeat(1300));
    let entry = shell.fs.lookup(2, "A").unwrap();
    let chain = shell.fs.chain(entry.cluster()).unwrap();
    assert_eq!(chain.len(), 4);
    assert_ne!(chain[1], chain[0] + 1);
    command(&mut shell, "lseek A 500");
    write_text(&mut shell, "A", &"z".repeat(40));
    command(&mut shell, "lseek A 0");
    let expected = format!(
        "{}{}{}\n",
        "A".repeat(500),
        "z".repeat(40),
        "x".repeat(1272)
    );
    assert_eq!(command(&mut shell, "read A 18446744073709551615"), expected);
    assert_eq!(command(&mut shell, "read A 5"), "\n");
    let opened = command(&mut shell, "lsof");
    assert!(opened.contains("A\t-rw\t1812\t/A"));
    assert!(shell.execute("lseek A 1813").is_err());
    assert_eq!(opened, command(&mut shell, "lsof"));
    check_fats_and_fsinfo(&shell);
    drop(shell);
    let mut shell = image.shell();
    command(&mut shell, "open A -r");
    assert_eq!(command(&mut shell, "read A 1812"), expected);
    command(&mut shell, "close A");
    command(&mut shell, "rm A");
    command(&mut shell, "rm B");
    assert_eq!(free_clusters(&shell), 65524);
    check_fats_and_fsinfo(&shell);
}

#[test]
fn modes_empty_writes_and_file_errors_leave_state_unchanged() {
    let image = Image::new(1, 2, 0);
    let mut shell = image.shell();
    command(&mut shell, "creat FILE");
    command(&mut shell, "mkdir DIR");
    command(&mut shell, "open FILE -w");
    let before = image.bytes();
    for invalid in [
        "read FILE 1",
        "open FILE -r",
        "rm FILE",
        "mv FILE NEW",
        "lseek FILE 1",
        "lseek FILE -1",
        "read FILE -1",
        "read FILE 1x",
        "write FILE bare",
        "write FILE \"a\" extra",
        "rmdir FILE",
        "open DIR -r",
        "read DIR 1",
        "write DIR \"x\"",
        "close DIR",
        "open MISSING -r",
        "close MISSING",
    ] {
        assert!(shell.execute(invalid).is_err(), "{}", invalid);
    }
    write_text(&mut shell, "FILE", "");
    assert_eq!(before, image.bytes());
    write_text(&mut shell, "FILE", "hello world");
    command(&mut shell, "close FILE");
    assert!(shell.execute("close FILE").is_err());
    assert!(shell.execute("write FILE \"no\"").is_err());
    command(&mut shell, "open FILE -r");
    assert!(shell.execute("write FILE \"no\"").is_err());
    assert_eq!(command(&mut shell, "read FILE 5"), "hello\n");
    assert_eq!(command(&mut shell, "read FILE 0"), "\n");
    assert_eq!(command(&mut shell, "read FILE 90"), " world\n");
    command(&mut shell, "close FILE");
    command(&mut shell, "open FILE -wr");
    write_text(&mut shell, "FILE", "HI");
    command(&mut shell, "lseek FILE 0");
    assert_eq!(command(&mut shell, "read FILE 90"), "HIllo world\n");
}

#[test]
fn open_table_reuses_slots_and_distinguishes_same_names() {
    let image = Image::new(1, 2, 0);
    let mut shell = image.shell();
    command(&mut shell, "mkdir DIR");
    for index in 0..11 {
        command(&mut shell, &format!("creat F{}", index));
        if index < 10 {
            command(&mut shell, &format!("open F{} -rw", index));
        }
    }
    assert!(shell.execute("open F10 -r").is_err());
    command(&mut shell, "close F3");
    command(&mut shell, "open F10 -r");
    assert!(command(&mut shell, "lsof").contains("3\tF10\t-r\t0\t/F10"));
    command(&mut shell, "close F10");
    command(&mut shell, "cd DIR");
    command(&mut shell, "creat F0");
    command(&mut shell, "open F0 -rw");
    write_text(&mut shell, "F0", "child");
    assert!(command(&mut shell, "lsof").contains("/DIR/F0"));
    command(&mut shell, "cd ..");
    assert!(shell.execute("rm -r DIR").is_err());
    assert!(shell.execute("mv DIR OTHER").is_err());
    assert_eq!(command(&mut shell, "read F0 10"), "\n");
    command(&mut shell, "close F0");
    command(&mut shell, "cd DIR");
    command(&mut shell, "lseek F0 0");
    assert_eq!(command(&mut shell, "read F0 10"), "child\n");
}

#[test]
fn directories_grow_and_deleted_slots_are_reused() {
    let image = Image::new(1, 2, 0);
    let mut shell = image.shell();
    for index in 0..50 {
        command(&mut shell, &format!("creat F{}", index));
    }
    assert_eq!(shell.fs.chain(2).unwrap().len(), 4);
    let old_offset = shell.fs.lookup(2, "F15").unwrap().offset;
    command(&mut shell, "rm F15");
    command(&mut shell, "creat REUSED");
    assert_eq!(shell.fs.lookup(2, "REUSED").unwrap().offset, old_offset);
    assert_eq!(command(&mut shell, "ls").lines().count(), 52);
    command(&mut shell, "mkdir DIR");
    command(&mut shell, "cd DIR");
    for index in 0..40 {
        command(&mut shell, &format!("creat C{}", index));
    }
    assert_eq!(command(&mut shell, "ls").lines().count(), 42);
    command(&mut shell, "cd ..");
    assert!(shell.execute("rmdir DIR").is_err());
    command(&mut shell, "rm -r DIR");
    check_fats_and_fsinfo(&shell);
    drop(shell);
    image.shell();
}

#[test]
fn move_rename_and_parent_links_survive_reopening() {
    let image = Image::new(1, 5, 0);
    let mut shell = image.shell();
    for name in ["LEFT", "RIGHT"] {
        command(&mut shell, &format!("mkdir {}", name));
    }
    command(&mut shell, "creat FILE");
    command(&mut shell, "mv FILE RENAMED");
    command(&mut shell, "mv RENAMED LEFT");
    assert!(shell.execute("mv LEFT LEFT").is_err());
    command(&mut shell, "mv LEFT RIGHT");
    command(&mut shell, "cd RIGHT");
    let right = shell.fs.lookup(5, "RIGHT").unwrap().cluster();
    let left = shell.fs.lookup(right, "LEFT").unwrap().cluster();
    assert_eq!(shell.fs.lookup(left, "..").unwrap().cluster(), right);
    command(&mut shell, "cd LEFT");
    assert!(command(&mut shell, "ls").contains("RENAMED"));
    command(&mut shell, "mv RENAMED ..");
    command(&mut shell, "cd ..");
    command(&mut shell, "mv LEFT ..");
    assert_eq!(shell.fs.lookup(left, "..").unwrap().cluster(), 0);
    command(&mut shell, "cd ..");
    command(&mut shell, "rmdir LEFT");
    command(&mut shell, "rm -r RIGHT");
    assert_eq!(free_clusters(&shell), 65524);
    drop(shell);
    image.shell();
}

#[test]
fn recursive_delete_is_atomic_when_a_descendant_is_open() {
    let image = Image::new(1, 2, 0);
    let mut shell = image.shell();
    command(&mut shell, "mkdir TREE");
    command(&mut shell, "cd TREE");
    command(&mut shell, "mkdir CHILD");
    command(&mut shell, "cd CHILD");
    command(&mut shell, "creat FILE");
    command(&mut shell, "open FILE -rw");
    write_text(&mut shell, "FILE", &"x".repeat(1800));
    command(&mut shell, "cd ..");
    command(&mut shell, "cd ..");
    let before = image.bytes();
    assert!(shell.execute("rm -r TREE").is_err());
    assert_eq!(before, image.bytes());
    command(&mut shell, "cd TREE");
    command(&mut shell, "cd CHILD");
    command(&mut shell, "close FILE");
    command(&mut shell, "cd ..");
    command(&mut shell, "cd ..");
    command(&mut shell, "rm -r TREE");
    assert_eq!(command(&mut shell, "ls"), ".\n..\n");
    assert_eq!(free_clusters(&shell), 65524);
    check_fats_and_fsinfo(&shell);
}

#[test]
fn dump_needs_no_open_file_and_does_not_change_offset() {
    let image = Image::new(1, 2, 0);
    let mut shell = image.shell();
    command(&mut shell, "creat FILE");
    command(&mut shell, "open FILE -rw");
    write_text(&mut shell, "FILE", "ABC");
    let opened = command(&mut shell, "lsof");
    assert_eq!(command(&mut shell, "dump FILE"), "00000000  41 42 43 \n");
    assert_eq!(command(&mut shell, "lsof"), opened);
    command(&mut shell, "close FILE");
    assert_eq!(command(&mut shell, "dump FILE"), "00000000  41 42 43 \n");
}

#[test]
fn nondefault_cluster_size_and_active_fat() {
    let image = Image::new(4, 7, 0x81);
    let mut shell = image.shell();
    let inactive = shell.fs.disk.read(32 * 512, 512 * 512).unwrap().to_vec();
    command(&mut shell, "creat FILE");
    command(&mut shell, "open FILE -rw");
    write_text(&mut shell, "FILE", &"abcd".repeat(1300));
    command(&mut shell, "lseek FILE 2040");
    write_text(&mut shell, "FILE", "01234567890123456789");
    command(&mut shell, "lseek FILE 2040");
    assert_eq!(
        command(&mut shell, "read FILE 20"),
        "01234567890123456789\n"
    );
    assert_eq!(inactive, shell.fs.disk.read(32 * 512, 512 * 512).unwrap());
    check_fats_and_fsinfo(&shell);
    drop(shell);
    image.shell();
}

#[test]
fn full_disk_rolls_back_allocations_and_preserves_file_offsets() {
    let image = Image::new(1, 2, 0);
    let mut shell = image.shell();
    command(&mut shell, "creat FILE");
    command(&mut shell, "open FILE -rw");
    write_text(&mut shell, "FILE", "old");
    // Bad clusters are unavailable space without inventing orphaned file chains.
    for cluster in 4..=65526 {
        shell.fs.set_next(cluster, 0x0fff_fff7).unwrap();
    }
    shell.fs.commit().unwrap();
    let before = image.bytes();
    let opened = command(&mut shell, "lsof");
    assert!(shell
        .execute(&format!("write FILE \"{}\"", "x".repeat(1000)))
        .is_err());
    assert!(shell.execute("mkdir NOPE").is_err());
    assert_eq!(opened, command(&mut shell, "lsof"));
    assert_eq!(before, image.bytes());
    assert_eq!(shell.fs.lookup(2, "FILE").unwrap().size(), 3);
    command(&mut shell, "lseek FILE 0");
    assert_eq!(command(&mut shell, "read FILE 20"), "old\n");
}

#[test]
fn failed_directory_growth_rolls_back_new_directory_allocation() {
    let image = Image::new(1, 2, 0);
    let mut shell = image.shell();
    for index in 0..16 {
        command(&mut shell, &format!("creat F{}", index));
    }
    for cluster in 4..=65526 {
        shell.fs.set_next(cluster, 0x0fff_fff7).unwrap();
    }
    shell.fs.commit().unwrap();
    let before = image.bytes();
    assert!(shell.execute("mkdir NOPE").is_err());
    assert_eq!(before, image.bytes());
    assert_eq!(shell.fs.next_cluster(3).unwrap(), 0);
}

#[test]
fn malformed_images_and_crosslinked_files_are_rejected_without_changes() {
    let image = Image::new(1, 2, 0);
    let mut shell = image.shell();
    for name in ["A", "B"] {
        command(&mut shell, &format!("creat {}", name));
        command(&mut shell, &format!("open {} -w", name));
        write_text(&mut shell, name, "data");
    }
    let first = shell.fs.lookup(2, "A").unwrap();
    let mut second = shell.fs.lookup(2, "B").unwrap();
    second.set_cluster(first.cluster());
    shell.fs.save_entry(&second).unwrap();
    shell.fs.commit().unwrap();
    drop(shell);
    let before = image.bytes();
    assert!(Shell::open(&image.path).is_err());
    assert_eq!(before, image.bytes());
    let other = Image::new(1, 2, 0);
    let mut file = OpenOptions::new().write(true).open(&other.path).unwrap();
    put(&mut file, 13, &[0]);
    assert!(Shell::open(&other.path).is_err());
    put(&mut file, 13, &[1]);
    put(&mut file, (32 * 512 + 8) as u64, &2u32.to_le_bytes());
    put(
        &mut file,
        ((32 + 512) * 512 + 8) as u64,
        &2u32.to_le_bytes(),
    );
    assert!(Shell::open(&other.path).is_err());
    file.set_len(100).unwrap();
    assert!(Shell::open(&other.path).is_err());
}

#[test]
fn cli_reports_missing_images_handles_eof_and_persists_changes() {
    let binary = env!("CARGO_BIN_EXE_filesys");
    assert!(!Command::new(binary).output().unwrap().status.success());
    let missing = Image::path();
    let output = Command::new(binary).arg(&missing.path).output().unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Cannot open"));
    let image = Image::new(1, 2, 0);
    let mut child = Command::new(binary)
        .arg(&image.path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"creat FILE\nopen FILE -rw\nwrite FILE \"saved\"\nunknown\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Error: Unknown command"));
    let mut shell = image.shell();
    command(&mut shell, "open FILE -r");
    assert_eq!(command(&mut shell, "read FILE 9"), "saved\n");
}

#[test]
#[ignore = "set FAT32_IMAGE to the supplied image, then run this test explicitly"]
fn supplied_image_preserves_original_content_and_removes_long_name_records() {
    let source = std::env::var("FAT32_IMAGE").expect("Set FAT32_IMAGE");
    let image = Image::path();
    fs::copy(source, &image.path).unwrap();
    let mut shell = image.shell();
    let root = shell.fs.disk.boot.root_cluster;
    let longfile = shell.fs.lookup(root, "LONGFILE").unwrap();
    let original = shell.fs.read_file(&longfile, 0, u64::MAX).unwrap();
    assert_eq!(original.len(), 220022);
    command(&mut shell, "open LONGFILE -r");
    command(&mut shell, "lseek LONGFILE 501");
    let output = shell.execute("read LONGFILE 1200").unwrap();
    assert_eq!(&output.bytes[..1200], &original[501..1701]);
    command(&mut shell, "close LONGFILE");
    let hello = shell.fs.lookup(root, "HELLO").unwrap();
    assert!(!hello.long_entries.is_empty());
    command(&mut shell, "mv HELLO GREET");
    for offset in hello.long_entries {
        assert_eq!(shell.fs.disk.read(offset, 1).unwrap(), &[0xe5]);
    }
    command(&mut shell, "rm GREET");
    command(&mut shell, "mkdir TESTDIR");
    command(&mut shell, "cd TESTDIR");
    command(&mut shell, "creat TEST");
    command(&mut shell, "open TEST -rw");
    write_text(&mut shell, "TEST", &"data".repeat(2000));
    command(&mut shell, "close TEST");
    command(&mut shell, "cd ..");
    command(&mut shell, "rm -r TESTDIR");
    let after = shell.fs.lookup(root, "LONGFILE").unwrap();
    assert_eq!(shell.fs.read_file(&after, 0, u64::MAX).unwrap(), original);
    check_fats_and_fsinfo(&shell);
    drop(shell);
    image.shell();
    let bytes = image.bytes();
    assert_eq!(u16_at(&bytes, 11), 512);
    assert_eq!(u32_at(&bytes, 44), root);
}
