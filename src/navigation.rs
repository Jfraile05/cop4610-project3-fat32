//! Parts 1 and 2: `info`, `cd`, and `ls`.

use crate::shell::Shell;
use crate::Result;

impl Shell {
    /// `info`: prints the six required boot sector and image fields, one per line.
    pub(crate) fn info(&self) -> String {
        let boot = &self.fs.disk.boot;
        format!(
            "Root cluster: {}\nBytes per sector: {}\nSectors per cluster: {}\n\
             Total clusters in data region: {}\nEntries in one FAT: {}\nImage size in bytes: {}\n",
            boot.root_cluster,
            boot.bytes_per_sector,
            boot.sectors_per_cluster,
            boot.cluster_count,
            boot.fat_entries,
            self.fs.disk.size(),
        )
    }

    /// `cd DIRNAME`: moves into a subdirectory, or up one level with `..`. `cd ..` at the
    /// root stays at the root.
    pub(crate) fn cd(&mut self, name: &str) -> Result<()> {
        if name == "." {
            return Ok(());
        }
        if name == ".." {
            if self.directories.len() > 1 {
                self.directories.pop();
            }
            return Ok(());
        }
        let entry = self.fs.lookup(self.cwd(), name)?;
        if !entry.is_directory() {
            return Err(format!("{} is not a directory", name));
        }
        // A directory that is already on the path means the image has a cycle.
        if self
            .directories
            .iter()
            .any(|item| item.1 == entry.cluster())
        {
            return Err("Corrupt directory: cycle in directory tree".into());
        }
        // Read the target once so a broken directory fails here, before we move into it.
        self.fs.entries(entry.cluster())?;
        self.directories.push((entry.name(), entry.cluster()));
        Ok(())
    }

    /// `ls`: prints each name in the current directory, one per line, including `.` and
    /// `..`. FAT32 does not store those two entries in the root, so they are printed there.
    pub(crate) fn ls(&self) -> Result<String> {
        let entries = self.fs.entries(self.cwd())?;
        let mut result = String::new();
        if self.directories.len() == 1 {
            for name in [".", ".."] {
                if !entries.iter().any(|entry| entry.name() == name) {
                    result.push_str(name);
                    result.push('\n');
                }
            }
        }
        for entry in entries {
            result.push_str(&entry.name());
            result.push('\n');
        }
        Ok(result)
    }

    /// For `mv`: the cluster of `name` if it is a directory (`.` and `..` included), `None`
    /// if nothing has that name (so `mv` renames), or an error if it is a file.
    pub(crate) fn destination_directory(&self, name: &str) -> Result<Option<u32>> {
        if name == "." {
            return Ok(Some(self.cwd()));
        }
        if name == ".." {
            return Ok(Some(
                self.directories[self.directories.len().saturating_sub(2)].1,
            ));
        }
        match self.fs.find(self.cwd(), name)? {
            Some(entry) if entry.is_directory() => Ok(Some(entry.cluster())),
            Some(_) => Err(format!("{} already exists and is a file", name)),
            None => Ok(None),
        }
    }
}
