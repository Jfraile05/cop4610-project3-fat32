# Project 3: FAT32 File System Utility

Operating Systems, Group 42

## Group members

- William Brandon
- Jorge Fraile
- Ryan Baiano

This program opens a FAT32 image and provides a small shell for working with the files inside it.
Changes are saved to the image after each successful command. The program is written in Rust and
uses only the Rust standard library. There are no external crates.

## Compile and run

Requirements: Rust 1.63 or newer and Cargo. Make is optional.

Clone the repository and enter the project directory first:

```sh
git clone https://github.com/Jfraile05/cop4610-project3-fat32.git
cd cop4610-project3-fat32
```

If you already downloaded the project, enter the folder containing `Cargo.toml` and `Makefile`.
If Rust is not installed, use the [official Rust installer](https://rust-lang.org/tools/install/).
After installation, load Cargo into the current terminal with `. "$HOME/.cargo/env"`.

```sh
make
cp /path/to/fat32.img working.img
./bin/filesys working.img
```

`make` builds the release executable and places it in `bin/filesys`. The image path is the only
command-line argument. A missing, unreadable, unwritable, or invalid image produces an error and
a nonzero exit status.

Cargo can also be used directly:

```sh
cargo build --release --offline --locked
./target/release/filesys working.img
```

The prompt shows the image name and current directory, for example:

```text
working.img/> mkdir NOTES
working.img/> cd NOTES
working.img/NOTES/> creat FIRST
working.img/NOTES/> open FIRST -rw
working.img/NOTES/> write FIRST "hello world"
working.img/NOTES/> lseek FIRST 0
working.img/NOTES/> read FIRST 5
hello
working.img/NOTES/> close FIRST
working.img/NOTES/> cd ..
working.img/> exit
```

`exit` and end of input both close the program. `make clean` removes build output.

## Commands

| Command | Behavior |
| --- | --- |
| `info` | Prints the six requested boot-sector and image fields. |
| `exit` | Closes the shell. |
| `cd DIRNAME` | Changes directory. Supports `.` and `..`. |
| `ls` | Lists short names in the current directory, including `.` and `..`. |
| `mkdir DIRNAME` | Creates a directory with `.` and `..` entries. |
| `creat FILENAME` | Creates an empty file without allocating a data cluster. |
| `open FILENAME FLAGS` | Opens a file with `-r`, `-w`, `-rw`, or `-wr`, starting at offset zero. |
| `close FILENAME` | Closes the named file in the current directory. |
| `lsof` | Lists each open slot's index, name, mode, byte offset, and full path. |
| `lseek FILENAME OFFSET` | Sets an open file's byte offset, up to and including EOF. |
| `read FILENAME SIZE` | Reads from the stored offset and advances it, stopping at EOF. |
| `write FILENAME "STRING"` | Writes at the stored offset, growing the file when needed. |
| `mv NAME DESTINATION` | Renames an entry or moves it into an existing directory. |
| `rm FILENAME` | Removes a closed file and frees its cluster chain. |
| `rmdir DIRNAME` | Removes an empty directory and frees its cluster chain. |
| `dump FILENAME` | Prints hexadecimal bytes without requiring the file to be open. |
| `rm -r DIRNAME` | Removes a directory and its contents, including all allocated clusters. |

Names are case insensitive and stored as uppercase short names. The program accepts standard 8.3
names, including the shorter extensionless names required by the assignment. Arguments refer to
entries in the current directory, not paths. Names cannot contain spaces. Long-name records are
skipped when listing; their short aliases remain usable. Renaming or deleting an entry also removes
its old long-name records.

FAT32 does not store `.` or `..` entries in the root directory, so `ls` prints them there to match
subdirectories. `cd ..` at the root stays at the root.

At most ten files can be open. Slot numbers remain stable when another file closes. Files with the
same name in different directories have separate slots. Opening a file in write mode does not
truncate it. Writing fewer bytes than the existing file size preserves the remaining bytes.

Sizes and offsets count bytes, including UTF-8 string bytes. `read` adds a display newline after
the data; that newline is not stored in the file or counted in its offset. `write` accepts straight
double quotes and paired curly double quotes. Spaces and backslashes inside the string are literal.
Escape sequences and embedded closing quotes are not supported.

Invalid arguments, missing entries, incorrect modes, and attempts to seek past EOF report an error
without changing the image or the current file offset. Moving or removing an open file is rejected.
Moving or recursively deleting a directory with an open descendant is also rejected. Moves do not
overwrite existing entries, and `.` and `..` cannot be renamed or deleted.

## Division of labor after implementation

The final assignment of responsibilities matches the original division of labor.

| Part | Responsibilities | Team members |
| --- | --- | --- |
| 1: Mounting | Image loading, boot fields, `info`, `exit` | William Brandon, Jorge Fraile |
| 2: Navigation | Current directory, `cd`, `ls` | Ryan Baiano, Jorge Fraile |
| 3: Create | `mkdir`, `creat`, directory entries | Ryan Baiano, William Brandon |
| 4: Read | Open-file table, modes, offsets, reads | William Brandon, Jorge Fraile |
| 5: Update | `write`, file growth, `mv` | William Brandon, Ryan Baiano |
| 6: Delete | `rm`, `rmdir`, cluster reclamation | Jorge Fraile, Ryan Baiano |
| Extra credit | Rust implementation and optional commands | All three members |

The original assignment is recorded in [Division of Labor](docs/division-of-labor.md).

## File listing

```text
Cargo.toml                  Package settings; no dependencies
Cargo.lock                  Cargo-generated lockfile
Makefile                    Build bin/filesys, run tests, clean output
.gitignore                  Exclude build output and disk images
.github/workflows/check.yml  Automated build, tests, and FAT32 integrity checks
README.md                   Build steps, commands, responsibilities, and limitations
docs/
  division-of-labor.md       Original division of labor for group 42
  testing.md                Verification results and steps to repeat them
src/
  main.rs                   Command-line arguments and input/output loop
  lib.rs                    Module declarations and shared result type
  boot.rs                   BPB parsing, validation, and address calculations
  disk.rs                   Image I/O, changed sectors, commit, and rollback
  fat.rs                    FAT chains, allocation, freeing, and FSInfo
  directory.rs              Short entries, directory growth, and file data access
  lexer.rs                  Command tokens and quoted strings
  shell.rs                  Command dispatch, current path, and open-file state
  navigation.rs             info, cd, and ls
  files.rs                  Open, close, seek, read, write, lsof, and dump
  modify.rs                 Move, rename, file deletion, and directory deletion
tests/
  common/mod.rs             Temporary FAT32 image builder and test helpers
  filesystem.rs             Command, persistence, corruption, and CLI tests
  check-image.sh            Independent checks using dosfstools and mtools
```

`target/` and `bin/` are created by the build and are not submission files. The image and lecture
files are not included in the source archive.

## Implementation notes

The BPB supplies the sector size, cluster size, FAT locations, and root cluster. On-disk integers
are decoded as little endian. Cluster chains use the low 28 bits of each FAT entry; writes preserve
the reserved high four bits. All mirrored FATs are updated. If mirroring is disabled, only the
active FAT is changed.

New clusters are zeroed before use. Directories grow by linking additional clusters when their
entry slots fill. Moving a directory updates its `..` entry. Deleting a file frees its entire chain
and marks its directory entry with `0xE5`. Allocation changes update valid FSInfo records using a
count from the FAT, rather than trusting an old free-space hint.

The image is held in memory. Each command records the original contents of sectors it changes.
If validation fails, those sectors and the shell state are restored. On success, changed sectors
are written and synchronized. A host I/O error triggers a best-effort restoration and stops the
shell. The mount checks also reject broken chains, shared clusters, and inconsistent mirrored FATs.

## Extra credit

The entire project is implemented in Rust. This satisfies the language condition in Ryan Schmidt's
December 1 clarification, because our Project 2 (the kernel elevator module) was written in C. The
lecture's optional `dump` and `rm -r` commands are implemented as well.

## Testing and limitations

Run the automated tests with:

```sh
cargo test --offline --locked
env FAT32_IMAGE=/path/to/fat32.img cargo test --offline --locked -- --include-ignored
```

The second command includes the supplied-image test. Tests create temporary copies or generated
images and do not edit the original image. See [Verification](docs/testing.md) for independent
image checks and the recorded results.

GitHub Actions runs the build, formatting check, Clippy, and the generated-image tests on pushes
and pull requests. It also runs the independent FAT32 check on a freshly formatted image. The test
that needs the supplied course image is run locally because that image is not stored in Git.

No known failures remain in the tested assignment commands. The program supports a FAT32 volume
starting at byte zero, not a partitioned disk with an MBR or GPT. It does not support FAT12, FAT16,
long-name creation, path expansion, or simultaneous writers. Use a working copy and do not mount
or edit that same image in another process while the shell is running. Memory use scales with the
image size. This is not a journaled filesystem; interruption during a disk write can leave a
partial update. Timestamps are left at zero, as allowed by the implementation slides.

The build and all 16 tests passed on linprog1 with Rust 1.98. Linux compatibility tests also
passed with Rust 1.63 and 1.75. The project-syllabus link in the assignment returned 404, so the
supplied assignment and rubric were used for submission structure.
