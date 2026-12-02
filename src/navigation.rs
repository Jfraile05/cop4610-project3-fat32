use crate::shell::Shell;
use crate::Result;

impl Shell {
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
        if self
            .directories
            .iter()
            .any(|item| item.1 == entry.cluster())
        {
            return Err("Corrupt directory: cycle in directory tree".into());
        }
        self.fs.entries(entry.cluster())?;
        self.directories.push((entry.name(), entry.cluster()));
        Ok(())
    }

    pub(crate) fn ls(&self) -> Result<String> {
        let mut result = String::new();
        for entry in self.fs.entries(self.cwd())? {
            result.push_str(&entry.name());
            result.push('\n');
        }
        Ok(result)
    }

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
