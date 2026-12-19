//! Keeps stray game-mod proxy DLLs beside the launcher out of its process
//! (VODKA 0.8.1 launcher hotfix). All launcher imports are Windows DLLs, so
//! the process searches System32 alone; child processes keep the normal order.

use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};

/// Call first in `main`, before any other load or thread.
pub(crate) fn restrict() {
    // SAFETY: documented process-local flag; not inherited by child processes.
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
}
