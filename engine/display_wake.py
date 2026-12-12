"""Prepare the Windows host's one-shot display wake without moving the pointer."""


def install(patch):
    original = b"""    #[cfg(windows)]
    std::thread::spawn(|| {
        mouse_move_relative(-6, -6);
        std::thread::sleep(std::time::Duration::from_millis(30));
        mouse_move_relative(6, 6);
    });"""
    replacement = b"""    #[cfg(windows)]
    {
        use winapi::um::{winbase::SetThreadExecutionState, winnt::ES_DISPLAY_REQUIRED};
        // Reset the display idle timer once, including for view-only sessions.
        if unsafe { SetThreadExecutionState(ES_DISPLAY_REQUIRED) } == 0 {
            log::warn!("Windows display wake request failed: {}", std::io::Error::last_os_error());
        }
    }"""
    patch("server/connection.rs", original, replacement)
