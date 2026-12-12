// Read neutral VERSIONINFO resources as data. Opening a candidate for inspection must not run it.
use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path, ptr};

#[link(name = "version")]
unsafe extern "system" {
    fn GetFileVersionInfoSizeExW(flags: u32, path: *const u16, handle: *mut u32) -> u32;
    fn GetFileVersionInfoExW(flags: u32, path: *const u16, handle: u32, size: u32, data: *mut c_void) -> i32;
    fn VerQueryValueW(data: *const c_void, name: *const u16, value: *mut *mut c_void, len: *mut u32) -> i32;
}

const NEUTRAL: u32 = 2; // FILE_VER_GET_NEUTRAL
const INVALID: &str = "无法确认 Windows Preview 安装包的产品与版本，请重新检查更新";

struct VersionInfo(Vec<u32>);

impl VersionInfo {
    fn read(path: &Path) -> Option<Self> {
        let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut ignored = 0;
        let size = unsafe { GetFileVersionInfoSizeExW(NEUTRAL, path.as_ptr(), &mut ignored) };
        if !(1..=1024 * 1024).contains(&size) { return None; }
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        let ok = unsafe { GetFileVersionInfoExW(NEUTRAL, path.as_ptr(), 0, size, data.as_mut_ptr().cast()) };
        (ok != 0).then_some(Self(data))
    }

    // For Translation the length is bytes. For strings it is UTF-16 code units.
    fn query(&self, name: &str, unit: usize) -> Option<&[u8]> {
        let name: Vec<_> = name.encode_utf16().chain([0]).collect();
        let mut value = ptr::null_mut();
        let mut len = 0;
        let data = self.0.as_ptr();
        let ok = unsafe { VerQueryValueW(data.cast(), name.as_ptr(), &mut value, &mut len) };
        if ok == 0 || len == 0 { return None; }
        let start = (value as usize).checked_sub(data as usize)?;
        let end = start.checked_add((len as usize).checked_mul(unit)?)?;
        // All returned views must lie inside the initialized, immutable version buffer.
        let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), self.0.len() * 4) };
        bytes.get(start..end)
    }

    fn matches(&self, translation: &str, key: &str, expected: &str) -> bool {
        let name = format!(r"\StringFileInfo\{translation}\{key}");
        self.query(&name, 2).is_some_and(|bytes| {
            bytes.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]]))
                .eq(expected.encode_utf16().chain([0]))
        })
    }
}

pub(super) fn installer_notice(path: &Path, version: &str) -> Result<String, String> {
    let info = VersionInfo::read(path).ok_or(INVALID)?;
    let translations = info.query(r"\VarFileInfo\Translation", 1).ok_or(INVALID)?;
    if translations.len() % 4 != 0 { return Err(INVALID.into()); }
    for pair in translations.chunks_exact(4) {
        let lang = u16::from_le_bytes([pair[0], pair[1]]);
        let codepage = u16::from_le_bytes([pair[2], pair[3]]);
        let table = format!("{lang:04x}{codepage:04x}");
        if !info.matches(&table, "ProductName", "DeskKite") ||
            !info.matches(&table, "ProductVersion", version) {
            return Err("Windows 安装包的产品名称或版本与 Preview 发布信息不一致".into());
        }
    }
    Ok(format!("已核对 DeskKite {version} 安装包"))
}
