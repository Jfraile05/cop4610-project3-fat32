//! FAT32 image shell library. `main.rs` reads input and hands each line to `shell::Shell`.
//!
//! Layers, from lowest to highest:
//! - `disk`: raw image bytes, with per-command commit and rollback
//! - `boot`: boot sector (BPB) fields and address math
//! - `fat`: cluster chains, allocation, and freeing
//! - `directory`: 32-byte directory entries and file data access
//! - `shell` plus `navigation`, `files`, `modify`: the user commands

pub mod boot;
pub mod directory;
pub mod disk;
pub mod fat;
mod files;
pub mod lexer;
mod modify;
mod navigation;
pub mod shell;

/// Every fallible operation returns a readable error message for the shell to print.
pub type Result<T> = std::result::Result<T, String>;
