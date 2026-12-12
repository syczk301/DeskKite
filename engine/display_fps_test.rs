
    #[tokio::test]
    async fn preview_fps_after_switch_only_uses_displays_with_work() {
        let (mut remote, mut peer, mut far) = remote_and_peer().await;
        *remote.handler.lc.read().unwrap().custom_fps.lock().unwrap() = Some(160);
        for (display, speed) in [(0, 29), (1, 220)] {
            let (video_sender, _receiver) = std::sync::mpsc::channel();
            remote.video_threads.insert(display, VideoThread {
                video_sender,
                video_queue: Arc::new(RwLock::new(ArrayQueue::new(client::VIDEO_QUEUE_SIZE))),
                decode_fps: Arc::new(RwLock::new(Some(speed))),
                frame_count: Default::default(),
                diagnostics: Default::default(),
                discard_queue: Default::default(),
                fps_control: Default::default(),
            });
        }
        // Both displays are delivering images; respect the slower decoder.
        remote.fps_control(true, HashMap::from([(0, 29), (1, 30)]), &mut peer).await;
        let bytes = timeout(1000, far.next()).await.unwrap().unwrap().unwrap();
        assert_eq!(Message::parse_from_bytes(&bytes).unwrap().misc().option().custom_fps, 26);
        // Only the second display is now receiving images. Preserve the normal
        // recovery interval, then publish its capacity without the idle display.
        for _ in 0..4 {
            remote.fps_control(true, HashMap::from([(1, 26)]), &mut peer).await;
        }
        assert_eq!(remote.last_auto_fps, Some(160));
        let bytes = timeout(1000, far.next()).await.unwrap().unwrap().unwrap();
        assert_eq!(Message::parse_from_bytes(&bytes).unwrap().misc().option().custom_fps, 160);

        let queued = remote.video_threads[&0].video_queue.clone();
        for _ in 0..2 {
            queued.read().unwrap().push(client::ReceivedVideoFrame {
                frame: Default::default(), received: std::time::Instant::now(),
            }).ok().unwrap();
        }
        remote.fps_control(true, HashMap::from([(1, 160)]), &mut peer).await;
        let bytes = timeout(1000, far.next()).await.unwrap().unwrap().unwrap();
        assert_eq!(Message::parse_from_bytes(&bytes).unwrap().misc().option().custom_fps, 26);
        while queued.read().unwrap().pop().is_some() {}
        *remote.video_threads[&0].decode_fps.write().unwrap() = None;
        for _ in 0..4 {
            remote.fps_control(true, HashMap::from([(1, 100)]), &mut peer).await;
        }
        assert_eq!(remote.last_auto_fps, Some(160));
    }
