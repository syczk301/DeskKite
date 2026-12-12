"""Exclude idle monitor estimates from frame-rate feedback after switching screens."""
def install(patch, root):
    path = "client/io_loop.rs"
    patch(path, b"""        let max_queue_len = self
            .video_threads
            .iter()
            .map(|v| v.1.video_queue.read().unwrap().len())
            .max()
            .unwrap_or_default();
        let min_decode_fps = self
            .video_threads
            .iter()
            .filter(|v| v.1.fps_control.inactive_counter < inactive_threshold)
            .map(|v| *v.1.decode_fps.read().unwrap())
            .min()
            .flatten();
""", b"""        // A display's decoder thread survives a switch. Allow one quiet sample,
        // then ignore its old estimate unless there is still video to process.
        let displays: Vec<_> = self.video_threads.iter().filter_map(|(&id, thread)| {
            let quiet = thread.fps_control.inactive_counter;
            (quiet < inactive_threshold &&
                (quiet <= 1 || !thread.video_queue.read().unwrap().is_empty())).then_some(id)
        }).collect();
        let max_queue_len = displays.iter()
            .map(|id| self.video_threads[id].video_queue.read().unwrap().len())
            .max()
            .unwrap_or_default();
        let min_decode_fps = displays.iter()
            .map(|id| *self.video_threads[id].decode_fps.read().unwrap())
            .min()
            .flatten();
""")
    patch(path, b"""        let last_auto_fps = self.last_auto_fps;
        let displays = self.video_threads.keys().cloned().collect::<Vec<_>>();
        let mut fps_trending =""", b"""        let last_auto_fps = self.last_auto_fps;
        let mut fps_trending =""")
    patch(path, b"""            let last_auto_fps = last_auto_fps.clone().unwrap_or(custom_fps as _);
            if ctl.inactive_counter > inactive_threshold {
                return None;
            }
            if len > 1 && last_auto_fps""", b"""            let last_auto_fps = last_auto_fps.clone().unwrap_or(custom_fps as _);
            if len > 1 && last_auto_fps""")
    anchor = b"    /// A round's `Remote` over a loopback pair"
    patch(path, anchor, (root / "engine/display_fps_test.rs").read_bytes() + b"\n" + anchor)
