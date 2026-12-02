pub mod boot;
pub mod directory;
pub mod disk;
pub mod fat;
mod files;
pub mod lexer;
mod modify;
mod navigation;
pub mod shell;

pub type Result<T> = std::result::Result<T, String>;
