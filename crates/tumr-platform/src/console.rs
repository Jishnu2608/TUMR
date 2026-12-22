//! Reading a passphrase from the person at the keyboard.

use std::io::{self, IsTerminal as _, Write as _};

use windows_sys::Win32::System::Console::{
    GetConsoleMode, GetStdHandle, SetConsoleMode, ENABLE_ECHO_INPUT, STD_INPUT_HANDLE,
};

/// Asks for a line without showing what is typed.
///
/// # Errors
/// Input or output is not a console: a passphrase is never taken from a pipe or a file, so a
/// script or a coding agent cannot supply one.
pub fn read_hidden(prompt: &str) -> io::Result<String> {
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return Err(io::Error::other(
            "this needs a person at a terminal: run it yourself and type the passphrase",
        ));
    }
    eprint!("{prompt}");
    io::stderr().flush()?;
    // SAFETY: the standard input handle belongs to the process; `mode` outlives the call.
    let (handle, mode) = unsafe {
        let handle = GetStdHandle(STD_INPUT_HANDLE);
        let mut mode = 0;
        if GetConsoleMode(handle, &raw mut mode) == 0 {
            return Err(io::Error::last_os_error());
        }
        if SetConsoleMode(handle, mode & !ENABLE_ECHO_INPUT) == 0 {
            return Err(io::Error::last_os_error());
        }
        (handle, mode)
    };
    let mut line = String::new();
    let read = io::stdin().read_line(&mut line);
    // SAFETY: same handle; puts back the mode read above.
    unsafe { SetConsoleMode(handle, mode) };
    eprintln!();
    read?;
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_pipe_is_refused() {
        use std::io::IsTerminal as _;
        if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
            let e = super::read_hidden("? ").unwrap_err();
            assert!(e.to_string().contains("person at a terminal"));
        }
    }
}
