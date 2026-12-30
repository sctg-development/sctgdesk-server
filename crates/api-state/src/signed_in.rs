//! The addresses from which a signed-in user reached the server lately.
//!
//! The clients ask `hbbs` which devices are online with a message that carries no token. The address is the only link
//! between that question and a login: with `--online-logged-in-only`, `hbbs` looks it up here.
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv6Addr},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

/// How long an address counts after its last authenticated request. A client that stays open sends none for hours.
const KEEP: Duration = Duration::from_secs(24 * 3600);
/// Only signed-in users add addresses. The bound is there for a user that sends made-up ones in X-Real-IP.
const MAX_ADDRESSES: usize = 10_000;

/// What identifies the network of a client: its IPv4 address, or the /64 of its IPv6 address, inside which a device
/// changes its address on its own. None for the loopback: behind a proxy that does not pass the address of the client
/// it would stand for everybody.
pub fn network_of(ip: IpAddr) -> Option<IpAddr> {
    let ip = ip.to_canonical();
    if ip.is_loopback() || ip.is_unspecified() {
        return None;
    }
    Some(match ip {
        IpAddr::V4(_) => ip,
        IpAddr::V6(v6) => {
            let s = v6.segments();
            Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0).into()
        }
    })
}

#[derive(Default)]
struct Addresses(HashMap<IpAddr, Instant>);

impl Addresses {
    fn record(&mut self, ip: IpAddr, now: Instant) {
        let Some(network) = network_of(ip) else {
            return;
        };
        if self.0.len() >= MAX_ADDRESSES && !self.0.contains_key(&network) {
            self.0.retain(|_, seen| now.duration_since(*seen) < KEEP);
            if self.0.len() >= MAX_ADDRESSES {
                let oldest = self.0.iter().min_by_key(|(_, seen)| **seen);
                if let Some(oldest) = oldest.map(|(network, _)| *network) {
                    self.0.remove(&oldest);
                }
            }
        }
        self.0.insert(network, now);
    }

    fn contains(&self, ip: IpAddr, now: Instant) -> bool {
        network_of(ip)
            .and_then(|network| self.0.get(&network))
            .is_some_and(|seen| now.duration_since(*seen) < KEEP)
    }
}

fn addresses() -> &'static Mutex<Addresses> {
    static ADDRESSES: OnceLock<Mutex<Addresses>> = OnceLock::new();
    ADDRESSES.get_or_init(Default::default)
}

/// A request from `ip` carried the token of a live session.
pub fn record(ip: IpAddr) {
    addresses()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .record(ip, Instant::now());
}

/// Whether a signed-in user reached the server from the network of `ip` in the last 24 hours.
pub fn contains(ip: IpAddr) -> bool {
    addresses()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(ip, Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn an_address_is_known_in_both_notations_until_it_expires() {
        let mut addresses = Addresses::default();
        let now = Instant::now();
        addresses.record(ip("::ffff:192.0.2.1"), now);
        assert!(addresses.contains(ip("192.0.2.1"), now));
        assert!(addresses.contains(ip("::ffff:192.0.2.1"), now));
        assert!(!addresses.contains(ip("192.0.2.2"), now));
        assert!(!addresses.contains(ip("192.0.2.1"), now + KEEP));
    }

    #[test]
    fn ipv6_counts_by_network() {
        let mut addresses = Addresses::default();
        let now = Instant::now();
        addresses.record(ip("2001:db8:0:1::5"), now);
        assert!(addresses.contains(ip("2001:db8:0:1:aaaa:bbbb:cccc:dddd"), now));
        assert!(!addresses.contains(ip("2001:db8:0:2::5"), now));
    }

    #[test]
    fn the_loopback_never_counts() {
        let mut addresses = Addresses::default();
        let now = Instant::now();
        for local in ["127.0.0.1", "::1", "::ffff:127.0.0.1", "0.0.0.0", "::"] {
            addresses.record(ip(local), now);
            assert!(!addresses.contains(ip(local), now), "{local}");
        }
    }

    #[test]
    fn the_number_of_addresses_is_bounded() {
        let mut addresses = Addresses::default();
        let now = Instant::now();
        for i in 0..=MAX_ADDRESSES as u32 {
            let at = now + Duration::from_millis(i.into());
            addresses.record(IpAddr::V4((0x0a00_0000 + i).into()), at);
        }
        let end = now + Duration::from_secs(60);
        assert_eq!(addresses.0.len(), MAX_ADDRESSES);
        assert!(!addresses.contains(ip("10.0.0.0"), end));
        assert!(addresses.contains(ip("10.0.0.1"), end));
    }
}
