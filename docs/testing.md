# Verification

Checked on December 2, 2026.

## Build and test results

| Environment | Check | Result |
| --- | --- | --- |
| FSU linprog1, Linux x86_64, Rust 1.98.0 | `make` | Passed, produced `bin/filesys` |
| FSU linprog1, Rust 1.98.0 | All tests, including the supplied image | 16 passed |
| FSU linprog1, release executable | Create, write, read, and recursive deletion | Passed |
| Linux aarch64, Rust 1.75.0 | Release build and all tests | Passed, 16 tests |
| Linux aarch64, Rust 1.63.0 | All tests with the locked dependency file | 16 passed |
| macOS arm64, Rust 1.100.1 | Native release build, all tests, and shell smoke test | Passed |
| Rust 1.75.0 | Clippy with warnings treated as errors | Passed |
| Rust 1.75.0 | Formatting check with maximum width 99 | Passed |
| dosfstools 4.2 | `fsck.fat -n` before and after edits | Passed |
| mtools | Read modified files independently and compare bytes | Passed |

There are two lexer tests and fourteen integration tests. A normal `cargo test` run skips the
supplied-image integration test unless it is explicitly enabled. All counts above include that
test; no tests were ignored in those complete runs. The FAT utilities are unavailable on linprog1,
so the independent image checks ran in the Linux container.

## Repeat the checks

From the project directory:

```sh
make
cargo test --offline --locked
env FAT32_IMAGE=/path/to/fat32.img cargo test --offline --locked -- --include-ignored
cargo clippy --offline --all-targets -- -D warnings
cargo fmt --all -- --check --config max_width=99
```

The `env` form also works when the login shell on linprog is C shell. Rustfmt and Clippy are
optional developer tools and are not needed to compile the project.

## Automated repository checks

The workflow in `.github/workflows/check.yml` runs on pushes and pull requests. It uses Rust 1.75
for consistent formatting, checks warnings with Clippy, builds `bin/filesys`, and runs the fifteen
tests that generate their own input. The supplied-image test remains a separate local check.

The workflow also formats a temporary 64 MiB FAT32 image and runs `tests/check-image.sh` against
it using dosfstools and mtools. No image or compiled binary is uploaded to the repository.

## Independent image checks

For independent validation, install dosfstools and mtools on a separate testing machine and run:

```sh
sh tests/check-image.sh /path/to/fat32.img
```

The script copies the input image to a temporary directory. It checks the initial filesystem,
creates fragmented file data, overwrites across a cluster boundary, fills a directory past its
first cluster, moves and renames a file, and compares the resulting bytes using `mtype` and `cmp`.
It then starts a new shell process, reads the saved file, recursively deletes the test directory,
and checks the filesystem again. The temporary copy is removed when the script exits.

On the supplied image, `fsck.fat` reported:

```text
Before edits:          226 files, 580/129022 clusters
After test creation:   269 files, 589/129022 clusters
After test deletion:   226 files, 580/129022 clusters
```

Each filesystem check returned exit status 0. The independent byte comparison also returned 0.

## Automated coverage

- All required commands, wrong argument counts, missing entries, and invalid modes.
- Case-insensitive names, `.` and `..`, and navigation back to the root.
- Empty files, empty writes, partial reads, EOF reads, and seek limits.
- Fragmented chains, writes spanning clusters, and overwrite without truncation.
- File contents surviving a close and a new program process.
- Ten open-file slots, stable indices, slot reuse, and equal names in separate directories.
- Directory growth, deleted-slot reuse, moves, renames, and updated parent links.
- Rejection of nonempty `rmdir`, open-file deletion, and recursive deletion with an open child.
- Recursive cluster reclamation and hexadecimal dumps without opening the file.
- Nondefault root clusters, larger clusters, and disabled FAT mirroring.
- Full images and rollback after a directory allocation cannot be completed.
- Invalid boot fields, truncated images, FAT loops, and cross-linked files.
- Supplied-image long-name records and preservation of the existing `LONGFILE` contents.
- Matching FAT copies and free-space counts in valid FSInfo records.

The supplied image has a valid primary FSInfo sector and an unused, zero-filled backup location.
The program updates the valid primary record and preserves the unused sector.

## Test image

Source: the provided `fat32.img.tar.gz` archive.

Uncompressed image size: 67,108,864 bytes.

SHA-256 of the original uncompressed image:

```text
73d36d4e3d93096fa37f1bde4abf80549784a57a8a7cae0e196525dafbed00d8
```

The source image and downloaded archives were not modified. No image or executable is included
in the source submission package. Host disk failure and interruption during commit were not
fault-injected; the rollback behavior for ordinary command failures and exhausted FAT space was
tested directly.
