// The Unix writer in the pinned PTY dependency sends LF + EOF on drop. Use an
// owned duplicate so teardown is silent even with a partially edited line.
#[cfg(target_os = "macos")]
fn preview_writer(pair: &portable_pty::PtyPair) -> Result<std::fs::File> {
    use hbb_common::libc;
    use std::os::fd::BorrowedFd;
    let fd = pair
        .master
        .as_raw_fd()
        .context("Missing terminal descriptor")?;
    // SAFETY: the master owns this descriptor for the duration of the borrow.
    let owned = unsafe { BorrowedFd::borrow_raw(fd) }.try_clone_to_owned()?;
    // Duplicates share flags. The reader already retries WouldBlock and checks
    // cancellation. Do the same for partial writes when the peer stops reading.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags < 0 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(owned.into())
}

fn preview_write(mut writer: impl Write, input: Receiver<Vec<u8>>, stop: Arc<AtomicBool>) {
    use std::io::ErrorKind;
    while let Ok(data) = input.recv() {
        let mut bytes = data.as_slice();
        while !bytes.is_empty() {
            if stop.load(Ordering::Acquire) {
                return;
            }
            match writer.write(bytes) {
                Ok(0) => return,
                Ok(n) => bytes = &bytes[n..],
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(_) => return,
            }
        }
        if stop.load(Ordering::Acquire) || writer.flush().is_err() {
            return;
        }
    }
}

fn preview_enqueue(tx: &SyncSender<Vec<u8>>, msg: Vec<u8>) -> Result<()> {
    tx.try_send(msg)
        .map_err(|_| anyhow!("Terminal input unavailable"))
}

pub(super) fn preview_disconnect(id: &str) {
    // A connection can end before the generic service's first run callback.
    // Detach from the registry before waiting for any session's I/O.
    let service = TERMINAL_SERVICES.lock().unwrap().remove(id);
    if let Some(service) = service {
        let sessions = std::mem::take(&mut service.lock().unwrap().sessions);
        for session in sessions.into_values() {
            session.lock().unwrap().stop();
        }
    }
}

#[cfg(test)]
mod preview_cleanup {
    use super::*;

    #[test]
    fn silent_close_and_queue_pressure() {
        let (tx, rx) = mpsc::sync_channel(1);
        let mut session = TerminalSession::new(7, 24, 80);
        session.input_tx = Some(tx);
        session.stop();
        assert!(matches!(
            rx.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
        let (tx, rx) = mpsc::sync_channel(1);
        preview_enqueue(&tx, b"partial".to_vec()).unwrap();
        assert!(preview_enqueue(&tx, b"more".to_vec()).is_err());
        drop(tx);
        let mut sink = Vec::new();
        preview_write(&mut sink, rx, session.exiting.clone());
        assert!(sink.is_empty());
        session.stop();
    }

    #[test]
    fn cancellation_discards_partial_and_pending_input() {
        struct Short(Arc<AtomicBool>, Vec<u8>);
        impl Write for Short {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.1.push(bytes[0]);
                self.0.store(true, Ordering::Release);
                Ok(1)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let (tx, rx) = mpsc::sync_channel(2);
        let stop = Arc::new(AtomicBool::new(false));
        let mut sink = Short(stop.clone(), vec![]);
        tx.send(b"abc".to_vec()).unwrap();
        tx.send(b"next".to_vec()).unwrap();
        drop(tx);
        preview_write(&mut sink, rx, stop);
        assert_eq!(sink.1, b"a");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_writer_drop_does_not_submit_a_line() {
        let pair = portable_pty::native_pty_system()
            .openpty(PtySize::default())
            .unwrap();
        let before = pair.master.as_raw_fd().unwrap();
        drop(preview_writer(&pair).unwrap());
        // A canonical PTY echoes unsolicited LF back to the master.
        let mut reader = pair.master.try_clone_reader().unwrap();
        let err = reader.read(&mut [0; 32]).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::WouldBlock);
        assert_eq!(before, pair.master.as_raw_fd().unwrap());
    }

    // Only the unit test build uses this executable as the PTY child. It
    // accepts a fixed data marker and has no command interpreter.
    pub(super) fn command() -> CommandBuilder {
        let mut cmd = CommandBuilder::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "server::terminal_service::preview_cleanup::echo_child",
            "--nocapture",
        ]);
        cmd.env("DK_ECHO_CHILD", "1");
        cmd
    }
    #[test]
    fn echo_child() {
        if std::env::var("DK_ECHO_CHILD").as_deref() != Ok("1") {
            return;
        }
        thread::spawn(|| {
            thread::sleep(Duration::from_secs(15));
            std::process::exit(3)
        });
        println!("DK_READY");
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "fixture");
        println!("DK_RECEIVED");
        line.clear();
        std::io::stdin().read_line(&mut line).unwrap();
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn pty_ends_with_lease_or_disconnect() {
        use crate::preview::{terminal_host, PREVIEW_TEST_LOCK};
        let _guard = PREVIEW_TEST_LOCK.lock().unwrap();
        for end in 0..4 {
            let lease = terminal_host::fixture_live();
            let id = generate_service_id();
            let svc = get_or_create_service(id.clone(), false, false).unwrap();
            let mut proxy = TerminalServiceProxy::new(id.clone(), Some(false), None);
            let mut action = TerminalAction::new();
            action.set_open(OpenTerminal {
                terminal_id: 7,
                rows: 24,
                cols: 80,
                ..Default::default()
            });
            let opened = proxy.handle_action(&action).unwrap().unwrap();
            assert!(matches!(opened.union, Some(terminal_response::Union::Opened(o)) if o.success));
            let session = svc.lock().unwrap().sessions[&7].clone();
            let wait = |marker: &str| {
                let start = Instant::now();
                let mut text = String::new();
                while start.elapsed() < Duration::from_secs(8) {
                    for reply in proxy.read_outputs() {
                        if let Some(terminal_response::Union::Data(data)) = reply.union {
                            let bytes = if data.compressed {
                                compress::decompress(&data.data)
                            } else {
                                data.data.to_vec()
                            };
                            text.push_str(&String::from_utf8_lossy(&bytes));
                        }
                    }
                    if text.contains(marker) {
                        return;
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                panic!("Missing {marker} in {text:?}");
            };
            wait("DK_READY");
            let mut input = TerminalData::new();
            input.terminal_id = 7;
            input.data = b"fixture\r".to_vec().into();
            proxy.handle_data(Some(session.clone()), &input).unwrap();
            wait("DK_RECEIVED");
            input.data = b"unfinished".to_vec().into();
            proxy.handle_data(Some(session.clone()), &input).unwrap();
            if end == 3 {
                // The local window still runs but the link has gone silent.
                lease.heartbeat();
                let start = Instant::now();
                while lease.permitted() {
                    terminal_host::fixture_ui_tick();
                    assert!(start.elapsed() < Duration::from_secs(14));
                    thread::sleep(Duration::from_millis(100));
                }
                assert!(start.elapsed() >= Duration::from_millis(11900));
                lease.heartbeat();
                assert!(!lease.permitted());
            }
            let since = Instant::now();
            match end {
                0 => {
                    drop(lease);
                    proxy.read_outputs();
                }
                1 => {
                    terminal_host::revoke();
                    proxy.read_outputs();
                }
                3 => {
                    proxy.read_outputs();
                }
                _ => {
                    let mut close = CloseTerminal::new();
                    close.terminal_id = 7;
                    action.set_close(close);
                    proxy.handle_action(&action).unwrap();
                }
            }
            assert!(svc.lock().unwrap().sessions.is_empty());
            preview_disconnect(&id);
            preview_disconnect(&id);
            assert!(get_service(&id).is_none());
            let s = session.lock().unwrap();
            assert!(
                s.exiting.load(Ordering::Acquire) && s.input_tx.is_none() && s.output_rx.is_none()
            );
            assert!(s.child.is_none() && s.pty_pair.is_none());
            assert!(s.reader_thread.is_none() && s.writer_thread.is_none());
            let pid = s.pid;
            assert!(pid > 0);
            drop(s);
            while TERMINAL_TASKS
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.process_id() == Some(pid))
            {
                assert!(since.elapsed() < Duration::from_secs(3));
                thread::sleep(Duration::from_millis(25));
            }
            assert!(since.elapsed() < Duration::from_secs(3));
        }
    }
}
