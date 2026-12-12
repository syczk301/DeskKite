#[cfg(all(test, feature = "flutter", any(target_os = "macos", windows)))]
mod preview_pause_ipc_test {
    use super::*;
    use hbb_common::futures::StreamExt;
    use parity_tokio_ipc::Endpoint;
    use std::time::Duration;

    #[derive(Clone)]
    struct LocalUi;

    impl InvokeUiCM for LocalUi {
        fn add_connection(&self, _: &Client) {}
        fn remove_connection(&self, _: i32, _: bool) {}
        fn new_message(&self, _: i32, _: String) {}
        fn change_theme(&self, _: String) {}
        fn change_language(&self) {}
        fn show_elevation(&self, _: bool) {}
        fn update_voice_call_state(&self, _: &Client) {}
        fn file_transfer_log(&self, _: &str, _: &str) {}
    }

    fn login(id: i32, peer: &str, authorized: bool) -> Data {
        Data::Login {
            id, peer_id: peer.into(), name: peer.into(), authorized, keyboard: true,
            avatar: String::new(), port_forward: String::new(), is_file_transfer: false,
            is_view_camera: false, is_terminal: false, clipboard: false, audio: false,
            file: false, file_transfer_enabled: false, restart: false, recording: false,
            block_input: false, privacy_mode: false, from_switch: false,
        }
    }

    async fn wait_status(id: i32, state: Option<bool>) {
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let json: Vec<serde_json::Value> = serde_json::from_str(&get_clients_state()).unwrap();
                if json.iter().any(|v| v["id"] == id && v["preview_input_paused"].as_bool() == state) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }).await.expect("CM did not publish the expected state");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn preview_pause_routes_only_to_authorized_selected_connection() {
        let suffix = uuid::Uuid::new_v4().simple().to_string();
        #[cfg(windows)]
        let path = format!(r"\\.\pipe\dk-pause-{suffix}");
        #[cfg(unix)]
        let dir = std::path::Path::new("/private/tmp").join(format!("dk-pause-{suffix}"));
        #[cfg(unix)]
        let path = {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
            dir.join("cm").to_str().unwrap().to_owned()
        };
        let mut incoming = Endpoint::new(path.clone()).incoming().unwrap();
        let mut peers = Vec::new();
        let mut tasks = Vec::new();
        for (id, name, authorized) in [(71001, "a", true), (71002, "b", true), (71003, "c", false)] {
            let (raw_peer, raw_cm) = tokio::join!(Endpoint::connect(&path), incoming.next());
            let mut peer = ipc::ConnectionTmpl::new(raw_peer.unwrap());
            let cm = ConnectionManager { ui_handler: LocalUi };
            tasks.push(tokio::spawn(IpcTaskRunner::ipc_task(Connection::new(raw_cm.unwrap().unwrap()), cm)));
            peer.send(&login(id, name, authorized)).await.unwrap();
            peer.send(&Data::PreviewInputStatus(Some(false))).await.unwrap();
            wait_status(id, Some(false)).await;
            peers.push(peer);
        }
        assert!(!preview_pause_input(71001, "b", true));
        assert!(!preview_pause_input(71003, "c", true));
        assert!(!preview_pause_input(71002, "b", false));
        for paused in [true, false] {
            assert!(preview_pause_input(71002, "b", paused));
            loop {
                match peers[1].next_timeout(2000).await.unwrap().unwrap() {
                    Data::PreviewPauseInput { paused: value, clicked_at } => {
                        assert_eq!(value, paused);
                        assert!(clicked_at > 0);
                        break;
                    }
                    #[cfg(windows)]
                    Data::ClipboardFile(_) => continue,
                    other => panic!("unexpected local message: {other:?}"),
                }
            }
            peers[1].send(&Data::PreviewInputStatus(Some(paused))).await.unwrap();
            wait_status(71002, Some(paused)).await;
            assert!(!preview_pause_input(71002, "b", paused));
            wait_status(71001, Some(false)).await;
        }
        peers[1].send(&Data::PreviewInputStatus(None)).await.unwrap();
        wait_status(71002, None).await;
        assert!(!preview_pause_input(71002, "b", true));
        for peer in &mut peers { peer.send(&Data::Close).await.unwrap(); }
        for task in tasks { tokio::time::timeout(Duration::from_secs(3), task).await.unwrap().unwrap(); }
        assert!(!preview_pause_input(71002, "b", false));
        drop(incoming);
        #[cfg(unix)]
        {
            if std::path::Path::new(&path).exists() { std::fs::remove_file(path).unwrap(); }
            std::fs::remove_dir(dir).unwrap();
        }
    }
}
