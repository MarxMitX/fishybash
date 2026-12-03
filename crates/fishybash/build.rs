fn main() {
    // Never unload the library from memory (not even on `enable -d`):
    // Readline keeps pointers to our commands in its function table
    // (rl_add_defun cannot be undone). After unloading, these commands
    // simply pass through to Readline.
    println!("cargo:rustc-cdylib-link-arg=-Wl,-z,nodelete");
}
