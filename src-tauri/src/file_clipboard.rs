//! Puts a file on the system clipboard, so it can be pasted into Explorer or another program.

/// Places `path` on the Windows clipboard as a file (CF_HDROP, marked as a copy). `image` adds the picture itself
/// under its registered format name ("PNG" or "JFIF"), which document programs paste as an image.
#[cfg(windows)]
pub fn copy_file(path: &std::path::Path, image: Option<(&str, &[u8])>) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    const CF_HDROP: u32 = 15;
    const DROPEFFECT_COPY: u32 = 1;

    // DROPFILES: offset of the file list (20), a point, fNC, fWide = 1; then the wide path and a double terminator.
    let mut drop: Vec<u8> = [20u32, 0, 0, 0, 1].iter().flat_map(|v| v.to_le_bytes()).collect();
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    drop.extend(wide.iter().flat_map(|c| c.to_le_bytes()));

    let wide_name = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();

    /// Called only while the clipboard is open.
    fn put(format: u32, bytes: &[u8]) -> bool { unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if mem.is_null() {
            return false;
        }
        let dst = GlobalLock(mem) as *mut u8;
        if dst.is_null() {
            GlobalFree(mem);
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
        GlobalUnlock(mem);
        // On success the clipboard owns the memory.
        if SetClipboardData(format, mem).is_null() {
            GlobalFree(mem);
            return false;
        }
        true
    } }

    unsafe {
        // Another program may hold the clipboard for a moment.
        let mut opened = false;
        for _ in 0..10 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if !opened {
            return Err("The clipboard is in use by another program.".into());
        }
        EmptyClipboard();
        let ok = put(CF_HDROP, &drop);
        let effect = RegisterClipboardFormatW(wide_name("Preferred DropEffect").as_ptr());
        if effect != 0 {
            put(effect, &DROPEFFECT_COPY.to_le_bytes());
        }
        if let Some((name, bytes)) = image {
            let format = RegisterClipboardFormatW(wide_name(name).as_ptr());
            if format != 0 {
                put(format, bytes);
            }
        }
        CloseClipboard();
        if ok { Ok(()) } else { Err("The file could not be put on the clipboard.".into()) }
    }
}

#[cfg(not(windows))]
pub fn copy_file(_path: &std::path::Path, _image: Option<(&str, &[u8])>) -> Result<(), String> {
    Err("Copying a file to the clipboard is available on Windows only.".into())
}
