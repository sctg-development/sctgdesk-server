//! Approval of relay sessions (`RELAY_APPROVAL=Y` on both `hbbs` and `hbbr`).
//!
//! Without it `hbbr` joins any two connections that show the same session uuid. With it, `hbbs` tells the relays the
//! uuid of each session that it forwards between a controller and a device, and `hbbr` refuses every other one.
//!
//! An approval is one frame on the TCP port of the relay. It is signed with the key pair of the servers, so it needs
//! no other secret, and the relay can be on another machine. The clients take no part in it.
use crate::common::now;
use hbb_common::{
    bail,
    bytes::Bytes,
    log,
    sodiumoxide::crypto::sign,
    tcp::FramedStream,
    tokio::{
        self,
        sync::{Notify, Semaphore},
        time::{sleep, timeout},
    },
    try_into_v4, ResultType,
};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// First bytes of the frame, and of what is signed: the same key signs other messages. No `RendezvousMessage` starts
/// with an 's' (it would be a protobuf group), so the relay tells the two apart, and an older relay ignores the frame.
const DOMAIN: &[u8] = b"sctg-relay-approval-1";
/// The clients send 36 characters.
const MAX_UUID_LEN: usize = 128;
/// How far the clocks of the two servers may differ, and how long an approval is valid. A client gives up long before.
const VALIDITY_SECS: u64 = 120;
/// How long the relay holds a client whose approval is still on its way.
const WAIT_FOR_APPROVAL: Duration = Duration::from_secs(5);
/// Clients held at the same time. Beyond it, a client that arrives before its approval is refused at once.
const MAX_WAITING: usize = 1024;
const MAX_SESSIONS: usize = 10_000;
/// Approvals on their way to a relay at the same time.
const MAX_SENDING: usize = 1024;
const SEND_ATTEMPTS: usize = 3;
const SEND_TIMEOUT: Duration = Duration::from_secs(2);
/// The client waits 18 s for the answer of the device to a punch hole request.
const REQUEST_VALIDITY: Duration = Duration::from_secs(30);

pub fn enabled() -> bool {
    let on = |name: &str| std::env::var(name).map_or(false, |v| v.eq_ignore_ascii_case("Y"));
    // hbbs reads its configuration files into names with dashes (common::init_args)
    on("RELAY_APPROVAL") || on("RELAY-APPROVAL")
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn valid_uuid(uuid: &str) -> bool {
    !uuid.is_empty() && uuid.len() <= MAX_UUID_LEN
}

fn seal(uuid: &str, issued: u64, sk: &sign::SecretKey) -> Bytes {
    let mut message = DOMAIN.to_vec();
    message.extend(issued.to_be_bytes());
    message.extend(uuid.as_bytes());
    let mut frame = DOMAIN.to_vec();
    frame.extend(sign::sign(&message, sk));
    frame.into()
}

/// The uuid of an approval, and for how many seconds it is still valid.
fn open(frame: &[u8], now: u64, pk: &sign::PublicKey) -> ResultType<(String, u64)> {
    let signed = frame.strip_prefix(DOMAIN).unwrap_or_default();
    let Ok(message) = sign::verify(signed, pk) else {
        bail!("not signed with the key of this relay");
    };
    let Some((issued, uuid)) = message
        .strip_prefix(DOMAIN)
        .and_then(|m| Some((m.get(..8)?, m.get(8..)?)))
    else {
        bail!("malformed");
    };
    let issued = u64::from_be_bytes(issued.try_into()?);
    if now.abs_diff(issued) > VALIDITY_SECS {
        bail!("expired: if it is a new one, the clocks of hbbs and hbbr differ");
    }
    let uuid = std::str::from_utf8(uuid)?;
    if !valid_uuid(uuid) {
        bail!("invalid uuid");
    }
    Ok((uuid.to_owned(), issued + VALIDITY_SECS - now))
}

pub fn is_approval(frame: &[u8]) -> bool {
    frame.starts_with(DOMAIN)
}

struct Session {
    valid_until: Instant,
    joined: bool,
}

/// The side of `hbbr`: the sessions that `hbbs` approved.
pub struct Approvals {
    pk: sign::PublicKey,
    sessions: Mutex<HashMap<String, Session>>,
    changed: Notify,
    waiting: Semaphore,
}

impl Approvals {
    /// `key` is the public key that the relay checks the clients against.
    pub fn new(key: &str) -> ResultType<Self> {
        let pk = base64::decode(key)
            .ok()
            .and_then(|pk| sign::PublicKey::from_slice(&pk));
        let Some(pk) = pk else {
            bail!("RELAY_APPROVAL needs the key pair of hbbs: start hbbr with -k _ or -k <public key>");
        };
        Ok(Self {
            pk,
            sessions: Default::default(),
            changed: Notify::new(),
            waiting: Semaphore::new(MAX_WAITING),
        })
    }

    pub fn receive(&self, frame: &[u8], from: SocketAddr) {
        match open(frame, now(), &self.pk) {
            Ok((uuid, secs)) => {
                log::debug!("Relay session {} approved from {}", uuid, from);
                self.add(uuid, Duration::from_secs(secs));
            }
            Err(err) => log::warn!("Relay approval from {} refused: {}", from, err),
        }
    }

    fn add(&self, uuid: String, validity: Duration) {
        let mut sessions = lock(&self.sessions);
        sessions.retain(|_, s| s.valid_until > Instant::now());
        if sessions.len() >= MAX_SESSIONS {
            log::warn!("Too many approved relay sessions, {} is dropped", uuid);
            return;
        }
        // an approval received twice does not open a session that was already joined
        sessions.entry(uuid).or_insert(Session {
            valid_until: Instant::now() + validity,
            joined: false,
        });
        drop(sessions);
        self.changed.notify_waiters();
    }

    /// Whether a client may use this session. The approval and the client travel separately: waits for the former.
    pub async fn admits(&self, uuid: &str) -> bool {
        // registered before the first look, so that an approval that arrives in between is not missed
        let changed = self.changed.notified();
        tokio::pin!(changed);
        changed.as_mut().enable();
        if let Some(admitted) = self.look_up(uuid) {
            return admitted;
        }
        let Ok(_permit) = self.waiting.try_acquire() else {
            return false;
        };
        timeout(WAIT_FOR_APPROVAL, async {
            loop {
                changed.as_mut().await;
                changed.set(self.changed.notified());
                changed.as_mut().enable();
                if let Some(admitted) = self.look_up(uuid) {
                    return admitted;
                }
            }
        })
        .await
        .unwrap_or(false)
    }

    fn look_up(&self, uuid: &str) -> Option<bool> {
        lock(&self.sessions)
            .get(uuid)
            .map(|s| !s.joined && s.valid_until > Instant::now())
    }

    /// The two ends of the session met: nobody else can use its uuid.
    pub fn joined(&self, uuid: &str) {
        if let Some(session) = lock(&self.sessions).get_mut(uuid) {
            session.joined = true;
        }
    }
}

/// The side of `hbbs`.
pub struct Approver {
    sk: sign::SecretKey,
    /// Punch hole requests passed on to a device, by the address of the controller.
    requests: Mutex<HashMap<SocketAddr, (String, Instant)>>,
    sending: Arc<Semaphore>,
}

impl Approver {
    pub fn new(sk: sign::SecretKey) -> Self {
        Self {
            sk,
            requests: Default::default(),
            sending: Arc::new(Semaphore::new(MAX_SENDING)),
        }
    }

    /// `hbbs` passes a punch hole request of `controller` on to the device `id`.
    pub fn request_forwarded(&self, controller: SocketAddr, id: String) {
        let mut requests = lock(&self.requests);
        requests.retain(|_, (_, at)| at.elapsed() < REQUEST_VALIDITY);
        if requests.len() < MAX_SESSIONS {
            requests.insert(try_into_v4(controller), (id, Instant::now()));
        }
    }

    /// A device answers a controller with a session of its own on the relay. Any connection can claim to be a device:
    /// only the answer to a request that was passed on counts, and only one.
    pub fn answers_request(&self, controller: SocketAddr, id: &str) -> bool {
        let controller = try_into_v4(controller);
        let mut requests = lock(&self.requests);
        let answers = requests.get(&controller).map_or(false, |(to, at)| {
            to == id && at.elapsed() < REQUEST_VALIDITY
        });
        if answers {
            requests.remove(&controller);
        }
        answers
    }

    /// Tells the relays. hbbs does not know which one the clients use: they may have their own setting.
    pub fn approve(&self, uuid: &str, relays: Vec<String>) {
        if !valid_uuid(uuid) {
            return;
        }
        let frame = seal(uuid, now(), &self.sk);
        for relay in relays {
            let Ok(permit) = self.sending.clone().try_acquire_owned() else {
                log::warn!("Too many relay approvals under way, {} is dropped", uuid);
                return;
            };
            let frame = frame.clone();
            tokio::spawn(async move {
                let _permit = permit;
                if let Err(err) = send(&relay, frame).await {
                    log::warn!("Cannot send a relay approval to {}: {}", relay, err);
                }
            });
        }
    }
}

async fn send(relay: &str, frame: Bytes) -> ResultType<()> {
    let mut attempt = 1;
    loop {
        let sent = timeout(SEND_TIMEOUT, async {
            let mut stream =
                FramedStream::new(relay, None, SEND_TIMEOUT.as_millis() as u64).await?;
            stream.send_bytes(frame.clone()).await
        })
        .await;
        match sent {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(err)) if attempt == SEND_ATTEMPTS => return Err(err),
            Err(_) if attempt == SEND_ATTEMPTS => bail!("no answer"),
            _ => {}
        }
        attempt += 1;
        sleep(Duration::from_millis(300)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID: &str = "7a1f2f0e-5c39-4a56-9a0c-0d7f1c1b2a33";

    fn approvals() -> (Approvals, sign::SecretKey) {
        let (pk, sk) = sign::gen_keypair();
        (Approvals::new(&base64::encode(pk)).unwrap(), sk)
    }

    fn from() -> SocketAddr {
        "192.0.2.1:5".parse().unwrap()
    }

    #[test]
    fn an_approval_is_read_back() {
        let (pk, sk) = sign::gen_keypair();
        let frame = seal(UUID, 1000, &sk);
        assert!(is_approval(&frame));
        assert_eq!(open(&frame, 1010, &pk).unwrap(), (UUID.to_owned(), 110));
        // the clock of hbbs is ahead
        assert_eq!(open(&frame, 990, &pk).unwrap().1, 130);
    }

    #[test]
    fn a_forged_expired_or_foreign_approval_is_refused() {
        let (pk, sk) = sign::gen_keypair();
        let frame = seal(UUID, 1000, &sk);
        assert!(open(&frame, 1000 + VALIDITY_SECS + 1, &pk).is_err());
        assert!(open(&frame, 1000 - VALIDITY_SECS - 1, &pk).is_err());
        assert!(open(&seal(UUID, 1000, &sign::gen_keypair().1), 1000, &pk).is_err());
        let mut changed = frame.to_vec();
        *changed.last_mut().unwrap() ^= 1;
        assert!(open(&changed, 1000, &pk).is_err());
        assert!(open(DOMAIN, 1000, &pk).is_err());
        // something else that the same key signed
        let mut other = DOMAIN.to_vec();
        other.extend(sign::sign(UUID.as_bytes(), &sk));
        assert!(open(&other, 1000, &pk).is_err());
        assert!(open(&seal("", 1000, &sk), 1000, &pk).is_err());
        assert!(open(&seal(&"x".repeat(MAX_UUID_LEN + 1), 1000, &sk), 1000, &pk).is_err());
    }

    #[test]
    fn a_relay_without_a_usable_key_does_not_start() {
        for key in ["", "_", "secret", "c2hvcnQ="] {
            assert!(Approvals::new(key).is_err(), "{key:?}");
        }
    }

    #[tokio::test]
    async fn a_client_waits_for_its_approval() {
        let (approvals, sk) = approvals();
        let client = approvals.admits(UUID);
        let hbbs = async {
            sleep(Duration::from_millis(50)).await;
            approvals.receive(&seal("another", now(), &sk), from());
            sleep(Duration::from_millis(50)).await;
            approvals.receive(&seal(UUID, now(), &sk), from());
        };
        let start = Instant::now();
        assert!(tokio::join!(client, hbbs).0);
        assert!(start.elapsed() < Duration::from_secs(2));
        // and the other end, which comes after it
        assert!(approvals.admits(UUID).await);
    }

    #[tokio::test]
    async fn a_session_is_joined_once() {
        let (approvals, sk) = approvals();
        let frame = seal(UUID, now(), &sk);
        approvals.receive(&frame, from());
        assert!(approvals.admits(UUID).await);
        approvals.joined(UUID);
        assert!(!approvals.admits(UUID).await);
        // a copy of the approval changes nothing
        approvals.receive(&frame, from());
        assert!(!approvals.admits(UUID).await);
    }

    #[tokio::test]
    async fn the_relay_keeps_a_bounded_state() {
        let (approvals, _) = approvals();
        for i in 0..MAX_SESSIONS + 5 {
            approvals.add(i.to_string(), Duration::from_secs(60));
        }
        assert_eq!(lock(&approvals.sessions).len(), MAX_SESSIONS);
        for session in lock(&approvals.sessions).values_mut() {
            session.valid_until = Instant::now();
        }
        approvals.add(UUID.to_owned(), Duration::from_secs(60));
        assert_eq!(lock(&approvals.sessions).len(), 1);
        // no place left to wait: refused at once
        let _all = approvals.waiting.try_acquire_many(MAX_WAITING as u32);
        let start = Instant::now();
        assert!(!approvals.admits("unknown").await);
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn only_the_answer_to_a_forwarded_request_counts() {
        let approver = Approver::new(sign::gen_keypair().1);
        let controller: SocketAddr = "[::ffff:192.0.2.1]:4000".parse().unwrap();
        let as_v4: SocketAddr = "192.0.2.1:4000".parse().unwrap();
        assert!(!approver.answers_request(as_v4, "111111111"));
        approver.request_forwarded(controller, "111111111".to_owned());
        assert!(!approver.answers_request(as_v4, "222222222"));
        assert!(!approver.answers_request("192.0.2.1:4001".parse().unwrap(), "111111111"));
        assert!(approver.answers_request(as_v4, "111111111"));
        assert!(!approver.answers_request(as_v4, "111111111"));
    }
}
