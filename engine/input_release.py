from pathlib import Path


def install(patch):
    connection = 'server/connection.rs'
    desktop = b'#[cfg(not(any(target_os = "android", target_os = "ios")))]'
    module = Path(__file__).with_name('input_release.rs').read_bytes()
    patch(connection, b'enum MessageInput {', desktop + b'\nmod preview_input_release {\n' + module +
          b'\n}\n\nenum MessageInput {\n    ' + desktop + b'\n    ReleaseHeld,')
    patch(connection, b'MessageInput::Mouse(mouse_input) => {',
          b'MessageInput::ReleaseHeld => preview_input_release::release(dk_conn),\n'
          b'                    MessageInput::Mouse(mouse_input) => {')
    keys = b'''                        handle_key(&msg);
                        if press {
                            msg.down = false;
                            handle_key(&msg);
                        }'''
    patch(connection, keys, keys.replace(b'handle_key(&msg)', b'preview_input_release::key(dk_conn, &msg)'))
    patch(connection, b'        log::debug!("Input thread exited");',
          b'        preview_input_release::release(dk_conn);\n        log::debug!("Input thread exited");')
    for assign, change, instance in [
        (b'conn.keyboard = enabled;', b'!enabled', b'conn'),
        (b'self.disable_keyboard = q == BoolOption::Yes;', b'q == BoolOption::Yes', b'self'),
    ]:
        patch(connection, assign, desktop + b'\n                if ' + change + b' && ' + instance +
              b'.peer_keyboard_enabled() {\n                    let _ = ' + instance +
              b'.tx_input.send(MessageInput::ReleaseHeld);\n                }\n                ' + assign)
