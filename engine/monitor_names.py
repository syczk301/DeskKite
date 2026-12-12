"""Preserve per-display metadata in login and display-change events."""
import hashlib
import shutil
import sys
import time
from pathlib import Path

project = Path(__file__).resolve().parents[1]
root = Path(sys.argv[1]).resolve()
assert root in [(project / ".tools" / n).resolve() for n in ("engine", "mobile")]
backup = project / ".tools" / "backups" / ("display-names-" + str(time.time_ns()))


def patch(rel, old, new):
    file = root / "src" / rel
    data = file.read_bytes()
    if new.encode() in data:
        return
    assert data.count(old.encode()) == 1, rel
    dest = backup / rel
    if not dest.exists():
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(file, dest)
    assert hashlib.sha256(data).digest() == hashlib.sha256(file.read_bytes()).digest()
    file.write_bytes(data.replace(old.encode(), new.encode()))


sig = "fn set_displays(&self, displays: &Vec<DisplayInfo>)"
patch("ui_session_interface.rs", sig + ";", sig[:-1] + ", additions: &str);")
patch("ui/remote.rs", sig + " {", sig[:-1] + ", _additions: &str) {")
patch("client/io_loop.rs", "self.handler.set_displays(&pi.displays);",
      "self.handler.set_displays(&pi.displays, &pi.platform_additions);")
patch("flutter.rs", sig + " {", sig[:-1] + ", additions: &str) {")
patch("flutter.rs", "Self::make_displays_msg(displays)", "Self::make_displays_msg(displays, additions)")
patch("flutter.rs", "Self::make_displays_msg(&pi.displays)", "Self::make_displays_msg(&pi.displays, &pi.platform_additions)")
patch("flutter.rs", """fn make_displays_msg(displays: &Vec<DisplayInfo>) -> String {
        let mut msg_vec = Vec::new();
        for ref d in displays.iter() {""", """fn make_displays_msg(displays: &[DisplayInfo], additions: &str) -> String {
        let metadata = serde_json::from_str::<serde_json::Value>(additions).ok();
        let names = metadata.as_ref().and_then(|v| v["deskkite_monitor_names"].as_array())
            .filter(|list| list.len() == displays.len());
        let mut msg_vec = Vec::new();
        for (i, d) in displays.iter().enumerate() {""")
legacy_row = """            let mut row = serde_json::json!(h);
            if let Some(name) = names.and_then(|list| list[i].as_str()).map(str::trim)
                .filter(|s| !s.is_empty() && s.chars().count() <= 80 &&
                    !s.chars().any(|c| c.is_control() || matches!(c, '\\u{202a}'..='\\u{202e}' | '\\u{2066}'..='\\u{2069}'))) {
                row["name"] = serde_json::json!(name);
            }
            msg_vec.push(row);
        }
        serde_json::ser::to_string(&msg_vec)"""
# A screen name is a model label. Two units of the same model can be attached.
# Keep the capture API's own display identifier inside the local viewer event.
row = legacy_row.replace("            msg_vec.push(row);", """            if !d.name.is_empty() {
                row["source_id"] = serde_json::json!(&d.name);
            }
            msg_vec.push(row);""")
emitter = (root / "src/flutter.rs").read_text()
if row not in emitter:
    previous = legacy_row if legacy_row in emitter else "            msg_vec.push(h);\n        }\n        serde_json::ser::to_string(&msg_vec)"
    patch("flutter.rs", previous, row)


# Keep the numeric capture identifier for changing displays and resolutions.
patch("platform/macos.mm", 'extern "C" float BackingScaleFactor(uint32_t display) {', '''extern "C" bool DeskKiteMonitorName(uint32_t display, char *out, size_t capacity) {
    @autoreleasepool {
        if (@available(macOS 10.15, *)) {
            for (NSScreen *screen in [NSScreen screens]) {
                NSNumber *number = screen.deviceDescription[@"NSScreenNumber"];
                if (number && number.unsignedIntValue == display) {
                    return [screen.localizedName getCString:out maxLength:capacity encoding:NSUTF8StringEncoding];
                }
            }
        }
        return false;
    }
}

extern "C" float BackingScaleFactor(uint32_t display) {''')
patch("server/display_service.rs", "#[cfg(windows)]\npub(super) fn add_monitor_names(",
      '''#[cfg(target_os = "macos")]
pub(super) fn add_monitor_names(additions: &mut serde_json::Map<String, serde_json::Value>, displays: &[DisplayInfo]) {
    extern "C" {
        fn DeskKiteMonitorName(display: u32, out: *mut std::os::raw::c_char, capacity: usize) -> bool;
    }
    let names: Vec<_> = displays.iter().map(|d| {
        let mut buf = [0i8; 321];
        d.name.parse::<u32>().ok().and_then(|id| unsafe {
            DeskKiteMonitorName(id, buf.as_mut_ptr(), buf.len()).then(|| std::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned())
        }).unwrap_or_default()
    }).collect();
    additions.insert("deskkite_monitor_names".into(), serde_json::json!(names));
}

#[cfg(windows)]
pub(super) fn add_monitor_names(''')
patch("server/display_service.rs", "    pi.displays = displays;\n\n    #[cfg(windows)]",
      '''    pi.displays = displays;
    #[cfg(target_os = "macos")]
    {
        let mut additions = serde_json::Map::new();
        add_monitor_names(&mut additions, &pi.displays);
        pi.platform_additions = serde_json::to_string(&additions).unwrap_or_default();
    }

    #[cfg(windows)]''')
patch("server/connection.rs", "#[cfg(windows)]\n                    {\n                        super::display_service::add_monitor_names",
      '#[cfg(any(windows, target_os = "macos"))]\n                    {\n                        super::display_service::add_monitor_names')
