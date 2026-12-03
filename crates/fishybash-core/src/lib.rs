//! The logic of fishyBash, independent of Bash and Readline.
//!
//! Everything here is plain Rust and tested with `cargo test`. The Bash module
//! (`crates/fishybash`) reads Readline's state, calls these functions and writes the
//! result to the terminal.

pub mod ansi;
pub mod cmdline;
pub mod describe;
pub mod fuzzy;
pub mod highlight;
pub mod lscolors;
pub mod names;
pub mod pager;
pub mod suggest;
pub mod theme;
pub mod width;
