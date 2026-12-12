"""Apply Preview's session shutdown rules to the pinned terminal implementation."""
from pathlib import Path
import hashlib


def install(patch):
    root = Path(__file__).resolve().parent
    file = 'server/terminal_service.rs'
    original = (root.parent / '.tools/engine/src' / file).read_bytes()
    helpers = (root / 'terminal_cleanup.rs').read_bytes()
    label = b'\n// DeskKite Preview terminal cleanup\n'
    if label in original:
        # The extracted copy can also be reused after changes to the Rust helpers.
        before = original.split(label)[0]
        patch(file, original, before + label + helpers)
        return
    assert hashlib.sha256(original).hexdigest() == '232985f53c9f82edb7e42c171df97795e7edf1a87829a1b2baa31ab098bbd899'
    text = original.decode()

    def replace(old, new, count=1):
        nonlocal text
        assert text.count(old) == count, old
        text = text.replace(old, new)

    def section(start, stop, new):
        a = text.index(start)
        b = text.index(stop, a)
        replace(text[a:b], new)

    section('    let mut services = TERMINAL_SERVICES.lock().unwrap();\n    if let Some(service) = services.remove',
            '}\n\n/// List all active terminal services', '    preview_disconnect(service_id);\n')
    section('        // Drop the input channel', '        self.output_rx = None;', '''        // Never complete the user's unfinished line during teardown.
        self.input_tx = None;
''')
    section('        // 1. Windows (non-helper mode)', '\n    }\n}\n\nimpl Drop for TerminalSession', '''        // A blocked reader cannot be joined until the PTY is closed.
        if let Some(mut child) = self.child.take() {
            if !matches!(child.try_wait(), Ok(Some(_))) {
                let _ = child.kill();
                add_to_reaper(child);
            }
        }
        self.pty_pair = None;
        for worker in [self.reader_thread.take(), self.writer_thread.take()].into_iter().flatten() {
            let _ = worker.join();
        }''')

    for anchor in ['        let pty_size = PtySize {', '        // Generate unique pipe names for this terminal']:
        replace(anchor, '''        #[cfg(any(target_os = "macos", windows))]
        {
            session.exiting = crate::preview::terminal_host::cancellation(open.terminal_id)
                .context("Terminal consent ended")?;
        }

''' + anchor)
    # Establish the I/O handles before launching a child so an I/O setup error
    # cannot leave an unowned process. Windows opens the handles after spawn.
    section('        log::debug!("Spawning shell process...");', '        session.pid = child.process_id()', '''        #[cfg(test)]
        let cmd = preview_cleanup::command();
        #[cfg(target_os = "macos")]
        let writer = preview_writer(&pty_pair)?;
        if session.exiting.load(Ordering::Acquire) {
            return Err(anyhow!("Terminal consent ended"));
        }
        session.child = Some(pty_pair.slave.spawn_command(cmd).context("Failed to spawn command")?);
        #[cfg(not(target_os = "macos"))]
        let writer = pty_pair.master.take_writer().context("Failed to get writer")?;
        let reader = pty_pair.master.try_clone_reader().context("Failed to get reader")?;
        let child = session.child.as_ref().unwrap();
''')
    replace('        session.child = Some(child);\n', '')
    for start, writer in [('        // Spawn writer thread\n','writer'),('        // Spawn writer thread: reads from channel','input_pipe')]:
        section(start,'        let exiting = session.exiting.clone();',f'''        let stop = session.exiting.clone();
        let writer_thread = thread::spawn(move || preview_write({writer}, input_rx, stop));

''')
    section('                        if let Err(e) = input_tx.send(msg)', '                    } else {',
            '                        preview_enqueue(input_tx, msg)?;\n')
    section('                // Send outside the session lock;', '            }\n        }\n\n        Ok(None)',
            '                preview_enqueue(&input_tx, msg)?;\n')
    section('            let exit_code = if let Some(mut child) = session.child.take()', '            let mut closed = TerminalClosed::new();',
            '''            let exit_code = if session.child.is_some() { -1 } else { 0 };
            session.stop();

''')
    replace('                let mut should_send_closed = false;', '''                if session.exiting.load(Ordering::Acquire) {
                    closed_terminals.push(terminal_id);
                    continue;
                }
                let mut should_send_closed = false;''')
    section('                        // Take the child and add to zombie reaper','                    }\n                } else {\n                    // For persistent',
            '''                        if let Some(child) = session.child.as_mut() {
                            if let Ok(Some(status)) = child.try_wait() {
                                exit_code = status.exit_code() as i32;
                            }
                        }
                        session.stop();
''')
    patch(file, original, text.encode() + label + helpers)
