//! Output to the terminal, through Readline's own output stream so the order
//! matches Readline's output.

use crate::ffi;

pub fn write(bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    // SAFETY: rl_outstream is a valid FILE* (or NULL before the first readline()).
    unsafe {
        let f = ffi::rl_outstream;
        if !f.is_null() {
            libc::fwrite(bytes.as_ptr().cast(), 1, bytes.len(), f);
        }
    }
}

pub fn flush() {
    // SAFETY: as above.
    unsafe {
        let f = ffi::rl_outstream;
        if !f.is_null() {
            libc::fflush(f);
        }
    }
}

/// (rows, columns) of the terminal according to Readline.
pub fn screen_size() -> (usize, usize) {
    let (mut rows, mut cols) = (0, 0);
    // SAFETY: Readline writes two ints.
    unsafe { ffi::rl_get_screen_size(&raw mut rows, &raw mut cols) };
    (rows.max(1) as usize, cols.max(1) as usize)
}
