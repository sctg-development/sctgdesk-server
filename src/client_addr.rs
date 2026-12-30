//! The address of a client that connects to a WebSocket port through a reverse proxy.
//!
//! Behind a proxy every connection comes from the proxy, which gives the address of the client in a header. Anybody can
//! send such a header, and `hbbs` uses the address as one of the proofs that a device is itself (`handle_register_pk`):
//! a header is therefore only read when it comes from a proxy the administrator named in `TRUSTED_PROXIES`.
//!
//! Nothing is trusted by default, not even the loopback address: a proxy that forwards the bytes without reading them
//! (HAProxy in `mode tcp`) also forwards a header written by the client.

use hbb_common::log;
use ipnetwork::IpNetwork;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Once, OnceLock};
use tokio_tungstenite::tungstenite::http::HeaderMap;

/// The address of the client of a WebSocket connection accepted from `peer`.
///
/// It is `peer` itself, unless `peer` is a trusted proxy that names the client in `X-Real-IP` or `X-Forwarded-For`.
/// The port of the client is then unknown, and the one of the proxy is kept: with 0, two clients behind the same address
/// would share an entry of `tcp_punch` and get each other's answers.
pub fn client_addr(peer: SocketAddr, headers: &HeaderMap) -> SocketAddr {
    let trusted = trusted_proxies();
    if !is_trusted(peer.ip(), trusted)
        && (headers.contains_key("X-Real-IP") || headers.contains_key("X-Forwarded-For"))
    {
        // once: a client could otherwise fill the log
        static WARNED: Once = Once::new();
        WARNED.call_once(|| {
            log::warn!(
                "{} sent the address of a client in a header, which is ignored. If it is your reverse proxy, add it \
                 to TRUSTED_PROXIES (see docs/deployment.md). This is only said once.",
                peer.ip()
            )
        });
    }
    resolve(peer, headers, trusted)
}

/// `TRUSTED_PROXIES`, read once.
fn trusted_proxies() -> &'static [IpNetwork] {
    static TRUSTED: OnceLock<Vec<IpNetwork>> = OnceLock::new();
    TRUSTED.get_or_init(|| {
        // `init_args` of hbbs replaces the `_` of the names it reads in the .env file
        let value = std::env::var("TRUSTED_PROXIES")
            .or_else(|_| std::env::var("TRUSTED-PROXIES"))
            .unwrap_or_default();
        parse_networks(&value)
    })
}

/// Reads a list such as `127.0.0.1, 10.0.0.0/8, ::1`. A wrong entry is reported and left out: it must not make the
/// list wider than what was meant.
fn parse_networks(value: &str) -> Vec<IpNetwork> {
    value
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .filter_map(|entry| {
            entry
                .parse()
                .map_err(|e| log::error!("TRUSTED_PROXIES: {entry:?} is ignored: {e}"))
                .ok()
        })
        .collect()
}

fn is_trusted(ip: IpAddr, trusted: &[IpNetwork]) -> bool {
    // a socket that listens on IPv6 sees an IPv4 peer as ::ffff:127.0.0.1
    let ip = ip.to_canonical();
    trusted.iter().any(|network| network.contains(ip))
}

/// An address as proxies write it: `192.0.2.1`, `2001:db8::1`, or with a port (`192.0.2.1:4711`, `[2001:db8::1]:4711`).
fn parse_ip(text: &str) -> Option<IpAddr> {
    let text = text.trim();
    text.parse::<IpAddr>()
        .ok()
        .or_else(|| text.parse::<SocketAddr>().ok().map(|a| a.ip()))
        .map(|ip| ip.to_canonical())
}

/// The client according to `X-Forwarded-For`: the last address that is not a trusted proxy.
///
/// Each proxy adds at the end the address it was called from, so what the client wrote itself is on the left. HAProxy
/// adds a second header line instead of completing the first: the lines are read as one list.
fn forwarded_for(headers: &HeaderMap, trusted: &[IpNetwork]) -> Option<IpAddr> {
    let lines: Vec<&str> = headers
        .get_all("X-Forwarded-For")
        .iter()
        .map(|line| line.to_str())
        .collect::<Result<_, _>>()
        .ok()?;
    let mut client = None;
    for entry in lines.iter().rev().flat_map(|line| line.rsplit(',')) {
        // an entry that is not an address ends the part that can be believed
        let Some(ip) = parse_ip(entry) else { break };
        client = Some(ip);
        if !is_trusted(ip, trusted) {
            break;
        }
    }
    client
}

/// See [`client_addr`]; `trusted` is a parameter for the tests.
fn resolve(peer: SocketAddr, headers: &HeaderMap, trusted: &[IpNetwork]) -> SocketAddr {
    if !is_trusted(peer.ip(), trusted) {
        return peer;
    }
    let real_ip = headers
        .get_all("X-Real-IP")
        .iter()
        .next_back()
        .and_then(|value| parse_ip(value.to_str().ok()?));
    let client = match (real_ip, forwarded_for(headers, trusted)) {
        (Some(a), Some(b)) if a == b => Some(a),
        // one of them only names a proxy
        (Some(a), Some(b)) if is_trusted(a, trusted) => Some(b),
        (Some(a), Some(b)) if is_trusted(b, trusted) => Some(a),
        // Most proxies set one of the two and forward the other as the client wrote it. Which one is unknown here, so
        // neither is believed.
        (Some(_), Some(_)) => None,
        (a, b) => a.or(b),
    };
    client.map_or(peer, |ip| SocketAddr::new(ip, peer.port()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The address found for a connection from `peer` with these headers, when 127.0.0.1 and 10.0.0.0/8 are trusted.
    fn found(peer: &str, headers: &[(&'static str, &str)]) -> String {
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            map.append(*name, value.parse().unwrap());
        }
        let trusted = parse_networks("127.0.0.1, 10.0.0.0/8");
        resolve(peer.parse().unwrap(), &map, &trusted).to_string()
    }

    const PROXY: &str = "127.0.0.1:5000";

    #[test]
    fn a_header_from_an_unknown_address_is_ignored() {
        for header in ["X-Real-IP", "X-Forwarded-For"] {
            assert_eq!(
                found("198.51.100.9:5000", &[(header, "192.0.2.1")]),
                "198.51.100.9:5000"
            );
        }
    }

    #[test]
    fn nothing_is_trusted_without_a_list() {
        let mut headers = HeaderMap::new();
        headers.insert("X-Real-IP", "192.0.2.1".parse().unwrap());
        let peer = PROXY.parse().unwrap();
        assert_eq!(resolve(peer, &headers, &parse_networks("")), peer);
    }

    #[test]
    fn a_trusted_proxy_names_the_client() {
        for header in ["X-Real-IP", "X-Forwarded-For"] {
            assert_eq!(found(PROXY, &[(header, "192.0.2.1")]), "192.0.2.1:5000");
            assert_eq!(
                found(PROXY, &[(header, "192.0.2.1:4711")]),
                "192.0.2.1:5000"
            );
            assert_eq!(
                found(PROXY, &[(header, "2001:db8::1")]),
                "[2001:db8::1]:5000"
            );
            assert_eq!(found(PROXY, &[(header, "not an address")]), PROXY);
        }
        assert_eq!(
            found("[::ffff:127.0.0.1]:5000", &[("X-Real-IP", "192.0.2.1")]),
            "192.0.2.1:5000"
        );
        assert_eq!(found(PROXY, &[]), PROXY);
    }

    #[test]
    fn what_the_client_wrote_in_x_forwarded_for_is_not_believed() {
        // completed by the proxy, on the same line or on another one
        let one = [("X-Forwarded-For", "203.0.113.7, 192.0.2.1")];
        let two = [
            ("X-Forwarded-For", "203.0.113.7"),
            ("X-Forwarded-For", "192.0.2.1"),
        ];
        assert_eq!(found(PROXY, &one), "192.0.2.1:5000");
        assert_eq!(found(PROXY, &two), "192.0.2.1:5000");
        // two proxies in a row
        let chain = [("X-Forwarded-For", "203.0.113.7, 192.0.2.1, 10.0.0.3")];
        assert_eq!(found(PROXY, &chain), "192.0.2.1:5000");
    }

    #[test]
    fn headers_that_disagree_are_ignored() {
        let forged = [
            ("X-Real-IP", "203.0.113.7"),
            ("X-Forwarded-For", "192.0.2.1"),
        ];
        assert_eq!(found(PROXY, &forged), PROXY);
        let same = [("X-Real-IP", "192.0.2.1"), ("X-Forwarded-For", "192.0.2.1")];
        assert_eq!(found(PROXY, &same), "192.0.2.1:5000");
        // the inner proxy only knows the outer one
        let inner = [
            ("X-Real-IP", "10.0.0.3"),
            ("X-Forwarded-For", "192.0.2.1, 10.0.0.3"),
        ];
        assert_eq!(found(PROXY, &inner), "192.0.2.1:5000");
    }

    #[test]
    fn a_wrong_entry_does_not_widen_the_list() {
        assert_eq!(parse_networks("nope, 10.0.0.0/99, ::1").len(), 1);
    }
}
