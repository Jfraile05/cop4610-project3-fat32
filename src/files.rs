use crate::shell::{OpenFile, Shell};
use crate::Result;

impl Shell {
    pub(crate) fn open_file(&mut self, name: &str, mode: &str) -> Result<()> {
        if !["-r", "-w", "-rw", "-wr"].contains(&mode) {
            return Err("Invalid mode; use -r, -w, -rw, or -wr".into());
        }
        let entry = self.file_entry(name)?;
        self.require_closed(&entry)?;
        self.fs.file_chain(&entry)?;
        if mode.contains('w') {
            entry.check_writable()?;
        }
        let index = self
            .opened
            .iter()
            .position(Option::is_none)
            .ok_or("Ten files are already open")?;
        self.opened[index] = Some(OpenFile {
            entry_offset: entry.offset,
            name: entry.name(),
            mode: mode.into(),
            offset: 0,
            path: format!("{}{}", self.path(), entry.name()),
        });
        Ok(())
    }

    pub(crate) fn close_file(&mut self, name: &str) -> Result<()> {
        let entry = self.file_entry(name)?;
        let index = self.require_open(&entry)?;
        self.opened[index] = None;
        Ok(())
    }

    pub(crate) fn lsof(&self) -> String {
        if self.opened.iter().all(Option::is_none) {
            return "No files are open.\n".into();
        }
        let mut result = String::from("Index\tName\tMode\tOffset\tPath\n");
        for (index, slot) in self.opened.iter().enumerate() {
            if let Some(file) = slot {
                result.push_str(&format!(
                    "{}\t{}\t{}\t{}\t{}\n",
                    index, file.name, file.mode, file.offset, file.path
                ));
            }
        }
        result
    }

    pub(crate) fn lseek(&mut self, name: &str, offset: u64) -> Result<()> {
        let entry = self.file_entry(name)?;
        let index = self.require_open(&entry)?;
        if offset > entry.size() as u64 {
            return Err("Offset is larger than the file size".into());
        }
        self.opened[index].as_mut().unwrap().offset = offset as u32;
        Ok(())
    }

    pub(crate) fn read(&mut self, name: &str, count: u64) -> Result<Vec<u8>> {
        let entry = self.file_entry(name)?;
        let index = self.require_open(&entry)?;
        let file = self.opened[index].as_ref().unwrap();
        if !file.mode.contains('r') {
            return Err(format!("{} is not open for reading", name));
        }
        let data = self.fs.read_file(&entry, file.offset, count)?;
        self.opened[index].as_mut().unwrap().offset += data.len() as u32;
        Ok(data)
    }

    pub(crate) fn write(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        let mut entry = self.file_entry(name)?;
        let index = self.require_open(&entry)?;
        let file = self.opened[index].as_ref().unwrap();
        if !file.mode.contains('w') {
            return Err(format!("{} is not open for writing", name));
        }
        self.fs.write_file(&mut entry, file.offset, bytes)?;
        self.opened[index].as_mut().unwrap().offset += bytes.len() as u32;
        Ok(())
    }

    pub(crate) fn dump(&self, name: &str) -> Result<String> {
        let entry = self.file_entry(name)?;
        let bytes = self.fs.read_file(&entry, 0, entry.size() as u64)?;
        let mut result = String::new();
        for (line, chunk) in bytes.chunks(16).enumerate() {
            result.push_str(&format!("{:08x}  ", line * 16));
            for byte in chunk {
                result.push_str(&format!("{:02x} ", byte));
            }
            result.push('\n');
        }
        Ok(result)
    }
}
