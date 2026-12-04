//! Child processes without a console window.

use std::process::Command;

/// `CREATE_NO_WINDOW`: a console program started by the GUI gets a hidden
/// console instead of a window that flashes up for its lifetime.
#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Starts `command` without a console window on Windows; elsewhere it does
/// nothing. Use it for every console tool the desktop app runs directly (curl,
/// ssh, taskkill); Git commands get it from devmil-git.
pub fn hide_console_window(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}
