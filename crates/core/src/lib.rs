#[cfg(any(target_os = "android",test))]
mod mobile_terminal;
pub use dk_network::updates;
pub use dk_account::*;
pub use dk_platform::*;
pub use dk_session::*;
use serde_json::{json, Value};
/// A capture stream addresses monitors by position in the host's latest list.
pub fn display_replaced(before: &[Value], after: &[Value], selected: usize) -> bool {
    let Some(previous) = before.get(selected) else { return false };
    let Some(current) = after.get(selected) else { return true };
    for field in ["source_id", "name"] {
        if let (Some(a), Some(b)) = (previous[field].as_str(), current[field].as_str()) {
            if !a.is_empty() && !b.is_empty() && a != b { return true; }
        }
    }
    false
}

/// A reconnect can reorder the capture list. Both inventories must identify
/// the same source unambiguously before the viewer requests an index.
pub fn restore_display(before: &[Value], selected: usize, after: &[Value]) -> Option<usize> {
    let previous = before.get(selected)?;
    let source = previous["source_id"].as_str().filter(|id| !id.trim().is_empty())?;
    let same_source = |display: &Value| display["source_id"].as_str() == Some(source);
    if before.iter().filter(|d| same_source(d)).count() != 1 { return None; }
    let mut matches = after.iter().enumerate().filter(|(_, d)| same_source(d));
    let (index, current) = matches.next()?;
    if matches.next().is_some() { return None; }
    let label = |d: &Value| d["name"].as_str().unwrap_or("").trim().to_string();
    let old_name = label(previous);
    let new_name = label(current);
    if !old_name.is_empty() && !new_name.is_empty() && old_name != new_name { return None; }
    Some(index)
}

pub fn dispatch(v: Value) -> Value {
    match v["op"].as_str() {
        #[cfg(any(target_os = "android",test))]
        Some("terminal_model") => mobile_terminal::request(&v),
        Some("restore_display") => {
            let index = v["before"].as_array().zip(v["after"].as_array())
                .zip(v["selected"].as_u64().and_then(|i| usize::try_from(i).ok()))
                .and_then(|((before, after), i)| restore_display(before, i, after));
            json!({"index":index})
        }
        Some("display_replaced") => {
            let replaced = match (v["before"].as_array(), v["after"].as_array(), v["selected"].as_u64()) {
                (Some(a), Some(b), Some(i)) => display_replaced(a, b, i as usize),
                _ => true,
            };
            json!({"replaced":replaced})
        }
        Some("interruption") => json!({"message":interruption(
            v["kind"].as_str().unwrap_or_default(),
            v["detail"].as_str().unwrap_or_default()
        )}),
        Some("quality") => {
            let dim = |k: &str| v[k].as_u64().unwrap_or_default().min(16384) as u32;
            json!({"value":quality(dim("mbps").clamp(1,30), dim("width"), dim("height"))})
        }
        Some("preview_update") => match updates::check() {
            Ok(status) => json!(status),
            Err(message) => json!({"error": message}),
        },
        Some("identity") => json!(Identity::generate()),
        Some("select") => match serde_json::from_value::<Vec<Peer>>(v["devices"].clone()) {
            Ok(d) => json!(select(&d, v["last"].as_str().unwrap_or_default())),
            Err(_) => Value::Null,
        },
        _ => call(&v).unwrap_or_else(|e| json!({"error":e})),
    }
}
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_dev_deskkite_preview_Core_request(
    mut env: jni::JNIEnv,
    _obj: jni::objects::JObject,
    raw: jni::objects::JString,
) -> jni::sys::jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let s: String = env.get_string(&raw).ok()?.into();
        let v = dispatch(serde_json::from_str(&s).ok()?);
        Some(env.new_string(v.to_string()).ok()?.into_raw())
    }));
    result.ok().flatten().unwrap_or(std::ptr::null_mut())
}

#[test]
fn mobile_interruption_contract() {
    for kind in ["re-input-password", "wait-accept", "connecting"] {
        assert!(dispatch(json!({"op":"interruption","kind":kind}))["message"].is_null());
    }
    let event = json!({"op":"interruption","kind":"error","detail":"Reset by the peer"});
    assert_eq!(dispatch(event)["message"], "远端连接已断开，请确认设备在线后重试");
}

#[cfg(target_os = "android")]
mod mobile_files;

#[test]
fn monitor_list_refresh_tracks_the_selected_capture_source() {
    let a = json!({"source_id":"A","name":"Panel","width":1920});
    let b = json!({"source_id":"B","name":"Panel","width":1920});
    let before = vec![a.clone(), b.clone()];
    assert!(display_replaced(&before, &[b.clone(), a.clone()], 0));
    assert!(display_replaced(&before, &[a.clone()], 1));
    assert!(!display_replaced(&before, &[a.clone()], 0));
    assert!(!display_replaced(&[], &before, 0));
    assert!(!display_replaced(&before, &[json!({"source_id":"A","width":3840})], 0));
    assert!(display_replaced(&before, &[json!({"source_id":"A","name":"New panel"})], 0));
    let event = json!({"op":"display_replaced","before":[a,b],"after":[],"selected":1});
    assert_eq!(dispatch(event)["replaced"], true);
}

#[test]
fn restore_unique_capture_source_after_reconnect() {
    let a = json!({"source_id":"A","name":"Panel","width":1920});
    let b = json!({"source_id":"B","name":"Panel","width":1920});
    let original = vec![a.clone(), b.clone()];
    let moved = json!({"source_id":"B","name":"Panel","width":3840,"x":-3840});
    assert_eq!(restore_display(&original, 1, &[moved, a.clone()]), Some(0));
    assert_eq!(restore_display(&original, 1, &original), Some(1));
    assert_eq!(restore_display(&original, 1, std::slice::from_ref(&a)), None);
    assert_eq!(restore_display(&original, 1, &[b.clone(), b.clone()]), None);
    assert_eq!(restore_display(&[b.clone(), b.clone()], 0, &original), None);
    assert_eq!(restore_display(&original, 1, &[json!({"source_id":"B","name":"Other"})]), None);
    assert_eq!(restore_display(&[json!({"name":"Panel"})], 0, &original), None);
    assert_eq!(dispatch(json!({"op":"restore_display","before":original,"selected":-1,"after":[]})), json!({"index":null}));
}
