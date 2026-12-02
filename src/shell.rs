use std::path::Path;

use crate::directory::Entry;
use crate::fat::FileSystem;
use crate::lexer::{tokenize, Token};
use crate::Result;

#[derive(Clone)]
pub(crate) struct OpenFile {
    pub entry_offset: usize,
    pub name: String,
    pub mode: String,
    pub offset: u32,
    pub path: String,
}

pub struct Output {
    pub bytes: Vec<u8>,
    pub exit: bool,
}

pub struct Shell {
    pub fs: FileSystem,
    pub(crate) directories: Vec<(String, u32)>,
    pub(crate) opened: Vec<Option<OpenFile>>,
    image_name: String,
}

impl Shell {
    pub fn open(path: &Path) -> Result<Self> {
        let fs = FileSystem::open(path)?;
        let root = fs.disk.boot.root_cluster;
        Ok(Self {
            fs,
            directories: vec![(String::new(), root)],
            opened: vec![None; 10],
            image_name: path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into(),
        })
    }

    pub(crate) fn cwd(&self) -> u32 {
        self.directories.last().unwrap().1
    }

    pub(crate) fn path(&self) -> String {
        let names: Vec<&str> = self
            .directories
            .iter()
            .skip(1)
            .map(|item| item.0.as_str())
            .collect();
        if names.is_empty() {
            "/".into()
        } else {
            format!("/{}/", names.join("/"))
        }
    }

    pub fn prompt(&self) -> String {
        format!("{}{}> ", self.image_name, self.path())
    }

    pub fn execute(&mut self, line: &str) -> Result<Output> {
        if self.fs.disk.failed {
            return Err("Image I/O failed; the shell must close".into());
        }
        let tokens = tokenize(line)?;
        let old_opened = self.opened.clone();
        let old_directories = self.directories.clone();
        let result = self.dispatch(&tokens).and_then(|output| {
            self.fs.commit()?;
            Ok(output)
        });
        if result.is_err() {
            self.fs.rollback();
            self.opened = old_opened;
            self.directories = old_directories;
        }
        result
    }

    fn dispatch(&mut self, tokens: &[Token]) -> Result<Output> {
        let mut output = Output {
            bytes: Vec::new(),
            exit: false,
        };
        if tokens.is_empty() {
            return Ok(output);
        }
        let args: Vec<&str> = tokens.iter().map(|token| token.text.as_str()).collect();
        match args[0] {
            "info" => {
                arity(&args, 1, "info")?;
                output.bytes = self.info().into_bytes();
            }
            "exit" => {
                arity(&args, 1, "exit")?;
                output.exit = true;
            }
            "cd" => {
                arity(&args, 2, "cd DIRNAME")?;
                self.cd(args[1])?;
            }
            "ls" => {
                arity(&args, 1, "ls")?;
                output.bytes = self.ls()?.into_bytes();
            }
            "mkdir" | "creat" => {
                arity(&args, 2, "mkdir DIRNAME or creat FILENAME")?;
                self.fs.create(self.cwd(), args[1], args[0] == "mkdir")?;
            }
            "open" => {
                arity(&args, 3, "open FILENAME -r|-w|-rw|-wr")?;
                self.open_file(args[1], args[2])?;
            }
            "close" => {
                arity(&args, 2, "close FILENAME")?;
                self.close_file(args[1])?;
            }
            "lsof" => {
                arity(&args, 1, "lsof")?;
                output.bytes = self.lsof().into_bytes();
            }
            "lseek" => {
                arity(&args, 3, "lseek FILENAME OFFSET")?;
                self.lseek(args[1], number(args[2])?)?;
            }
            "read" => {
                arity(&args, 3, "read FILENAME SIZE")?;
                output.bytes = self.read(args[1], number(args[2])?)?;
                output.bytes.push(b'\n');
            }
            "write" => {
                arity(&args, 3, "write FILENAME \"STRING\"")?;
                if !tokens[2].quoted {
                    return Err("The write string must be enclosed in double quotes".into());
                }
                self.write(args[1], args[2].as_bytes())?;
            }
            "mv" => {
                arity(&args, 3, "mv FILENAME NEW_FILENAME_OR_DIRECTORY")?;
                self.mv(args[1], args[2])?;
            }
            "rm" => {
                if args.get(1) == Some(&"-r") {
                    arity(&args, 3, "rm -r DIRNAME")?;
                    self.remove_recursive(args[2])?;
                } else {
                    arity(&args, 2, "rm FILENAME")?;
                    self.rm(args[1])?;
                }
            }
            "rmdir" => {
                arity(&args, 2, "rmdir DIRNAME")?;
                self.rmdir(args[1])?;
            }
            "dump" => {
                arity(&args, 2, "dump FILENAME")?;
                output.bytes = self.dump(args[1])?.into_bytes();
            }
            _ => return Err(format!("Unknown command: {}", args[0])),
        }
        Ok(output)
    }

    pub(crate) fn file_entry(&self, name: &str) -> Result<Entry> {
        let entry = self.fs.lookup(self.cwd(), name)?;
        if entry.is_directory() {
            return Err(format!("{} is a directory", name));
        }
        Ok(entry)
    }

    pub(crate) fn open_index(&self, entry: &Entry) -> Option<usize> {
        self.opened.iter().position(|slot| {
            slot.as_ref()
                .map_or(false, |file| file.entry_offset == entry.offset)
        })
    }

    pub(crate) fn require_open(&self, entry: &Entry) -> Result<usize> {
        self.open_index(entry)
            .ok_or_else(|| format!("{} is not open", entry.name()))
    }

    pub(crate) fn require_closed(&self, entry: &Entry) -> Result<()> {
        if self.open_index(entry).is_some() {
            return Err(format!("Close {} first", entry.name()));
        }
        Ok(())
    }

    pub(crate) fn ordinary_entry(&self, name: &str) -> Result<Entry> {
        if name == "." || name == ".." {
            return Err("Cannot modify . or ..".into());
        }
        let entry = self.fs.lookup(self.cwd(), name)?;
        entry.check_writable()?;
        Ok(entry)
    }
}

fn arity(args: &[&str], count: usize, usage: &str) -> Result<()> {
    if args.len() != count {
        return Err(format!("Usage: {}", usage));
    }
    Ok(())
}

fn number(text: &str) -> Result<u64> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("Expected a nonnegative integer".into());
    }
    text.parse().map_err(|_| "Number is too large".into())
}
