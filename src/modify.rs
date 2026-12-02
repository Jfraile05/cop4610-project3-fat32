//! `mv` from Part 5, Part 6 (`rm`, `rmdir`), and the `rm -r` extra.

use std::collections::HashSet;

use crate::directory::{short_name, Entry};
use crate::shell::Shell;
use crate::Result;

impl Shell {
    /// Returns `entry` and everything below it (for a directory), skipping `.` and `..`.
    /// Collect first so a busy file or broken chain stops the whole operation before deletion.
    fn subtree(&self, entry: &Entry) -> Result<Vec<Entry>> {
        let mut pending = vec![entry.clone()];
        let mut entries = Vec::new();
        let mut clusters = HashSet::new();
        while let Some(entry) = pending.pop() {
            self.require_closed(&entry)?;
            if entry.cluster() == self.fs.disk.boot.root_cluster {
                return Err("Cannot modify the root directory".into());
            }
            for cluster in self.fs.file_chain(&entry)? {
                if !clusters.insert(cluster) {
                    return Err("Corrupt directory tree: repeated cluster".into());
                }
            }
            if entry.is_directory() {
                for child in self.fs.entries(entry.cluster())? {
                    if child.name() != "." && child.name() != ".." {
                        pending.push(child);
                    }
                }
            }
            entries.push(entry);
        }
        Ok(entries)
    }

    /// `mv NAME DESTINATION`: if DESTINATION is a directory, moves the entry into it;
    /// otherwise renames the entry. The entry and anything inside it must be closed, and an
    /// existing entry is never overwritten.
    pub(crate) fn mv(&mut self, name: &str, destination: &str) -> Result<()> {
        let mut entry = self.ordinary_entry(name)?;
        self.require_closed(&entry)?;
        let subtree = self.subtree(&entry)?;
        if let Some(directory) = self.destination_directory(destination)? {
            if subtree
                .iter()
                .any(|child| child.is_directory() && child.cluster() == directory)
            {
                return Err("Cannot move a directory into itself or a descendant".into());
            }
            if self.fs.find(directory, &entry.name())?.is_some() {
                return Err(format!(
                    "{} already exists in the destination",
                    entry.name()
                ));
            }
            // A moved directory's `..` must point at its new parent (0 for the root).
            if entry.is_directory() {
                let mut parent = self.fs.lookup(entry.cluster(), "..")?;
                parent.set_cluster(if directory == self.fs.disk.boot.root_cluster {
                    0
                } else {
                    directory
                });
                self.fs.save_entry(&parent)?;
            }
            // Copy the entry into the destination, then delete it here. Data stays in place.
            self.fs.add_entry(directory, &entry.raw)?;
            self.fs.erase_entry(&entry)?;
        } else {
            // Rename in place. Old long-name records would show the old name, so remove them.
            entry.raw[..11].copy_from_slice(&short_name(destination)?);
            entry.raw[12] = 0;
            self.fs.remove_long_entries(&entry)?;
            self.fs.save_entry(&entry)?;
        }
        Ok(())
    }

    /// `rm FILENAME`: frees the file's clusters and deletes its entry. Errors on a missing
    /// file, a directory, or an open file.
    pub(crate) fn rm(&mut self, name: &str) -> Result<()> {
        let entry = self.ordinary_entry(name)?;
        if entry.is_directory() {
            return Err(format!("{} is a directory; use rmdir or rm -r", name));
        }
        self.require_closed(&entry)?;
        self.fs.file_chain(&entry)?;
        self.fs.free_chain(entry.cluster())?;
        self.fs.erase_entry(&entry)
    }

    /// `rmdir DIRNAME`: removes an empty directory (only `.` and `..` inside) and frees its
    /// cluster. An open file inside makes it non-empty, so that case is an error too.
    pub(crate) fn rmdir(&mut self, name: &str) -> Result<()> {
        let entry = self.ordinary_entry(name)?;
        if !entry.is_directory() {
            return Err(format!("{} is not a directory", name));
        }
        if self.subtree(&entry)?.len() != 1 {
            return Err(format!("{} is not empty", name));
        }
        self.fs.free_chain(entry.cluster())?;
        self.fs.erase_entry(&entry)
    }

    /// `rm -r DIRNAME` (extra credit): deletes a directory and everything in it. Fails
    /// without deleting anything if any file inside is open or read-only.
    pub(crate) fn remove_recursive(&mut self, name: &str) -> Result<()> {
        let entry = self.ordinary_entry(name)?;
        if !entry.is_directory() {
            return Err(format!("{} is not a directory", name));
        }
        let entries = self.subtree(&entry)?;
        for child in &entries {
            child.check_writable()?;
        }
        // Delete children before parents.
        for child in entries.iter().rev() {
            self.fs.free_chain(child.cluster())?;
            self.fs.erase_entry(child)?;
        }
        Ok(())
    }
}
