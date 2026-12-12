// A same-LAN rendezvous can arrive over a VPN's synthetic signalling address.
// Only select a private address actually configured on an active Ethernet/Wi-Fi link.
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use default_net::interface::InterfaceType;

#[derive(Copy, Clone, PartialEq, Eq)]
pub(crate) struct Lan {
    pub addr: Ipv4Addr,
    prefix: u8,
    gateway: bool,
}

pub(crate) fn synthetic(addr: IpAddr) -> bool {
    matches!(addr, IpAddr::V4(v4) if u32::from(v4) >> 17 == u32::from(Ipv4Addr::new(198, 18, 0, 0)) >> 17)
}

impl Lan {
    pub fn contains(self, other: IpAddr) -> bool {
        let IpAddr::V4(other) = other else { return false };
        if !(1..=31).contains(&self.prefix) || !other.is_private() || other == self.addr {
            return false;
        }
        let mask = u32::MAX << (32 - self.prefix);
        let host = u32::from(other) & !mask;
        (self.prefix == 31 || (host != 0 && host != !mask))
            && (u32::from(other) & mask) == (u32::from(self.addr) & mask)
    }
}

fn networks() -> Vec<Lan> {
    let mut result = Vec::new();
    for iface in default_net::get_interfaces() {
        if !iface.is_up() || iface.is_loopback() || iface.is_point_to_point()
            || !matches!(iface.if_type, InterfaceType::Ethernet | InterfaceType::Wireless80211) {
            continue;
        }
        for ip in iface.ipv4 {
            if !ip.addr.is_private() || !(1..=31).contains(&ip.prefix_len) { continue; }
            let mut lan = Lan { addr: ip.addr, prefix: ip.prefix_len, gateway: false };
            lan.gateway = iface.gateway.as_ref().is_some_and(|gw| lan.contains(gw.ip_addr));
            result.push(lan);
        }
    }
    result
}

fn preferred(links: &[Lan]) -> Option<Lan> {
    let mut routed = links.iter().copied().filter(|lan| lan.gateway);
    match (routed.next(), routed.next()) {
        (Some(only), None) => Some(only),
        (None, None) if links.len() == 1 => Some(links[0]),
        _ => None,
    }
}

pub(crate) fn advertised() -> Option<Lan> {
    preferred(&networks())
}

pub(crate) fn tcp_source(signal: SocketAddr, peer: SocketAddr, same_lan: bool) -> SocketAddr {
    if same_lan && synthetic(signal.ip()) && matches!(peer.ip(), IpAddr::V4(ip) if ip.is_private()) {
        // A UDP connect asks the kernel for its route without sending a datagram.
        let source = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok().and_then(|socket| {
            socket.connect(peer).ok()?;
            Some(socket.local_addr().ok()?.ip())
        });
        if networks().iter().any(|lan| Some(IpAddr::V4(lan.addr)) == source && lan.contains(peer.ip())) {
            if let Some(ip) = source { return SocketAddr::new(ip, 0); }
        }
    }
    signal
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_and_scope() {
        let a = Lan {addr: Ipv4Addr::new(192,168,31,5), prefix: 24, gateway: true};
        let b = Lan {addr: Ipv4Addr::new(10,1,1,5), gateway: false, ..a};
        assert!(preferred(&[a,b]).is_some_and(|n| n == a));
        assert!(preferred(&[a,Lan {gateway:true,..b}]).is_none());
        assert!(preferred(&[Lan {gateway:false,..a},b]).is_none());
        assert!(preferred(&[]).is_none());
        assert!(a.contains("192.168.31.6".parse().unwrap()));
        for ip in ["192.168.31.0","192.168.31.255","192.168.31.5","192.168.30.1","::1"] {
            assert!(!a.contains(ip.parse().unwrap()));
        }
        assert!(synthetic("198.19.255.255".parse().unwrap()));
        assert!(!synthetic("198.20.0.1".parse().unwrap()));
    }
}
