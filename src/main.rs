use std::env;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process;

use filesys::shell::Shell;

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args_os().collect();
    if args.len() != 2 {
        return Err("Usage: filesys IMAGE".into());
    }
    let mut shell = Shell::open(Path::new(&args[1]))?;
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let stdout = io::stdout();
    let mut output = stdout.lock();
    let mut line = String::new();
    loop {
        write!(output, "{}", shell.prompt()).map_err(|e| e.to_string())?;
        output.flush().map_err(|e| e.to_string())?;
        line.clear();
        if input.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            break;
        }
        match shell.execute(&line) {
            Ok(result) => {
                output.write_all(&result.bytes).map_err(|e| e.to_string())?;
                if result.exit {
                    break;
                }
            }
            Err(error) => {
                if shell.fs.disk.failed {
                    return Err(error);
                }
                writeln!(output, "Error: {}", error).map_err(|e| e.to_string())?;
            }
        }
    }
    output.flush().map_err(|e| e.to_string())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Error: {}", error);
        process::exit(1);
    }
}
