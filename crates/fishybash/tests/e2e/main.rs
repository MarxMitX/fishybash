//! End-to-end tests: a real interactive Bash + bash-completion + fishyBash in a
//! pseudo-terminal (80×20), checked through a terminal emulator.
//!
//! Requirements: bash-completion in /usr/share/bash-completion/ and `whatis`
//! (man-db). The eza and atuin tests skip themselves when those programs are
//! missing. `FISHYBASH_SO=/path/libfishybash.so` tests a specific library (e.g. the
//! release build).

mod support;

mod activation;
mod colors;
mod completion;
mod descriptions;
mod fuzzy;
mod shell;
mod suggestions;
