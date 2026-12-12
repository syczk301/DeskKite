"""Keep the advertised LAN address and the temporary authenticated listener together."""
import hashlib
from pathlib import Path


def mac_probe_symbol():
    """Identify both interface selection and its rendezvous integration in a packaged engine."""
    here = Path(__file__)
    digest = hashlib.sha256(here.read_bytes() + b"\0" + here.with_suffix(".rs").read_bytes())
    return "dk_preview_lan_" + digest.hexdigest()



def install(patch):
    module = Path(__file__).with_name("lan_route.rs").read_bytes()
    patch("lib.rs", b"mod preview;", b"mod preview;\npub(crate) mod preview_lan {\n" + module + b"\n}")
    old = b"    log::info!(\"Server listening on: {}\", &listener.local_addr()?);"
    patch("server.rs", old, b"""    accept_preview_listener(server, listener, secure, meta, slot, None).await
}

pub(crate) async fn accept_preview_listener(
    server: ServerPtr, listener: hbb_common::tokio::net::TcpListener, secure: bool,
    meta: ConnectionMeta, slot: crate::rendezvous_mediator::PunchSlot,
    lan: Option<crate::preview_lan::Lan>,
) -> ResultType<()> {\n""" + old)
    old = b"    if let Ok((stream, addr)) = timeout(CONNECT_TIMEOUT, listener.accept()).await? {"
    patch("server.rs", old, b"""    let accepted = async {
        loop {
            let (stream, addr) = listener.accept().await?;
            if lan.map_or(true, |net| net.contains(addr.ip())) {
                return std::io::Result::Ok((stream, addr));
            }
        }
    };
    if let Ok((stream, addr)) = timeout(CONNECT_TIMEOUT, accepted).await? {""")
    anchor = b"""        let local_addr = socket.local_addr();
        // we saw invalid local_addr while using proxy"""
    patch("rendezvous_mediator.rs", anchor, b"""        let signal_addr = socket.local_addr();
        let lan_listener = if crate::preview_lan::synthetic(signal_addr.ip()) {
            if let Some(net) = crate::preview_lan::advertised() {
                hbb_common::tcp::new_listener(SocketAddr::new(net.addr.into(), 0), false)
                    .await.ok().map(|listener| (net, listener))
            } else { None }
        } else { None };
        let local_addr = match &lan_listener {
            Some((_, listener)) => listener.local_addr()?,
            None => signal_addr,
        };
        // we saw invalid local_addr while using proxy""")
    anchor = b"""        socket.send_raw(bytes).await?;
        crate::accept_connection(server.clone(), socket, peer_addr, true, meta, slot).await;"""
    patch("rendezvous_mediator.rs", anchor, b"""        socket.send_raw(bytes).await?;
        if let Some((net, listener)) = lan_listener {
            drop(socket);
            // The address is already advertised. The client owns any relay retry from here.
            if let Err(err) = crate::server::accept_preview_listener(
                server, listener, true, meta, slot, Some(net),
            ).await {
                log::warn!("Failed to accept LAN connection from {}: {}", peer_addr, err);
            }
            return Ok(());
        }
        crate::accept_connection(server.clone(), socket, peer_addr, true, meta, slot).await;""")
    anchor = b"        // Guard the offerer for the whole of connect():"
    patch("client.rs", anchor, b"""        let tcp_local_addr = if allow_tcp_punch && !interface.is_force_relay() && !Config::is_proxy() && !signed_id_pk.is_empty() {
            crate::preview_lan::tcp_source(local_addr, peer, is_local)
        } else { local_addr };
""" + anchor)
    patch("client.rs", b"let fut = connect_tcp_local(peer, Some(local_addr), connect_timeout);",
          b"let fut = connect_tcp_local(peer, Some(tcp_local_addr), connect_timeout);")


if __name__ == "__main__":
    print(mac_probe_symbol())
