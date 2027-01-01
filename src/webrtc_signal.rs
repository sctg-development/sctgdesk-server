//! Bookkeeping of the WebRTC signalling that hbbs forwards between a controller and a device.
//!
//! The server takes no part in the WebRTC connection. It passes on the SDP offer and answer inside the punch hole
//! messages, and then the ICE candidates of both sides. A session is opened by a punch hole request that passed the
//! key and login checks. It lives as long as the connection of the controller, and at most `MAX_AGE`.
use hbb_common::rendezvous_proto::IceCandidate;
use std::time::{Duration, Instant};

/// The offer of the 1.5.5 client takes 673 bytes: the candidates are sent apart.
const MAX_OFFER_LEN: usize = 8 * 1024;
/// With the session key this stays below the minimum IPv6 MTU: the device may be registered over UDP.
const MAX_CANDIDATE_LEN: usize = 1024;
/// Per direction. A client sends one per local address and server, and the controller sends each one twice.
const MAX_CANDIDATES: usize = 256;
/// The client gives up on its three punch attempts and on the connection after 36 s in all.
const MAX_AGE: Duration = Duration::from_secs(60);

pub(crate) struct Session {
    pub(crate) peer_id: String,
    key: String,
    opened: Instant,
    from_controller: usize,
    from_peer: usize,
}

impl Session {
    pub(crate) fn new(peer_id: &str, key: String) -> Self {
        Self {
            peer_id: peer_id.to_owned(),
            key,
            opened: Instant::now(),
            from_controller: 0,
            from_peer: 0,
        }
    }

    /// The controller sent its request again on the same connection: the limits go on counting.
    pub(crate) fn renew(&mut self, peer_id: &str, key: String) {
        self.peer_id = peer_id.to_owned();
        self.key = key;
    }

    /// Whether to forward a candidate. The key is the DTLS fingerprint of the offer: hbbs gives it to the device only,
    /// so knowing it is what ties the device's connection, which carries no other proof, to this session.
    pub(crate) fn admit(&mut self, ice: &IceCandidate, from_controller: bool) -> bool {
        if ice.session_key != self.key
            || ice.candidate.is_empty()
            || ice.candidate.len() > MAX_CANDIDATE_LEN
            || self.opened.elapsed() > MAX_AGE
        {
            return false;
        }
        let count = if from_controller {
            &mut self.from_controller
        } else {
            &mut self.from_peer
        };
        *count += 1;
        *count <= MAX_CANDIDATES
    }
}

/// The session key of an offer, as the client computes it (`get_key_for_sdp` in hbb_common's `webrtc.rs`): the DTLS
/// fingerprint of its SDP. The offer is `webrtc://` and the base64 of `{"type":"offer","sdp":"..."}`.
pub(crate) fn offer_session_key(offer: &str) -> Option<String> {
    if offer.len() > MAX_OFFER_LEN {
        return None;
    }
    let json = base64::decode(offer.strip_prefix("webrtc://")?).ok()?;
    let json: serde_json::Value = serde_json::from_slice(&json).ok()?;
    let key = json["sdp"]
        .as_str()?
        .lines()
        .find_map(|line| line.strip_prefix("a=fingerprint:"))?
        .trim();
    // sha-512, the longest one, takes 199 characters
    (!key.is_empty() && key.len() <= 200).then(|| key.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(sdp: &str) -> String {
        let json = serde_json::json!({ "type": "offer", "sdp": sdp, "ice_policy": "all" });
        format!("webrtc://{}", base64::encode(json.to_string()))
    }

    fn candidate(key: &str, candidate: &str) -> IceCandidate {
        IceCandidate {
            session_key: key.into(),
            candidate: candidate.into(),
            ..Default::default()
        }
    }

    #[test]
    fn the_session_key_is_the_fingerprint_of_the_offer() {
        let sdp = "v=0\r\na=fingerprint:sha-256 AB:CD\r\na=group:BUNDLE 0\r\n";
        assert_eq!(
            offer_session_key(&offer(sdp)).as_deref(),
            Some("sha-256 AB:CD")
        );
        for bad in [
            "",
            "webrtc://",
            "webrtc://not-base64!",
            "AB:CD",
            &offer("v=0\r\n"),
            &offer(&format!("{sdp}{}", "x".repeat(MAX_OFFER_LEN))),
        ] {
            assert_eq!(offer_session_key(bad), None, "{bad:.40}");
        }
    }

    #[test]
    fn candidates_need_the_key_and_stay_within_the_limits() {
        let mut session = Session::new("123456789", "sha-256 AB:CD".into());
        assert!(!session.admit(&candidate("", "c"), true));
        assert!(!session.admit(&candidate("sha-256 00:00", "c"), true));
        assert!(!session.admit(&candidate("sha-256 AB:CD", ""), true));
        let long = "c".repeat(MAX_CANDIDATE_LEN + 1);
        assert!(!session.admit(&candidate("sha-256 AB:CD", &long), true));
        for _ in 0..MAX_CANDIDATES {
            assert!(session.admit(&candidate("sha-256 AB:CD", "c"), true));
        }
        session.renew("123456789", "sha-256 AB:CD".into());
        assert!(!session.admit(&candidate("sha-256 AB:CD", "c"), true));
        // each direction has its own limit
        assert!(session.admit(&candidate("sha-256 AB:CD", "c"), false));
        session.opened = Instant::now() - MAX_AGE - Duration::from_secs(1);
        assert!(!session.admit(&candidate("sha-256 AB:CD", "c"), false));
    }
}
