use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};

// The directory accepts 100 printable Unicode scalars including " · Preview".
fn label(raw: &str) -> Option<String> {
    let pieces: String = raw.chars().filter_map(|ch| {
        if ch.is_whitespace() || ch.general_category_group() == GeneralCategoryGroup::Separator {
            Some(' ')
        } else if ch.general_category_group() == GeneralCategoryGroup::Other {
            None
        } else {
            Some(ch)
        }
    }).collect();
    let compact = pieces.split_whitespace().collect::<Vec<_>>().join(" ");
    let bounded: String = compact.chars().take(90).collect();
    let name = bounded.trim_end();
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(target_os = "macos")]
fn native_name() -> Option<String> {
    use core_foundation::{base::TCFType, string::CFString};
    use system_configuration_sys::dynamic_store_copy_specific::SCDynamicStoreCopyComputerName;
    // Null store selects the current system store. Copy returns an owned CFString.
    let raw = unsafe { SCDynamicStoreCopyComputerName(std::ptr::null(), std::ptr::null_mut()) };
    if raw.is_null() { return None; }
    Some(unsafe { CFString::wrap_under_create_rule(raw) }.to_string())
}

#[cfg(windows)]
fn native_name() -> Option<String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetComputerNameExW(format: i32, buf: *mut u16, len: *mut u32) -> i32;
    }
    const PHYSICAL_DNS_HOSTNAME: i32 = 5;
    let mut buffer = [0u16; 256];
    let mut len = buffer.len() as u32;
    let ok = unsafe { GetComputerNameExW(PHYSICAL_DNS_HOSTNAME, buffer.as_mut_ptr(), &mut len) };
    if ok == 0 { return None; }
    String::from_utf16(&buffer[..len as usize]).ok()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn native_name() -> Option<String> {
    std::env::var("HOSTNAME").ok()
}

pub fn computer_name() -> String {
    native_name().as_deref().and_then(label).unwrap_or_else(|| {
        match std::env::consts::OS { "windows" => "Windows", "macos" => "Mac", _ => "Computer" }.into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_labels_preserve_scripts_and_reserve_the_suffix() {
        assert_eq!(label(" 书房\t小机\u{200b}\u{e001} 🖥 "), Some("书房 小机 🖥".into()));
        assert_eq!(label(&"🖥".repeat(110)).unwrap().chars().count(), 90);
        assert_eq!(label(" \u{200b}\u{e001}"), None);
    }

    #[cfg(windows)]
    #[test]
    fn reads_the_windows_host_name() {
        let output = std::process::Command::new("hostname.exe").output().unwrap();
        assert!(output.status.success());
        let hostname = String::from_utf8_lossy(&output.stdout);
        assert!(native_name().unwrap().eq_ignore_ascii_case(hostname.trim()));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn native_name_matches_system_configuration() {
        let output = std::process::Command::new("/usr/sbin/scutil").args(["--get","ComputerName"]).output().unwrap();
        assert!(output.status.success());
        assert_eq!(native_name().as_deref(), Some(std::str::from_utf8(&output.stdout).unwrap().trim_end()));
    }
}
