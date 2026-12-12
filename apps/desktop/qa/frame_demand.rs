// Exercise the same bounded two-call ABI as the desktop engine. The input
// sequence is deterministic so that every picture presented can be checked.
use super::{Bridge, FrameDemand};
use std::{cell::RefCell, ptr};

#[derive(Default)]
struct Feed {
    latest: Option<(u32, u32, u8)>,
    pixels: Vec<u8>,
    peeks: usize,
    copies: usize,
    copied_bytes: u64,
}

thread_local! {
    static FEED: RefCell<Feed> = RefCell::new(Feed::default());
}

fn publish(w: u32, h: u32, sequence: u8) {
    FEED.with_borrow_mut(|feed| {
        feed.pixels.resize(w as usize * h as usize * 4, 0);
        feed.pixels[0] = sequence;
        *feed.pixels.last_mut().unwrap() = sequence;
        feed.latest = Some((w, h, sequence));
    });
}

unsafe extern "C" fn pixels(dst: *mut u8, capacity: usize, meta: *mut u32) -> usize {
    FEED.with_borrow_mut(|feed| {
        if dst.is_null() { feed.peeks += 1; }
        let Some((w, h, _)) = feed.latest else { return 0 };
        let n = feed.pixels.len();
        if capacity >= n && !dst.is_null() {
            unsafe {
                ptr::copy_nonoverlapping(feed.pixels.as_ptr(), dst, n);
                ptr::copy_nonoverlapping([w, h, 1].as_ptr(), meta, 3);
            }
            feed.copies += 1;
            feed.copied_bytes += n as u64;
            feed.latest = None;
        }
        n
    })
}
unsafe extern "C" fn send(_: *const u8, _: usize) -> i32 { -1 }
unsafe extern "C" fn read(_: u8, _: *mut u8, _: usize) -> usize { 0 }

fn fixture() -> Bridge {
    FEED.with_borrow_mut(|feed| *feed = Feed::default());
    Bridge { pixels, write: send, read,
        #[cfg(all(windows, feature="windows-bgra"))] packed: None,
        #[cfg(all(windows, feature="windows-bgra"))] textures: None,
        #[cfg(all(target_os="macos", feature="metal-video"))]
        surface: None,
        #[cfg(all(target_os="macos", feature="metal-video"))]
        enable_surface: None,
    }
}

#[test]
fn copies_only_the_latest_4k_picture_for_each_draw() {
    let bridge = fixture();
    let mut demand = FrameDemand::default();
    let mut draws = 0;
    let mut requests = 0;
    for seq in 1u32..=160 {
        publish(3840, 2160, seq as u8);
        requests += u32::from(demand.request(&bridge));
        if seq * 60 / 160 > draws {
            let (meta, bytes) = demand.for_draw(&bridge).unwrap();
            assert_eq!(meta, [3840, 2160, 1]);
            assert_eq!((bytes[0], bytes[bytes.len()-1]), (seq as u8, seq as u8));
            draws += 1;
        }
    }
    assert_eq!((requests, draws), (60, 60));
    FEED.with_borrow(|f| assert_eq!((f.copies, f.copied_bytes), (60, 1_990_656_000)));
    let bridge = fixture();
    for seq in 1..=160 {
        publish(3840, 2160, seq);
        assert_eq!(bridge.picture().unwrap().1[0], seq);
    }
    FEED.with_borrow(|f| assert_eq!((f.copies, f.copied_bytes), (160, 5_308_416_000)));
}

#[test]
fn redraw_rechecks_the_latest_size_and_recovers_after_an_empty_slot() {
    let b = fixture();
    let mut demand = FrameDemand::default();
    assert!(!demand.request(&b));
    publish(3, 2, 4);
    assert!(demand.request(&b));
    let peeks = FEED.with_borrow(|f| f.peeks);
    for _ in 0..16 { assert!(!demand.request(&b)); }
    FEED.with_borrow(|f| assert_eq!((f.peeks, f.copies), (peeks, 0)));
    publish(64, 96, 9);
    let (meta, bytes) = demand.for_draw(&b).unwrap();
    assert_eq!((meta, bytes.len(), bytes[0]), ([64, 96, 1], 64 * 96 * 4, 9));
    assert!(demand.for_draw(&b).is_none());
    publish(32, 32, 20);
    assert!(demand.request(&b));
    FEED.with_borrow_mut(|f| f.latest = None);
    assert!(demand.for_draw(&b).is_none());
    publish(1, 2, 21);
    assert!(demand.request(&b));
    assert_eq!(demand.for_draw(&b).unwrap().1[0], 21);
}

#[test]
fn high_rate_follow_up_coalesces_with_poll_and_stops_on_an_empty_refresh() {
    let b = fixture();
    let mut demand = FrameDemand::default();
    assert!(!demand.schedule_after_texture(60));
    assert!(!demand.take_request());
    assert!(demand.schedule_after_texture(160));
    assert!(!demand.schedule_after_texture(160));
    publish(2, 2, 1);
    assert!(demand.request(&b));
    assert_eq!(demand.for_draw(&b).unwrap().1[0], 1);
    assert!(!demand.take_request());
    assert!(demand.schedule_after_texture(120));
    assert!(demand.for_draw(&b).is_none());
    assert!(!demand.take_request());
    publish(2, 2, 2);
    assert!(demand.request(&b));
    assert_eq!(demand.for_draw(&b).unwrap().1[0], 2);
}

#[test]
fn deferred_draw_slows_polls_and_immediately_restores_fast_interval() {
    use std::time::{Duration, Instant};
    let start = Instant::now();
    let mut demand = FrameDemand::default();
    assert_eq!(demand.poll_interval_ms(start), 2);
    demand.pending_since = Some(start);
    assert_eq!(demand.poll_interval_ms(start + Duration::from_millis(119)), 2);
    let late = start + Duration::from_secs(10);
    assert_eq!(demand.poll_interval_ms(late), 32);
    assert!(demand.take_request());
    assert_eq!(demand.poll_interval_ms(late), 2);
    assert!(!demand.take_request());
}

#[cfg(target_os = "macos")]
#[test]
fn static_video_slows_polling_until_the_next_decoded_picture() {
    use std::time::Duration;
    let bridge = fixture();
    let mut demand = FrameDemand::default();
    publish(2, 2, 1);
    assert!(demand.request(&bridge));
    assert_eq!(demand.for_draw(&bridge).unwrap().1[0], 1);
    assert!(!demand.request(&bridge));
    let start = demand.empty_since.unwrap();
    assert!(!demand.request(&bridge));
    assert_eq!(demand.empty_since, Some(start));
    assert_eq!(demand.poll_interval_ms(start + Duration::from_millis(249)), 2);
    assert_eq!(demand.poll_interval_ms(start + Duration::from_millis(250)), 12);
    publish(2, 2, 2);
    assert!(demand.request(&bridge));
    let queued = demand.pending_since.unwrap();
    assert_eq!(demand.poll_interval_ms(queued), 2);
    assert_eq!(demand.poll_interval_ms(queued + Duration::from_millis(120)), 32);
    assert_eq!(demand.for_draw(&bridge).unwrap().1[0], 2);
    assert_eq!(demand.poll_interval_ms(queued + Duration::from_secs(1)), 2);
}
