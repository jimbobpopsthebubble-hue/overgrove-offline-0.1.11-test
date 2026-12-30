//! Small Windows helpers.
use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        Foundation::*,
        System::{Com::CoTaskMemFree, DataExchange::*, Memory::*, Ole::CF_UNICODETEXT, SystemInformation::*, Threading::*},
        UI::{Controls::Dialogs::*, Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellExecuteW}, WindowsAndMessaging::*},
    },
    core::*,
};

pub fn clipboard() -> String {
    unsafe {
        if OpenClipboard(None).is_err() {
            return String::new();
        }
        let s = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|h| {
            let m = HGLOBAL(h.0);
            let p = GlobalLock(m) as *const u16;
            (!p.is_null()).then(|| {
                let s = PCWSTR(p).to_string().unwrap_or_default();
                let _ = GlobalUnlock(m);
                s
            })
        });
        let _ = CloseClipboard();
        s.unwrap_or_default()
    }
}
/// Opens a folder or a text file with whatever the player uses for it.
pub fn open(p: &Path) {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(p.as_os_str()), None, None, SW_SHOWNORMAL) };
}
fn names(filter: &str) -> Vec<u16> {
    filter.replace('|', "\0").encode_utf16().chain([0, 0]).collect()
}
/// `filter` is like "Minecraft skin (*.png)|*.png".
pub fn pick(owner: HWND, title: &str, filter: &str) -> Option<PathBuf> {
    dialog(owner, title, filter, None)
}
pub fn save_as(owner: HWND, title: &str, filter: &str, name: &str) -> Option<PathBuf> {
    dialog(owner, title, filter, Some(name))
}
fn dialog(owner: HWND, title: &str, filter: &str, save: Option<&str>) -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    for (b, c) in buf.iter_mut().zip(save.unwrap_or("").chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).take(200).collect::<String>().encode_utf16()) {
        *b = c;
    }
    let (filter, title) = (names(filter), HSTRING::from(title));
    let ext = HSTRING::from(save.and_then(|n| n.rsplit_once('.')).map_or("", |n| n.1));
    let mut o = OPENFILENAMEW { lStructSize: size_of::<OPENFILENAMEW>() as u32, hwndOwner: owner, lpstrFilter: PCWSTR(filter.as_ptr()), lpstrFile: PWSTR(buf.as_mut_ptr()), nMaxFile: 1024, lpstrTitle: PCWSTR(title.as_ptr()), lpstrDefExt: PCWSTR(ext.as_ptr()), Flags: OFN_NOCHANGEDIR | OFN_HIDEREADONLY | if save.is_some() { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST }, ..Default::default() };
    unsafe { if save.is_some() { GetSaveFileNameW(&mut o) } else { GetOpenFileNameW(&mut o) } }.as_bool().then(|| PathBuf::from(String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(0)])))
}
pub fn copy(s: &str) -> bool {
    unsafe {
        let u: Vec<u16> = s.encode_utf16().chain([0]).collect();
        let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, u.len() * 2) else { return false };
        let p = GlobalLock(m) as *mut u16;
        if p.is_null() || OpenClipboard(None).is_err() {
            return false;
        }
        std::ptr::copy_nonoverlapping(u.as_ptr(), p, u.len());
        let _ = GlobalUnlock(m);
        let _ = EmptyClipboard();
        // Windows owns the memory once this succeeds.
        let ok = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(m.0))).is_ok();
        let _ = CloseClipboard();
        ok
    }
}
pub fn copy_image(path: &Path) -> bool {
    use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER};
    let Ok(file) = std::fs::File::open(path) else { return false };
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let Ok(mut reader) = decoder.read_info() else { return false };
    let mut buf = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let Ok(info) = reader.next_frame(&mut buf) else { return false };
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 {
        return false;
    }
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => buf[..info.buffer_size()].to_vec(),
        png::ColorType::Rgb => buf[..info.buffer_size()].chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf[..info.buffer_size()].chunks_exact(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Grayscale => buf[..info.buffer_size()].iter().flat_map(|&g| [g, g, g, 255]).collect(),
        _ => return false,
    };
    let hdr = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        biHeight: h as i32,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: w * h * 4,
        ..Default::default()
    };
    let total = size_of::<BITMAPINFOHEADER>() + (w * h * 4) as usize;
    unsafe {
        let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, total) else { return false };
        let p = GlobalLock(m) as *mut u8;
        if p.is_null() {
            let _ = GlobalFree(Some(m));
            return false;
        }
        std::ptr::copy_nonoverlapping(&hdr as *const _ as *const u8, p, size_of::<BITMAPINFOHEADER>());
        let dst = std::slice::from_raw_parts_mut(p.add(size_of::<BITMAPINFOHEADER>()), (w * h * 4) as usize);
        for y in 0..h as usize {
            let src_row = &rgba[(h as usize - 1 - y) * w as usize * 4..(h as usize - y) * w as usize * 4];
            let dst_row = &mut dst[y * w as usize * 4..(y + 1) * w as usize * 4];
            for (s, d) in src_row.chunks_exact(4).zip(dst_row.chunks_exact_mut(4)) {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = s[3];
            }
        }
        let _ = GlobalUnlock(m);
        if OpenClipboard(None).is_err() {
            let _ = GlobalFree(Some(m));
            return false;
        }
        let _ = EmptyClipboard();
        let ok = SetClipboardData(8 /* CF_DIB */, Some(HANDLE(m.0))).is_ok();
        let _ = CloseClipboard();
        ok
    }
}
/// Year, month, day, hour, minute in the player's own time.
pub fn local(t: std::time::SystemTime) -> [u16; 5] {
    use windows::Win32::{Foundation::FILETIME, System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime}};
    let n = t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() / 100) as u64 + 116_444_736_000_000_000;
    let f = FILETIME { dwLowDateTime: n as u32, dwHighDateTime: (n >> 32) as u32 };
    let (mut u, mut l) = Default::default();
    unsafe {
        let _ = FileTimeToSystemTime(&f, &mut u);
        let _ = SystemTimeToTzSpecificLocalTime(None, &u, &mut l);
    }
    [l.wYear, l.wMonth, l.wDay, l.wHour, l.wMinute]
}
pub fn known(f: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(f, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}
pub fn downloads() -> Option<PathBuf> {
    known(&FOLDERID_Downloads)
}
/// Memory in this PC, in megabytes.
pub fn memory() -> u32 {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.map_or(8192, |_| (m.ullTotalPhys >> 20) as u32)
}
pub fn hour() -> f32 {
    let t = unsafe { GetLocalTime() };
    t.wHour as f32 + t.wMinute as f32 / 60.0
}
/// How many seconds the player's clock is ahead of UTC.
pub fn offset() -> i64 {
    let (l, u) = unsafe { (GetLocalTime(), windows::Win32::System::SystemInformation::GetSystemTime()) };
    let m = (l.wHour as i64 - u.wHour as i64) * 60 + l.wMinute as i64 - u.wMinute as i64;
    // From UTC-12 to UTC+14, in quarters of an hour.
    let m = if m > 840 { m - 1440 } else if m < -720 { m + 1440 } else { m };
    (m as f64 / 15.0).round() as i64 * 900
}
/// Month, day and hour on the player's clock.
pub fn date() -> (u16, u16, u16) {
    let t = unsafe { GetLocalTime() };
    (t.wMonth, t.wDay, t.wHour)
}
/// Hands idle memory back to Windows.
/// Returns memory that was used and freed again, such as for unpacking pictures, to Windows.
pub fn tidy() {
    use windows::Win32::System::Memory::*;
    let v = [1u32, 0]; // HEAP_OPTIMIZE_RESOURCES_INFORMATION: version, flags
    unsafe {
        let _ = HeapSetInformation(None, HEAP_INFORMATION_CLASS(3), Some(&v as *const _ as _), size_of_val(&v));
        if let Ok(h) = GetProcessHeap() {
            HeapCompact(h, HEAP_FLAGS(0));
        }
    }
}
pub fn trim() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}
/// Opens a web page in the player's own browser.
pub fn browse(url: &str) {
    if url.starts_with("https://") {
        unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) };
    }
}
pub fn recycle(p: &Path) -> std::result::Result<(), String> {
    use windows::Win32::UI::Shell::*;
    let p: PathBuf = std::path::absolute(p).unwrap_or(p.into()).components().collect();
    let from: Vec<u16> = p.as_os_str().to_string_lossy().encode_utf16().chain([0, 0]).collect();
    let flags = FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_SILENT.0 | FOF_NOERRORUI.0 | FOF_WANTNUKEWARNING.0;
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: flags as u16, ..Default::default() };
    if unsafe { SHFileOperationW(&mut op) } == 0 && !p.exists() { Ok(()) } else { Err("It couldn't be moved to the recycle bin.".into()) }
}
