use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub os: String,
    pub online: bool,
    #[serde(default)]
    pub caps: Vec<String>,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub kind: String,
}
pub fn select(peers: &[Peer], last: &str) -> Option<Peer> {
    peers
        .iter()
        .find(|d| d.id == last)
        .or_else(|| peers.iter().find(|d| d.online))
        .or_else(|| peers.first())
        .cloned()
}
/// Older directories can echo arbitrary device capabilities without
/// implementing terminal identity. Require both the service and the peer.
pub fn terminal_directory(auth: &Value) -> bool {
    auth["terminal_identity_version"].as_u64() == Some(1)
}

fn directory_devices(reply: &Value, local: &Value) -> Result<Vec<Peer>, String> {
    let mut devices: Vec<Peer> =
        serde_json::from_value(reply["devices"].clone()).map_err(|_| "设备列表格式错误")?;
    devices.retain(|p| p.id != *local && !p.id.is_empty());
    if !terminal_directory(reply) {
        for peer in &mut devices {
            peer.caps.retain(|cap| cap != "terminal");
        }
    }
    Ok(devices)
}

#[test]
fn terminal_requires_directory_support_without_hiding_other_capabilities() {
    let mut reply = json!({"devices":[
        {"id":"1","name":"local","os":"macos","online":true},
        {"id":"2","name":"pc","os":"windows","online":true,"caps":["host","terminal","view"]}
    ]});
    let read = |r: &Value| {
        let devices = directory_devices(r, &json!("1")).unwrap();
        assert_eq!(devices.len(), 1);
        devices[0].caps.clone()
    };
    assert_eq!(read(&reply), ["host", "view"]);
    for invalid in [json!(null), json!(true), json!("1"), json!(0), json!(2)] {
        reply["terminal_identity_version"] = invalid;
        assert_eq!(read(&reply), ["host", "view"]);
    }
    reply["terminal_identity_version"] = json!(1);
    assert_eq!(read(&reply), ["host", "terminal", "view"]);
}

// A removal must refer to the exact login that was shown in the confirmation dialog.
// Never interpret a normal sync from a legacy directory as successful removal.
fn management_target<'a>(v: &'a Value, op: &str) -> Result<&'a str, String> {
    let peer = v[format!("{op}_peer")].as_str().unwrap_or_default();
    let proof = v[format!("{op}_tag")].as_str().unwrap_or_default();
    if v["id"].as_str().is_none_or(|id| id.is_empty() || id == peer)
        || !(4..=32).contains(&peer.len())
        || !peer
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || proof.len() != 64
        || !proof
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("设备状态已变化，请刷新后重新确认".into());
    }
    Ok(peer)
}

fn removal_confirmed(r: &Value, peer: &str) -> bool {
    r["removed_peer"].as_str() == Some(peer)
        && r["devices"].as_array().is_some_and(|rows| {
            rows.iter()
                .all(|row| row["id"].as_str().is_some_and(|id| id != peer))
        })
        && r["device_removals"].get(peer).is_none()
}

#[test]
fn removal_needs_a_different_peer_and_an_explicit_matching_receipt() {
    let mut v = json!({"id":"local","remove_peer":"other","remove_tag":"a1".repeat(32)});
    assert_eq!(management_target(&v,"remove").unwrap(), "other");
    for bad in ["local", "", "x", "other peer", "abc/def"] {
        v["remove_peer"] = json!(bad);
        assert!(management_target(&v,"remove").is_err());
    }
    v["remove_peer"] = json!("other");
    for bad in ["".to_owned(), "a".repeat(63), "Z".repeat(64)] {
        v["remove_tag"] = json!(bad);
        assert!(management_target(&v,"remove").is_err());
    }
    assert!(!removal_confirmed(&json!({"devices":[]}), "other"));
    assert!(!removal_confirmed(
        &json!({"removed_peer":"local","devices":[]}),
        "other"
    ));
    assert!(!removal_confirmed(
        &json!({"removed_peer":"other","devices":[{"id":"other"}]}),
        "other"
    ));
    assert!(!removal_confirmed(
        &json!({"removed_peer":"other","device_removals":{"other":"a"},"devices":[]}),
        "other"
    ));
    assert!(removal_confirmed(
        &json!({"removed_peer":"other","devices":[{"id":"kept"}]}),
        "other"
    ));
}

pub fn call(v: &Value) -> Result<Value, String> {
    let op = v["op"].as_str().ok_or("无效操作")?;
    let removal = (op == "remove").then(|| management_target(v,op)).transpose()?;
    let rename = (op == "rename").then(|| management_target(v,op)).transpose()?;
    let action = if removal.is_some() || rename.is_some() { "sync" } else { op };
    let token = v["token"].as_str().unwrap_or_default();
    let os = std::env::consts::OS;
    let mut body = json!({"id":v["id"],"device":v["device"],"name":v["name"],"os":os,
        "version":env!("CARGO_PKG_VERSION"),"kind":if os=="android"{v["kind"].as_str().unwrap_or("phone")}else{"desktop"},
        "caps":v["caps"].as_str().unwrap_or("directory")});
    if matches!(action, "login" | "register") {
        for k in ["user", "password", "invite"] {
            body[k] = json!(v[k].as_str().unwrap_or_default());
        }
    } else if token.is_empty() {
        return Err("请重新登录".into());
    }
    if action != "logout" && (removal.is_some() || v["manage"] == "remove-v1") {
        body["manage"] = json!("remove-v1");
    }
    if let Some(peer) = removal {
        body["remove_peer"] = json!(peer);
        body["remove_tag"] = v["remove_tag"].clone();
    }
    if let Some(peer) = rename {
        let label=v["rename_label"].as_str().ok_or("缺少设备名称")?;
        body["manage"]=json!("remove-v1");
        body["rename_peer"]=json!(peer);
        body["rename_tag"]=v["rename_tag"].clone();
        body["rename_label"]=json!(label);
    }
    let mut r = dk_network::request(action, &body, token)?;
    if let Some(peer) = rename {
        if !rename_confirmed(&r, peer, body["rename_label"].as_str().unwrap_or_default()) {
            return Err("未能确认重命名结果，请刷新设备列表".into());
        }
    }
    if removal.is_some_and(|peer| !removal_confirmed(&r, peer)) {
        return Err("未能确认删除结果，请刷新设备列表".into());
    }
    if action != "logout" {
        r["devices"] = json!(directory_devices(&r, &v["id"])?);
        if action == "sync" {
            r["token"] = json!(token)
        }
        if r["token"].as_str().map(str::len) != Some(43) {
            return Err("无效登录凭证".into());
        }
        r["device"] = v["device"].clone();
    }
    Ok(r)
}
#[test]
fn last_before_online() {
    let d:Vec<Peer>=serde_json::from_value(json!([{"id":"1","name":"Mac","online":false,"os":"macos"},{"id":"2","name":"PC","online":true,"os":"windows"}])).unwrap();
    assert_eq!(select(&d, "1").unwrap().id, "1");
    assert_eq!(select(&d, "").unwrap().id, "2");
    assert!(select(&[], "").is_none());
}

fn rename_confirmed(reply:&Value, peer:&str, label:&str)->bool {
    reply["renamed_peer"].as_str()==Some(peer) && reply["devices"].as_array().is_some_and(|rows|
        rows.iter().any(|row| row["id"]==peer && row["name"].as_str().is_some_and(|name|
            !name.is_empty() && (label.is_empty() || name==label))))
}
#[test]
fn rename_needs_a_receipt_and_a_matching_visible_name() {
    let mut r=json!({"devices":[{"id":"peer","name":"书房"}]});
    assert!(!rename_confirmed(&r,"peer","书房"));
    r["renamed_peer"]=json!("peer");
    assert!(rename_confirmed(&r,"peer","书房"));
    assert!(rename_confirmed(&r,"peer",""));
    assert!(!rename_confirmed(&r,"peer","公司"));
    assert!(!rename_confirmed(&r,"other","书房"));
}
