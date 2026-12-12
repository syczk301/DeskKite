//! Android renderer bridge. This state never authenticates a peer, connects a
//! socket or executes input. The transport must check authorization independently.
use dk_session::terminal::{Phase, Size, Terminal};
use serde_json::{json, Value};
use std::{sync::Mutex, time::Instant};

static MODEL: Mutex<Option<Terminal>> = Mutex::new(None);

fn size(req: &Value) -> Option<Size> {
    Size::new(
        req["rows"].as_u64()?.try_into().ok()?,
        req["cols"].as_u64()?.try_into().ok()?,
    )
}

fn dispatch(req: &Value, slot: &mut Option<Terminal>) -> Option<Value> {
    let action = req["action"].as_str()?;
    let id = req["id"].as_i64()?.try_into().ok()?;
    let peer = req["peer"].as_str()?;
    let now = Instant::now();
    if action == "begin" {
        if slot.is_some() {
            return None;
        }
        *slot = Some(Terminal::request(peer, id, size(req)?, now)?);
    }
    let model = slot.as_mut().filter(|m| m.matches(peer, id))?;
    model.expire(now);
    let mut reply = json!({"ok":true});
    match action {
        "begin" | "status" => {}
        "transport" => {
            if !model.transport(peer, &req["event"], now) {
                return None;
            }
        }
        "interrupt" => model.interrupt(),
        "decision" => {
            if !model.decision(peer, id, req["granted"].as_bool()?, now) {
                return None;
            }
        }
        "response" => {
            if !model.response(peer, &req["event"], now) {
                return None;
            }
        }
        "input" => {
            let bytes = model.input(
                req["key"].as_str()?,
                req["text"].as_str().unwrap_or_default(),
            )?;
            reply["data"] = String::from_utf8(bytes).ok()?.into();
        }
        "resize" => {
            if !model.resize(size(req)?) {
                return None;
            }
        }
        "scroll" => {
            if !model.scroll_to(req["offset"].as_u64()?.try_into().ok()?) {
                return None;
            }
        }
        "screen" => {}
        "release" => {
            model.close();
            *slot = None;
            return Some(json!({"ok":true,"phase":"closed"}));
        }
        _ => return None,
    }
    reply["phase"] = Value::from(match model.phase() {
        Phase::Waiting => "waiting",
        Phase::Opening => "opening",
        Phase::Open => "open",
        Phase::Closed => "closed",
        Phase::Expired => "expired",
        Phase::Denied => "denied",
        Phase::Error => "error",
    });
    if matches!(action, "screen" | "scroll" | "resize") {
        reply["screen"] = serde_json::to_value(model.screen()).ok()?;
    }
    Some(reply)
}

pub(super) fn request(req: &Value) -> Value {
    MODEL
        .lock()
        .ok()
        .and_then(|mut slot| dispatch(req, &mut slot))
        .unwrap_or_else(|| json!({"ok":false}))
}

#[test]
fn mobile_session_does_not_share_content_between_owners() {
    let mut slot = None;
    let mut call = |id: i32, action: &str, event: Value| {
        dispatch(
            &json!({"id":id,"peer":"1234567890","action":action,
        "rows":10,"cols":40,"event":event,"granted":true,"key":"up"}),
            &mut slot,
        )
    };
    assert!(call(10, "begin", Value::Null).is_some());
    assert!(call(10, "input", Value::Null).is_none());
    assert!(call(11, "begin", Value::Null).is_none());
    assert!(call(10, "decision", Value::Null).is_some());
    let opened =
        json!({"name":"terminal_response","type":"opened","terminal_id":10,"success":true});
    assert_eq!(
        call(10, "response", opened.clone()).unwrap()["phase"],
        "open"
    );
    assert!(call(
        10,
        "response",
        json!({"name":"terminal_response","type":"data","terminal_id":10,"data":"SGk="})
    )
    .is_some());
    assert_eq!(
        call(10, "screen", Value::Null).unwrap()["screen"]["rows"][0][0]["text"],
        "Hi"
    );
    assert!(call(11, "screen", Value::Null).is_none());
    assert!(call(11, "release", Value::Null).is_none());
    assert_eq!(call(10, "input", Value::Null).unwrap()["data"], "\u{1b}[A");
    assert!(call(10, "release", Value::Null).is_some());
    assert!(call(11, "begin", Value::Null).is_some());
    assert!(call(11, "response", opened).is_none());
    assert!(call(11, "screen", Value::Null).unwrap()["screen"].is_null());
}

#[test]
fn mobile_transport_requires_fresh_grant_and_clears_on_interruption() {
    let mut slot = None;
    let mut call = |action: &str, event: Value| {
        dispatch(
            &json!({"peer":"1234567890","id":9,
        "rows":24,"cols":80,"action":action,"event":event}),
            &mut slot,
        )
    };
    let opened = json!({"name":"terminal_response","type":"opened","terminal_id":9,"success":true});
    assert!(call("begin", Value::Null).is_some());
    assert!(call("transport", opened.clone()).is_none());
    assert_eq!(
        call(
            "transport",
            json!({"name":"terminal_grant","terminal_id":9})
        )
        .unwrap()["phase"],
        "opening"
    );
    assert_eq!(call("transport", opened).unwrap()["phase"], "open");
    assert_eq!(call("interrupt", Value::Null).unwrap()["phase"], "error");
    assert!(call("screen", Value::Null).unwrap()["screen"].is_null());
    assert!(call("release", Value::Null).is_some());
}
