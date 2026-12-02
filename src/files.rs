//! Part 4 and `write` from Part 5: the open-file table and file I/O, plus the `dump` extra.

use crate::shell::{OpenFile, Shell};
use crate::Result;

impl Shell {
    /// `open FILENAME FLAGS`: puts the file in the first free slot of the open table with its
    /// offset at 0. Errors on a bad mode, a missing file, a file that is already open, or a
    /// full table.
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

    /// `close FILENAME`: frees the file's slot. Errors if it does not exist or is not open.
    pub(crate) fn close_file(&mut self, name: &str) -> Result<()> {
        let entry = self.file_entry(name)?;
        let index = self.require_open(&entry)?;
        self.opened[index] = None;
        Ok(())
    }

    /// `lsof`: prints index, name, mode, offset, and path for each open file.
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

    /// `lseek FILENAME OFFSET`: sets the offset. It may equal the file size but not exceed it.
    pub(crate) fn lseek(&mut self, name: &str, offset: u64) -> Result<()> {
        let entry = self.file_entry(name)?;
        let index = self.require_open(&entry)?;
        if offset > entry.size() as u64 {
            return Err("Offset is larger than the file size".into());
        }
        self.opened[index].as_mut().unwrap().offset = offset as u32;
        Ok(())
    }

    /// `read FILENAME SIZE`: returns up to SIZE bytes from the current offset, stopping at
    /// end of file, then moves the offset past what was read.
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

    /// `write FILENAME "STRING"`: writes at the current offset, growing the file if needed,
    /// then moves the offset past the written bytes.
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

    /// `dump FILENAME` (extra credit): prints the whole file in hex, 16 bytes per line. The
    /// file does not need to be open, and its offset is not changed.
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
