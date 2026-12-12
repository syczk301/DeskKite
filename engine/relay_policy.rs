// Account and rendezvous traffic stays on the existing endpoint. Only relay
// selection uses this module. Never persist a change to a user's preferences.
use std::net::{IpAddr, Ipv4Addr};
use url::{Host, Url};

const SIGNAL: Ipv4Addr = Ipv4Addr::new(121, 40, 53, 169);
pub(crate) const SHANGHAI: &str = "47.117.173.200:21117";

fn hangzhou(value: &str) -> bool {
    let value = value.trim();
    let matches_ip = |ip: IpAddr| match ip {
        IpAddr::V4(v4) => v4 == SIGNAL,
        IpAddr::V6(v6) => v6.to_ipv4_mapped() == Some(SIGNAL),
    };
    if let Ok(ip) = value.parse() {
        return matches_ip(ip);
    }
    let url = if value.contains("://") {
        Url::parse(value)
    } else {
        Url::parse(&format!("http://{value}"))
    };
    match url.as_ref().ok().and_then(Url::host) {
        Some(Host::Ipv4(ip)) => ip == SIGNAL,
        Some(Host::Ipv6(ip)) => matches_ip(IpAddr::V6(ip)),
        // The engine's v6-only adapter also accepts addresses in this form.
        Some(Host::Domain(host)) => host.trim_end_matches('.').eq_ignore_ascii_case("121.40.53.169.nip.io"),
        _ => false,
    }
}

// Before requesting a fresh UUID, both sides may substitute the split deployment
// for a stale single-host configuration. Keep unrelated self-hosted endpoints.
pub(crate) fn offer(local: String, advertised: String, signal: &str) -> String {
    let preferred = if local.trim().is_empty() { advertised } else { local };
    if hangzhou(&preferred) || (preferred.trim().is_empty() && hangzhou(signal)) {
        SHANGHAI.to_owned()
    } else if preferred.trim().is_empty() {
        crate::increase_port(signal, 1)
    } else {
        preferred
    }
}

// Desktop and mobile allow 35 seconds to reach the next connection stage.
// Two silent replies at the upstream 18 s timeout would exhaust that window
// before the last fresh UUID. Leave the final attempt and private deployments
// on their original timing. This only bounds the wait after sending a request.
pub(crate) fn early_reply_ms(signal: &str, relay: &str, attempt: usize) -> Option<u64> {
    if relay != SHANGHAI || !hangzhou(signal) {
        return None;
    }
    match attempt {
        1 => Some(4_000),
        2 => Some(6_000),
        _ => None,
    }
}

// A UUID already paired by a different relay must never be replayed on Shanghai.
// Reject forbidden destinations before opening either end of a relay stream.
pub(crate) fn allowed(target: &str) -> bool {
    !target.trim().is_empty() && !hangzhou(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_early_split_relay_replies_have_a_shorter_deadline() {
        let hz = "121.40.53.169:21116";
        assert_eq!(early_reply_ms(hz, SHANGHAI, 1), Some(4_000));
        assert_eq!(early_reply_ms(hz, SHANGHAI, 2), Some(6_000));
        assert_eq!(early_reply_ms(hz, SHANGHAI, 3), None);
        assert_eq!(early_reply_ms(hz, "relay.example:21117", 1), None);
        assert_eq!(early_reply_ms("private.example:21116", SHANGHAI, 1), None);
    }

    #[test]
    fn default_and_stale_configurations_choose_shanghai() {
        for signal in ["121.40.53.169", "121.40.53.169:21116"] {
            for local in ["", "121.40.53.169", "121.40.53.169:21117"] {
                for advertised in ["", "121.40.53.169:21117", SHANGHAI] {
                    assert_eq!(offer(local.into(), advertised.into(), signal), SHANGHAI);
                }
            }
        }
        assert!(allowed(SHANGHAI));
    }

    #[test]
    fn rejects_the_signal_host_for_an_existing_pair() {
        for target in ["", " ", "121.40.53.169", " 121.40.53.169:21117 ",
                       "121.40.53.169:21119", "121.40.53.169.:21117",
                       "ws://121.40.53.169:21119/ws/relay", "wss://121.40.53.169/ws/relay",
                       "::ffff:121.40.53.169", "[::ffff:7928:35a9]:21117", "121.40.53.169.nip.io:21117"] {
            assert!(!allowed(target), "{target}");
        }
    }

    #[test]
    fn unrelated_self_hosted_endpoints_are_not_migrated() {
        for custom in ["relay.example:21117", "127.0.0.1:21117", "wss://relay.example/relay",
                       "[::1]:21117", "121.40.53.169.example:21117"] {
            assert!(allowed(custom));
            assert_eq!(offer(custom.into(), SHANGHAI.into(), "121.40.53.169"), custom);
            assert_eq!(offer(String::new(), custom.into(), "121.40.53.169"), custom);
        }
        assert_eq!(offer(String::new(), String::new(), "127.0.0.1:21116"), "127.0.0.1:21117");
    }
}
