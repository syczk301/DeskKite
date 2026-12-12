// One foreground receive grant, one authenticated desktop, one file offer at a time.
use std::sync::{Mutex, atomic::{AtomicBool, Ordering}};
static ENABLED: AtomicBool = AtomicBool::new(false);
static PEER: Mutex<Option<(i32, String)>> = Mutex::new(None);

pub(super) fn open() -> bool { ENABLED.load(Ordering::Acquire) }
pub(super) fn enable() { ENABLED.store(true, Ordering::Release); }
pub(super) fn disable() {
    ENABLED.store(false, Ordering::Release);
    PEER.lock().unwrap().take();
}
pub(crate) fn claim(route: i32, id: &str) -> bool {
    let mut peer = PEER.lock().unwrap();
    if !open() || peer.is_some() || route <= 0 || id.len() != 10 || !id.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    *peer = Some((route, id.to_owned()));
    true
}
pub(crate) fn release(route: i32) {
    let mut peer = PEER.lock().unwrap();
    if peer.as_ref().is_some_and(|(r, _)| *r == route) { peer.take(); }
}
pub(crate) fn permits(route: i32, packet: &[u8], incoming: bool) -> bool {
    if !open() || !PEER.lock().unwrap().as_ref().is_some_and(|(r, _)| *r == route) {
        return false;
    }
    // The common DKF1 link validates record size, magic, and transfer ID.
    match (incoming, packet.get(4)) {
        (true, Some(0 | 1 | 3 | 4 | 6)) | (false, Some(2 | 5 | 6 | 7)) => true,
        _ => false,
    }
}
pub(super) fn peer() -> Option<(i32,String)> { PEER.lock().unwrap().clone() }
