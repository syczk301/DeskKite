// Only the phone's private staging directory crosses JNI. Never use a native pointer as a handle.
use crate::transfer::{BlockAction, BlockRecovery, valid_name, Offer, Received, Receiver, Sender, MAX_PACKET};
use jni::{
    objects::{JByteArray, JObject, JString},
    sys::{jbyteArray, jint, jlong},
    JNIEnv,
};
use std::{collections::BTreeMap, path::Path, sync::Mutex};

enum Job {
    Tx(Sender),
    Rx(Receiver),
}
struct Transfer {
    job: Job,
    recovery: BlockRecovery,
}
impl Transfer {
    fn new(job: Job, packet: &[u8]) -> Self {
        let mut recovery = BlockRecovery::default();
        recovery.sent(packet);
        Self { job, recovery }
    }
}
static ACTIVE: Mutex<BTreeMap<i64, Transfer>> = Mutex::new(BTreeMap::new());

fn step(id: i64, op: i32, path: &str, raw: &[u8]) -> Option<Vec<u8>> {
    if op == 4 {
        let offer = Offer::parse(raw).ok()?;
        return Some(
            serde_json::json!({"name":offer.name(),"size":offer.size()})
                .to_string()
                .into_bytes(),
        );
    }
    if op == 6 {
        return valid_name(path).then(Vec::new);
    }
    let mut jobs = ACTIVE.lock().ok()?;
    if op == 5 {
        jobs.remove(&id);
        return Some(vec![]);
    }
    if op == 7 {
        return jobs.get_mut(&id)?.recovery.retry_ack();
    }
    if op == 3 || op == 8 {
        // Op 3 preserves the original strict interface for protocol probes.
        // Op 8 returns the ordinary DKF1 record (or empty completion), [0]
        // for an ignored duplicate, or [1] followed by the cached DATA.
        let ack;
        let raw = if op == 8 {
            match jobs.get_mut(&id)?.recovery.incoming(raw) {
                BlockAction::Ignore => return Some(vec![0]),
                BlockAction::Resend(data) => {
                    let mut result = Vec::with_capacity(data.len() + 1);
                    result.push(1);
                    result.extend_from_slice(&data);
                    return Some(result);
                }
                BlockAction::DeliverAck(packet) => { ack = packet; &ack[..] }
                BlockAction::Deliver => raw,
            }
        } else { raw };
        let Transfer { job, mut recovery } = jobs.remove(&id)?;
        let (next, out) = match job {
            Job::Tx(tx) => match tx.advance(raw).ok()? {
                Some((tx, p)) => (Job::Tx(tx), p),
                None => return Some(vec![]),
            },
            Job::Rx(rx) => match rx.advance(raw).ok()? {
                Received::Continue(rx, p) => (Job::Rx(rx), p),
                Received::Complete(_, p) => return Some(p),
            },
        };
        recovery.sent(&out);
        jobs.insert(id, Transfer { job: next, recovery });
        return Some(out);
    }
    if jobs.len() >= 2 || jobs.contains_key(&id) {
        return None;
    }
    match op {
        1 => {
            let tx = Sender::open(Path::new(path)).ok()?;
            let request = tx.offer().request();
            jobs.insert(id, Transfer::new(Job::Tx(tx), &request));
            Some(request)
        }
        2 => {
            let (rx, ack) = Offer::parse(raw).ok()?.accept(Path::new(path)).ok()?;
            jobs.insert(id, Transfer::new(Job::Rx(rx), &ack));
            Some(ack)
        }
        _ => None,
    }
}

#[no_mangle]
pub extern "system" fn Java_dev_deskkite_preview_FileCore_step(
    mut env: JNIEnv,
    _obj: JObject,
    id: jlong,
    op: jint,
    path: JString,
    bytes: JByteArray,
) -> jbyteArray {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if env.get_array_length(&bytes).ok()? as usize > MAX_PACKET {
            return None;
        }
        let path: String = env.get_string(&path).ok()?.into();
        let out = step(id, op, &path, &env.convert_byte_array(bytes).ok()?)?;
        Some(env.byte_array_from_slice(&out).ok()?.into_raw())
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}
