"""Install the split-deployment routing policy in both desktop and mobile engines."""
from pathlib import Path


def install(patch):
    module = Path(__file__).with_suffix(".rs").read_bytes()
    patch("lib.rs", b"mod client;", b"pub(crate) mod preview_relay {\n" + module + b"\n}\nmod client;")
    patch("rendezvous_mediator.rs", b'''        let mut relay_server = Config::get_option("relay-server");
        if relay_server.is_empty() {
            relay_server = provided_by_rendezvous_server;
        }
        if relay_server.is_empty() {
            relay_server = crate::increase_port(&self.host, 1);
        }
        relay_server''', b'''        crate::preview_relay::offer(
            Config::get_option("relay-server"), provided_by_rendezvous_server, &self.host,
        )''')
    # Preserve the host's existing UUID and recently advertised relay checks.
    anchor = b"        if !is_reported_relay(&rr.relay_server, now)"
    patch("rendezvous_mediator.rs", anchor, b'''        if !crate::preview_relay::allowed(&rr.relay_server) {
            bail!("Invalid relay destination for Preview");
        }
''' + anchor)
    patch("client.rs", b"                            relay_server = ph.relay_server;",
          b'''                            relay_server = crate::preview_relay::offer(
                                String::new(), ph.relay_server, &rendezvous_server,
                            );''')
    # The peer may already have a UUID for a different relay. Keep racing the
    # direct transports; only the relay future should fail for that response.
    for file, prefix in [("client.rs", b""), ("server.rs", b"crate::")]:
        anchor = b"    let relay_server = " + prefix + b"check_port(relay_server, RELAY_PORT);"
        if file == "client.rs":
            anchor = b"    " + anchor
        indent = anchor.split(b"let ")[0]
        patch(file, anchor, indent + b"if !crate::preview_relay::allowed(&relay_server) {\n"
              + indent + b'    bail!("Failed to connect to relay server: invalid Preview destination");\n'
              + indent + b"}\n" + anchor)
    # Protect retries after a WebRTC handshake loss, before requesting a new UUID.
    anchor = b"        let mut succeed = false;\n        let mut uuid = \"\".to_owned();"
    patch("client.rs", anchor, b'''        let relay_server = crate::preview_relay::offer(
            String::new(), relay_server, rendezvous_server,
        );
''' + anchor)
    # A key-exchange frame can precede the relay response. Use one deadline
    # across both reads so that the extra frame cannot restart the timer.
    patch("client.rs", b"""            if let Some(msg_in) =
                crate::get_next_nonkeyexchange_msg(&mut socket, Some(CONNECT_TIMEOUT)).await
            {""", b"""            let response = crate::get_next_nonkeyexchange_msg(&mut socket, Some(CONNECT_TIMEOUT));
            let reply = match crate::preview_relay::early_reply_ms(rendezvous_server, &relay_server, i) {
                Some(ms) => tokio::time::timeout(Duration::from_millis(ms), response)
                    .await.ok().flatten(),
                None => response.await,
            };
            if let Some(msg_in) = reply {""")
    anchor = b'        let unknown = request("other-host.example:21117", uuid);'
    patch("rendezvous_mediator.rs", anchor, b'''        let stale = request("121.40.53.169:21117", uuid);
        super::remember_reported_relay(&stale.relay_server, now);
        assert!(mediator.check_relay_request(&stale, now).is_err());
''' + anchor)
