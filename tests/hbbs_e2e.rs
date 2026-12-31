//! End-to-end checks of the `hbbs` binary: the server is started for real and spoken to the way
//! the official client does (docs/testing.md).
//!
//! They guard against regressions that unit tests cannot see, all met in production:
//! - one request with a malformed bearer token used to abort the whole process,
//! - `--logged-in-only` left the client waiting forever when the API server was unreachable,
//! - the key exchange must stay compatible with the official client (docs/key-exchange.md).
//!
//! hbbs listens on fixed ports (21115, 21116, 21118), so the tests run one after the other and
//! need those ports to be free: stop a local hbbs before running them.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use hbb_common::{
    bytes::Bytes,
    config::{CONNECT_TIMEOUT, READ_TIMEOUT},
    protobuf::Message,
    rendezvous_proto::*,
    socket_client,
    sodiumoxide::crypto::{box_, secretbox, sign},
    tcp::{kx_version_for, KxTranscript, KX_PARAMS_DOMAIN},
    timeout, ResultType, Stream,
};

const RENDEZVOUS_PORT: u16 = 21116;
const STARTUP_TIMEOUT: Duration = Duration::from_secs(90);

/// The ports are fixed: only one server at a time.
static ONE_SERVER_AT_A_TIME: Mutex<()> = Mutex::new(());

struct Server {
    child: Child,
    dir: PathBuf,
    api_port: u16,
}

impl Server {
    /// Starts hbbs in an empty directory (it creates its key pair and database there).
    fn start(extra_args: &[&str], envs: &[(&str, &str)]) -> Server {
        for port in [21115, 21116, 21118] {
            assert!(
                TcpListener::bind(("0.0.0.0", port)).is_ok(),
                "port {port} is in use: stop the local hbbs before running these tests"
            );
        }
        let api_port = TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let dir =
            std::env::temp_dir().join(format!("hbbs-e2e-{}-{}", std::process::id(), api_port));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_hbbs"));
        cmd.arg(format!("--api-port={api_port}"))
            .args(extra_args)
            .current_dir(&dir)
            .env_remove("API_SERVER")
            .env_remove("DB_URL")
            .stdout(std::fs::File::create(dir.join("hbbs.log")).unwrap())
            .stderr(Stdio::null());
        for (k, v) in envs {
            cmd.env(k, v);
        }
        let child = cmd.spawn().expect("cannot start hbbs");
        let mut server = Server {
            child,
            dir,
            api_port,
        };
        server.wait_until_ready();
        server
    }

    fn wait_until_ready(&mut self) {
        let start = Instant::now();
        let ready = |p: u16| TcpStream::connect(("127.0.0.1", p)).is_ok();
        while !(ready(RENDEZVOUS_PORT)
            && ready(self.api_port)
            && self.dir.join("id_ed25519.pub").exists())
        {
            assert!(
                self.child.try_wait().unwrap().is_none(),
                "hbbs exited while starting"
            );
            assert!(
                start.elapsed() < STARTUP_TIMEOUT,
                "hbbs did not start in time"
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// The lines hbbs logged with the message `what`, waiting up to 5 s for `n` of them (the logger is asynchronous).
    fn log_lines(&self, what: &str, n: usize) -> Vec<String> {
        let start = Instant::now();
        loop {
            let lines: Vec<String> = std::fs::read_to_string(self.dir.join("hbbs.log"))
                .unwrap_or_default()
                .lines()
                .filter(|l| l.contains(what))
                .map(str::to_owned)
                .collect();
            if lines.len() >= n || start.elapsed() > Duration::from_secs(5) {
                return lines;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// The public key a client has to be configured with.
    fn public_key(&self) -> String {
        std::fs::read_to_string(self.dir.join("id_ed25519.pub"))
            .unwrap()
            .trim()
            .to_owned()
    }

    fn is_running(&mut self) -> bool {
        self.child.try_wait().unwrap().is_none()
    }

    /// One HTTP request to the API: (status, body).
    fn http(&self, method: &str, path: &str, bearer: Option<&str>, body: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", self.api_port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let auth = bearer
            .map(|b| format!("Authorization: Bearer {b}\r\n"))
            .unwrap_or_default();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: localhost\r\n{auth}Content-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        let text = String::from_utf8_lossy(&answer).into_owned();
        let status = text
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .unwrap_or_else(|| panic!("no HTTP answer for {method} {path}"));
        let body = text.split("\r\n\r\n").nth(1).unwrap_or_default().to_owned();
        (status, body)
    }

    /// A DELETE without body and without Content-Type, which is what a browser sends (the console does it with
    /// axios). Rocket checks the Content-Type of a DELETE against the `format` of a route, so this is what
    /// catches a route that wrongly declares one.
    fn delete_like_a_browser(&self, path: &str, bearer: Option<&str>) -> u16 {
        let mut stream = TcpStream::connect(("127.0.0.1", self.api_port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let auth = bearer
            .map(|b| format!("Authorization: Bearer {b}\r\n"))
            .unwrap_or_default();
        write!(
            stream,
            "DELETE {path} HTTP/1.1\r\nHost: localhost\r\n{auth}Accept: application/json\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        String::from_utf8_lossy(&answer)
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .expect("no HTTP answer")
    }

    /// GET with extra header lines (each ending in \r\n): the status, the header block and the raw body.
    fn get_with_headers(&self, path: &str, headers: &str) -> (u16, String, Vec<u8>) {
        let mut stream = TcpStream::connect(("127.0.0.1", self.api_port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: localhost\r\n{headers}Connection: close\r\n\r\n"
        )
        .unwrap();
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        let split = answer
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("no header block");
        let head = String::from_utf8_lossy(&answer[..split]).into_owned();
        let status = head
            .split_whitespace()
            .nth(1)
            .and_then(|c| c.parse().ok())
            .expect("no status");
        (status, head, answer[split + 4..].to_vec())
    }

    /// GET with the given bearer token, returns the HTTP status and the raw body (binary).
    fn get_bytes(&self, path: &str, bearer: Option<&str>) -> (u16, Vec<u8>) {
        let mut stream = TcpStream::connect(("127.0.0.1", self.api_port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        let auth = bearer
            .map(|b| format!("Authorization: Bearer {b}\r\n"))
            .unwrap_or_default();
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: localhost\r\n{auth}Connection: close\r\n\r\n"
        )
        .unwrap();
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        let split = answer
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .unwrap_or_else(|| panic!("no HTTP answer for GET {path}"));
        let head = String::from_utf8_lossy(&answer[..split]).into_owned();
        let status = head
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .unwrap();
        (status, answer[split + 4..].to_vec())
    }

    /// POST to the API with the given bearer token, returns the HTTP status.
    fn post_with_bearer(&self, path: &str, bearer: &str) -> u16 {
        self.http("POST", path, Some(bearer), r#"{"id":"E2E","uuid":"ZTJl"}"#)
            .0
    }

    /// Stops hbbs and starts it again on the same directory (same database and key pair).
    fn restart(&mut self, extra_args: &[&str]) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.child = Command::new(env!("CARGO_BIN_EXE_hbbs"))
            .arg(format!("--api-port={}", self.api_port))
            .args(extra_args)
            .current_dir(&self.dir)
            .env_remove("API_SERVER")
            .env_remove("DB_URL")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("cannot restart hbbs");
        self.wait_until_ready();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// ---- the key exchange of the official client (rustdesk src/common.rs), kept as it is there ----

fn get_pk(pk: &[u8]) -> Option<[u8; 32]> {
    (pk.len() == 32).then(|| {
        let mut t = [0u8; 32];
        t.copy_from_slice(pk);
        t
    })
}

fn create_symmetric_key_msg(their_pk_b: [u8; 32]) -> (Bytes, Bytes, secretbox::Key) {
    let their_pk_b = box_::PublicKey(their_pk_b);
    let (our_pk_b, out_sk_b) = box_::gen_keypair();
    let key = secretbox::gen_key();
    let nonce = box_::Nonce([0u8; box_::NONCEBYTES]);
    let sealed_key = box_::seal(&key.0, &nonce, &their_pk_b, &out_sk_b);
    (Vec::from(our_pk_b.0).into(), sealed_key.into(), key)
}

/// Connects to the rendezvous server and performs the key exchange as the client does.
async fn connect_and_exchange_keys(public_key: &str) -> ResultType<Stream> {
    connect_and_exchange_keys_at("127.0.0.1", public_key).await
}

async fn connect_and_exchange_keys_at(host: &str, public_key: &str) -> ResultType<Stream> {
    use base64::Engine;
    let rs_pk = base64::engine::general_purpose::STANDARD
        .decode(public_key)
        .ok()
        .and_then(|pk| get_pk(&pk))
        .map(sign::PublicKey)
        .ok_or_else(|| hbb_common::anyhow::anyhow!("invalid public key"))?;
    let mut conn =
        socket_client::connect_tcp(format!("{host}:{RENDEZVOUS_PORT}"), CONNECT_TIMEOUT).await?;
    let first = timeout(READ_TIMEOUT, conn.next())
        .await?
        .ok_or_else(|| hbb_common::anyhow::anyhow!("no first message"))??;
    let Some(rendezvous_message::Union::KeyExchange(ex)) =
        RendezvousMessage::parse_from_bytes(&first)?.union
    else {
        hbb_common::bail!("the first message is not a KeyExchange");
    };
    if ex.keys.len() != 1 {
        hbb_common::bail!("invalid key exchange message");
    }
    let their_pk_b = sign::verify(&ex.keys[0], &rs_pk)
        .map_err(|_| hbb_common::anyhow::anyhow!("signature mismatch in key exchange"))?;
    let their_pk_b = get_pk(&their_pk_b)
        .ok_or_else(|| hbb_common::anyhow::anyhow!("wrong public key length"))?;
    // bit 255 set: the server requires the signed parameters (version 1)
    if their_pk_b[31] & 0x80 != 0 || !ex.signed_params.is_empty() {
        let params = sign::verify(&ex.signed_params, &rs_pk)
            .ok()
            .and_then(|signed| {
                let params = signed.strip_prefix(KX_PARAMS_DOMAIN)?;
                KxParams::parse_from_bytes(params).ok()
            })
            .ok_or_else(|| hbb_common::anyhow::anyhow!("missing or invalid signed parameters"))?;
        assert!(
            params.pk[..] == their_pk_b[..] && params.version == ex.version,
            "key exchange version or public key does not match its signature"
        );
    }
    let (asymmetric_value, symmetric_value, key) = create_symmetric_key_msg(their_pk_b);
    let picked = kx_version_for(ex.version);
    let mut out = RendezvousMessage::new();
    out.set_key_exchange(KeyExchange {
        keys: vec![asymmetric_value.clone(), symmetric_value],
        version: picked,
        ..Default::default()
    });
    timeout(CONNECT_TIMEOUT, conn.send(&out)).await??;
    conn.set_negotiated_key(
        key,
        true,
        &KxTranscript {
            initiator_pk: &asymmetric_value,
            responder_pk: &their_pk_b,
            advertised: ex.version,
            picked,
        },
    )?;
    Ok(conn)
}

/// Sends a punch hole request with `token` and returns its answer within 15 s.
async fn punch_hole(public_key: &str, token: &str) -> PunchHoleResponse {
    punch_hole_at("127.0.0.1", public_key, token).await
}

async fn punch_hole_at(host: &str, public_key: &str, token: &str) -> PunchHoleResponse {
    let mut conn = connect_and_exchange_keys_at(host, public_key)
        .await
        .unwrap();
    let mut msg = RendezvousMessage::new();
    msg.set_punch_hole_request(PunchHoleRequest {
        id: "123456789".into(),
        token: token.into(),
        licence_key: public_key.into(),
        ..Default::default()
    });
    conn.send(&msg).await.unwrap();
    let answer = conn
        .next_timeout(15_000)
        .await
        .expect("no answer to the punch hole request within 15 s: the client would wait forever")
        .unwrap();
    match RendezvousMessage::parse_from_bytes(&answer).unwrap().union {
        Some(rendezvous_message::Union::PunchHoleResponse(r)) => r,
        other => panic!("expected a PunchHoleResponse, got {other:?}"),
    }
}

// ---- the tests ----

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn key_exchange_works_with_the_official_client_logic() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    let mut conn = connect_and_exchange_keys(&server.public_key())
        .await
        .unwrap();
    // the server must read what the client encrypts and answer in kind
    let mut msg = RendezvousMessage::new();
    msg.set_test_nat_request(TestNatRequest::default());
    conn.send(&msg).await.unwrap();
    let answer = conn.next_timeout(5_000).await.expect("no answer").unwrap();
    assert!(matches!(
        RendezvousMessage::parse_from_bytes(&answer).unwrap().union,
        Some(rendezvous_message::Union::TestNatResponse(_))
    ));
}

#[test]
fn a_malformed_bearer_token_does_not_stop_the_server() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut server = Server::start(&[], &[]);
    // the API server runs inside hbbs: a panic there used to abort the rendezvous server too
    for token in ["x", "!!!!", "AAAA", &"A".repeat(200)] {
        let status = server.post_with_bearer("/api/currentUser", token);
        assert_eq!(status, 401, "bearer {token:?}");
        assert!(server.is_running(), "hbbs died after bearer {token:?}");
    }
    assert!(TcpStream::connect(("127.0.0.1", RENDEZVOUS_PORT)).is_ok());
}

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn logged_in_only_answers_when_the_api_server_is_unreachable() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(
        &["--logged-in-only"],
        &[("API_SERVER", "http://127.0.0.1:1")],
    );
    let answer = punch_hole(&server.public_key(), "abc").await;
    assert!(
        answer.other_failure.to_lowercase().contains("unreachable"),
        "unexpected answer: {answer:?}"
    );
}

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn logged_in_only_checks_tokens_on_the_configured_api_port() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    // no API_SERVER: it must follow --api-port, not the default 21114
    let server = Server::start(&["--logged-in-only"], &[]);
    let answer = punch_hole(&server.public_key(), "abc").await;
    assert!(
        answer
            .other_failure
            .to_lowercase()
            .contains("session expired"),
        "unexpected answer: {answer:?}"
    );
}

/// A device registered over UDP, which is where `hbbs` writes to it.
fn register_device(id: &str) -> std::net::UdpSocket {
    let device = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    device.connect(("127.0.0.1", RENDEZVOUS_PORT)).unwrap();
    let mut msg = RendezvousMessage::new();
    msg.set_register_pk(RegisterPk {
        id: id.into(),
        uuid: "uuid".into(),
        pk: "pk".into(),
        ..Default::default()
    });
    device.send(&msg.write_to_bytes().unwrap()).unwrap();
    match received_by(&device, 5_000) {
        Some(rendezvous_message::Union::RegisterPkResponse(r)) => {
            assert_eq!(r.result, register_pk_response::Result::OK.into())
        }
        other => panic!("expected a RegisterPkResponse, got {other:?}"),
    }
    device
}

fn received_by(device: &std::net::UdpSocket, ms: u64) -> Option<rendezvous_message::Union> {
    device
        .set_read_timeout(Some(Duration::from_millis(ms)))
        .unwrap();
    let mut buf = [0u8; 1500];
    let n = device.recv(&mut buf).ok()?;
    RendezvousMessage::parse_from_bytes(&buf[..n])
        .unwrap()
        .union
}

/// Asks for a relayed connection as `request_relay` of the client does (it sends no key), and returns the connection.
async fn request_relay(public_key: &str, token: &str) -> Stream {
    let mut conn = connect_and_exchange_keys(public_key).await.unwrap();
    let mut msg = RendezvousMessage::new();
    msg.set_request_relay(RequestRelay {
        id: "123456789".into(),
        uuid: "relay-uuid".into(),
        token: token.into(),
        ..Default::default()
    });
    conn.send(&msg).await.unwrap();
    conn
}

/// Why the server refused a relayed connection. The client gives up and shows it.
async fn relay_refusal(conn: &mut Stream) -> String {
    let answer = conn
        .next_timeout(15_000)
        .await
        .expect("no answer to the relay request")
        .unwrap();
    match RendezvousMessage::parse_from_bytes(&answer).unwrap().union {
        Some(rendezvous_message::Union::RelayResponse(r)) => r.refuse_reason,
        other => panic!("expected a RelayResponse, got {other:?}"),
    }
}

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn logged_in_only_also_covers_relay_requests() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&["--logged-in-only"], &[]);
    let key = server.public_key();
    let device = register_device("123456789");
    let live = login(&server, "admin", "Hello,world!", "ADMIN");
    let ended = login(&server, "admin", "Hello,world!", "ADMIN");
    let logout = r#"{"id":"ADMIN","uuid":"ZTJl"}"#;
    assert_eq!(
        server.http("POST", "/api/logout", Some(&ended), logout).0,
        200
    );

    for (token, expected) in [
        ("", "You have not logged in"),
        ("abc", "session expired"),
        (&ended, "session expired"),
    ] {
        let mut conn = request_relay(&key, token).await;
        let got = received_by(&device, 1_000);
        assert!(got.is_none(), "token {token:?} reached the device: {got:?}");
        let refusal = relay_refusal(&mut conn).await;
        assert!(refusal.contains(expected), "token {token:?}: {refusal:?}");
    }

    let _conn = request_relay(&key, &live).await;
    match received_by(&device, 10_000) {
        Some(rendezvous_message::Union::RequestRelay(r)) => assert_eq!(r.uuid, "relay-uuid"),
        other => panic!("expected a RequestRelay, got {other:?}"),
    }
}

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn relay_requests_need_no_login_by_default() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    let device = register_device("123456789");
    let _conn = request_relay(&server.public_key(), "").await;
    match received_by(&device, 5_000) {
        Some(rendezvous_message::Union::RequestRelay(r)) => assert_eq!(r.uuid, "relay-uuid"),
        other => panic!("expected a RequestRelay, got {other:?}"),
    }
}

/// The web client asks before anybody is signed in, and shows only its login when the answer is true.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn the_web_client_is_told_whether_a_login_is_required() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let cases: [(&[&str], &[(&str, &str)], bool); 3] = [
        (&[], &[], false),
        (&["--logged-in-only"], &[], true),
        (&[], &[("LOGGED_IN_ONLY", "y")], true),
    ];
    for (args, env, expected) in cases {
        let server = Server::start(args, env);
        let (status, answer) = server.http("GET", "/api/webclient", None, "");
        assert_eq!(status, 200, "{answer}");
        let answer: serde_json::Value = serde_json::from_str(&answer).unwrap();
        assert_eq!(answer["login_required"], expected, "{args:?} {env:?}");
    }
}

// ---- which devices are online ----

/// This machine from outside: hbbs treats the loopback in another way (local commands, never a logged in address).
fn own_address() -> std::net::IpAddr {
    local_ip_address::local_ip().expect("these tests need a network interface")
}

/// The next message that is not the offer of a key exchange.
async fn next_message(conn: &mut Stream) -> rendezvous_message::Union {
    loop {
        let bytes = conn.next_timeout(5_000).await.expect("no answer").unwrap();
        match RendezvousMessage::parse_from_bytes(&bytes).unwrap().union {
            Some(rendezvous_message::Union::KeyExchange(_)) => {}
            Some(message) => return message,
            None => panic!("empty message"),
        }
    }
}

/// Registers the device `id` from `host` over UDP, where hbbs then sees it online for 30 s.
async fn register(host: std::net::IpAddr, id: &str) {
    let udp = std::net::UdpSocket::bind((host, 0)).unwrap();
    udp.connect((host, RENDEZVOUS_PORT)).unwrap();
    let mut msg = RendezvousMessage::new();
    msg.set_register_pk(RegisterPk {
        id: id.into(),
        uuid: format!("uuid of {id}").into_bytes().into(),
        pk: vec![7; 32].into(),
        ..Default::default()
    });
    udp.send(&msg.write_to_bytes().unwrap()).unwrap();
    match received_by(&udp, 5_000) {
        Some(rendezvous_message::Union::RegisterPkResponse(r)) => {
            assert_eq!(r.result, register_pk_response::Result::OK.into())
        }
        other => panic!("expected a RegisterPkResponse, got {other:?}"),
    }
    // then its heartbeat: an unchanged key alone does not put it online again after a restart
    udp.send(&register_peer_msg(id).write_to_bytes().unwrap())
        .unwrap();
    match received_by(&udp, 5_000) {
        Some(rendezvous_message::Union::RegisterPeerResponse(r)) => assert!(!r.request_pk),
        other => panic!("expected a RegisterPeerResponse, got {other:?}"),
    }
}

/// The states as the client asks them, from outside, for "online001", an id that does not exist, and "online001".
async fn online_states() -> Vec<u8> {
    let nat_port = RENDEZVOUS_PORT - 1;
    let mut conn =
        socket_client::connect_tcp(format!("{}:{nat_port}", own_address()), CONNECT_TIMEOUT)
            .await
            .unwrap();
    let mut msg = RendezvousMessage::new();
    msg.set_online_request(OnlineRequest {
        id: "online001".into(),
        peers: vec!["online001".into(), "nobody999".into(), "online001".into()],
        ..Default::default()
    });
    conn.send(&msg).await.unwrap();
    match next_message(&mut conn).await {
        rendezvous_message::Union::OnlineResponse(r) => r.states.to_vec(),
        other => panic!("expected an OnlineResponse, got {other:?}"),
    }
}

const SEEN_ONLINE: [u8; 1] = [0b1010_0000];
const ALL_OFFLINE: [u8; 1] = [0];

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn anybody_sees_who_is_online_by_default() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _server = Server::start(&["--logged-in-only"], &[]);
    register("127.0.0.1".parse().unwrap(), "online001").await;
    assert_eq!(online_states().await, SEEN_ONLINE);
}

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn the_device_of_a_user_opens_the_online_states_to_its_address() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let args = ["--logged-in-only", "--online-logged-in-only"];
    let mut server = Server::start(&args, &[]);
    register("127.0.0.1".parse().unwrap(), "online001").await;
    assert_eq!(online_states().await, ALL_OFFLINE);
    // anybody can register a device: it does not count while nobody is logged in on it
    register(own_address(), "stranger1").await;
    assert_eq!(online_states().await, ALL_OFFLINE);
    // the login comes from the loopback, which does not count: only the device links it to the address
    login(&server, "admin", "Hello,world!", "stranger1");
    assert_eq!(online_states().await, SEEN_ONLINE);
    // the owner is in the database, so a restart does not lose it
    server.restart(&args);
    register("127.0.0.1".parse().unwrap(), "online001").await;
    assert_eq!(online_states().await, ALL_OFFLINE);
    register(own_address(), "stranger1").await;
    assert_eq!(online_states().await, SEEN_ONLINE);
}

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn a_token_opens_the_online_states_to_the_address_it_comes_from() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    // the address of an API request, as a reverse proxy passes it
    let server = Server::start(&[], &[("ONLINE_LOGGED_IN_ONLY", "Y")]);
    register("127.0.0.1".parse().unwrap(), "online001").await;
    let token = login(&server, "admin", "Hello,world!", "not registered");
    let list_devices = |token: &str| {
        let headers = format!(
            "X-Real-IP: {}\r\nAuthorization: Bearer {token}\r\nAccept: application/json\r\n",
            own_address()
        );
        server
            .get_with_headers("/api/peers?current=1&pageSize=1", &headers)
            .0
    };
    assert_eq!(list_devices("AAAA"), 401);
    assert_eq!(online_states().await, ALL_OFFLINE);
    assert_eq!(list_devices(&token), 200);
    assert_eq!(online_states().await, SEEN_ONLINE);
    drop(server);

    // the address of a connection request
    let server = Server::start(&["--logged-in-only", "--online-logged-in-only"], &[]);
    register("127.0.0.1".parse().unwrap(), "online001").await;
    let token = login(&server, "admin", "Hello,world!", "not registered");
    let public_key = server.public_key();
    let host = own_address().to_string();
    punch_hole_at(&host, &public_key, "abc").await;
    assert_eq!(online_states().await, ALL_OFFLINE);
    punch_hole_at(&host, &public_key, &token).await;
    assert_eq!(online_states().await, SEEN_ONLINE);
}

/// The web client and the clients with "Use WebSocket" ask on the WebSocket port, where the proxy names them.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn the_online_states_are_closed_on_websocket_too() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    // `online` asks from this address
    const ASKING: &str = "198.51.100.200";
    let args = ["--logged-in-only", "--online-logged-in-only"];
    let server = Server::start(&args, BEHIND_A_PROXY);
    let (_target, result) = ws_register("198.51.100.1", "online001", "uuid-a");
    assert_eq!(result, register_pk_response::Result::OK);
    assert_eq!(online(&["online001"]), [false]);
    // a session of the web client, whose requests to the API come through the same proxy
    let token = login(&server, "admin", "Hello,world!", "not registered");
    let headers = format!(
        "X-Real-IP: {ASKING}\r\nAuthorization: Bearer {token}\r\nAccept: application/json\r\n"
    );
    let (status, ..) = server.get_with_headers("/api/peers?current=1&pageSize=1", &headers);
    assert_eq!(status, 200);
    assert_eq!(online(&["online001", "nobody999"]), [true, false]);

    // a new server does not know the address of that session: only a device can open it
    drop(server);
    let server = Server::start(&args, BEHIND_A_PROXY);
    let (_target, _) = ws_register("198.51.100.1", "online001", "uuid-a");
    let (_own, _) = ws_register(ASKING, "stranger1", "uuid-b");
    assert_eq!(online(&["online001"]), [false]);
    login(&server, "admin", "Hello,world!", "stranger1");
    assert_eq!(online(&["online001"]), [true]);
    // a disabled user has no session any more, but still owns the device
    let pool = hbbs_database(&server).await;
    sqlx::query(r#"UPDATE "user" SET status = 0"#)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(online(&["online001"]), [false]);
}

// ---- the history of the connections, with the protocol of the RustDesk clients (issue #29) ----

fn audit_json(body: &str) -> serde_json::Value {
    serde_json::from_str(body).unwrap_or_else(|e| panic!("not JSON ({e}): {body}"))
}

fn audit_login(server: &Server, name: &str, password: &str) -> String {
    let body =
        format!(r#"{{"username":"{name}","password":"{password}","id":"CTRL","uuid":"ZTJl"}}"#);
    let (status, answer) = server.http("POST", "/api/login", None, &body);
    assert_eq!(status, 200, "login of {name}: {answer}");
    audit_json(&answer)["access_token"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The device posts the connection, the controlling client finds the record, leaves a note, and the administrator
/// and the user find it in the history.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn a_connection_is_recorded_with_its_note() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    let admin = audit_login(&server, "admin", "Hello,world!");
    for user in ["alice", "bob"] {
        let body = format!(
            r#"{{"name":"{user}","password":"pw-{user}-123","confirm-password":"pw-{user}-123","email":"{user}@x.org","is_admin":false,"group_name":"Default"}}"#
        );
        assert_eq!(server.http("POST", "/api/user", Some(&admin), &body).0, 200);
    }
    let alice = audit_login(&server, "alice", "pw-alice-123");
    let bob = audit_login(&server, "bob", "pw-bob-123");
    // a device registered with the server (a real one registers over the rendezvous protocol)
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect(&format!("sqlite://{}/db_v2.sqlite3", server.dir.display()))
        .await
        .expect("the database of hbbs");
    sqlx::query(
        "INSERT INTO peer (guid, id, uuid, pk, info) VALUES (randomblob(16), 'DEV1', randomblob(16), randomblob(32), '{\"hostname\":\"print-server\"}')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let post = |body: &str| server.http("POST", "/api/audit/conn", None, body);
    let history = |token: &str, query: &str| {
        let (status, body) = server.http(
            "GET",
            &format!("/api/audit/conn?current=1&pageSize=50{query}"),
            Some(token),
            "",
        );
        assert_eq!(status, 200, "{body}");
        audit_json(&body)
    };
    // the session id of a client is a u64
    let session = u64::MAX;

    // what the controlled device sends: the connection, then who controls, then the end
    assert_eq!(post(&format!(r#"{{"id":"DEV1","uuid":"dXVpZA==","conn_id":1,"session_id":{session},"nonce":"n1","action":"new","ip":"10.0.0.5"}}"#)).0, 200);
    // a retried post is applied once
    assert_eq!(post(&format!(r#"{{"id":"DEV1","uuid":"dXVpZA==","conn_id":1,"session_id":{session},"nonce":"n1","action":"new","ip":"10.0.0.5"}}"#)).0, 200);
    assert_eq!(post(&format!(r#"{{"id":"DEV1","uuid":"dXVpZA==","conn_id":1,"session_id":{session},"nonce":"n2","peer":["CTRL","Alice PC"],"type":0}}"#)).0, 200);
    // an unknown device, and a device that sends nothing useful, leave no trace
    assert_eq!(
        post(&format!(
            r#"{{"id":"NOBODY","conn_id":1,"session_id":{session},"nonce":"n3","action":"new"}}"#
        ))
        .0,
        200
    );
    assert_eq!(post("{}").0, 200);
    // what is recorded is logged at info, once: not the retry, not the unknown device
    let logged = server.log_lines("audit conn: device", 2);
    assert_eq!(logged.len(), 2, "{logged:?}");
    assert!(
        logged[0].contains(r#"device "DEV1""#)
            && logged[0].contains(r#"action Some("new")"#)
            && logged[0].contains(r#"ip Some("10.0.0.5")"#),
        "{logged:?}"
    );
    assert!(
        logged[1].contains(r#"peer Some(["CTRL", "Alice PC"])"#),
        "{logged:?}"
    );
    let all = history(&admin, "");
    assert_eq!(all["total"], 1, "{all}");
    let record = &all["data"][0];
    assert_eq!(
        (record["device_id"].as_str(), record["device_name"].as_str()),
        (Some("DEV1"), Some("print-server"))
    );
    assert_eq!(
        (
            record["controller_id"].as_str(),
            record["controller_name"].as_str(),
            record["ip"].as_str()
        ),
        (Some("CTRL"), Some("Alice PC"), Some("10.0.0.5"))
    );
    assert!(
        record["ended_at"].is_null() && record["user"].is_null(),
        "{record}"
    );

    // the controlling client asks for the guid of the session (with its token), then leaves a note at the end
    let path = format!("/api/audit/conn/active?id=DEV1&session_id={session}&conn_type=0");
    assert_eq!(
        server.http("GET", &path, None, "").0,
        401,
        "a token is needed"
    );
    let (status, answer) = server.http("GET", &path, Some(&alice), "");
    assert_eq!(status, 200, "{answer}");
    let guid = audit_json(&answer)
        .as_str()
        .expect("the guid as a JSON string")
        .to_owned();
    assert_eq!(
        audit_json(
            &server
                .http(
                    "GET",
                    &format!("/api/audit/conn/active?id=DEV1&session_id=1&conn_type=0"),
                    Some(&alice),
                    ""
                )
                .1
        ),
        serde_json::Value::Null
    );
    // it is alice's now: nobody else gets it, nor sets its note
    assert_eq!(
        audit_json(&server.http("GET", &path, Some(&bob), "").1),
        serde_json::Value::Null
    );
    let note = |token: &str, text: &str| {
        server
            .http(
                "PUT",
                "/api/audit",
                Some(token),
                &format!(r#"{{"guid":"{guid}","note":"{text}"}}"#),
            )
            .0
    };
    assert_eq!(note(&bob, "not mine"), 403);
    assert_eq!(note(&alice, "replaced the toner, 20 minutes"), 200);
    assert_eq!(
        history(&admin, "")["data"][0]["note"],
        "replaced the toner, 20 minutes"
    );
    assert_eq!(history(&admin, "")["data"][0]["user"], "alice");

    // the end of the connection
    assert_eq!(
        post(&format!(
            r#"{{"id":"DEV1","conn_id":1,"session_id":{session},"nonce":"n4","action":"close"}}"#
        ))
        .0,
        200
    );
    assert!(!history(&admin, "")["data"][0]["ended_at"].is_null());

    // search, and who sees what
    assert_eq!(history(&admin, "&q=toner")["total"], 1);
    assert_eq!(
        history(&admin, "&q=print-server")["total"],
        1,
        "the name of the device"
    );
    assert_eq!(history(&admin, "&q=alice")["total"], 1, "the account");
    assert_eq!(history(&admin, "&q=nothing-like-this")["total"], 0);
    assert_eq!(history(&admin, "&from=2999-01-01")["total"], 0);
    assert_eq!(
        history(&admin, "&from=2000-01-01&to=2999-01-01")["total"],
        1
    );
    assert_eq!(history(&alice, "")["total"], 1, "alice sees her connection");
    assert_eq!(history(&bob, "")["total"], 0, "bob does not see it");
    // an administrator may set any note; the posted one of the controlling client (with the session) also works
    assert_eq!(note(&admin, "checked"), 200);
    assert_eq!(
        post(&format!(
            r#"{{"id":"DEV1","session_id":{session},"note":"from the client"}}"#
        ))
        .0,
        200
    );
    assert_eq!(history(&admin, "")["data"][0]["note"], "from the client");
}

/// A login of the API server still works after hbbs restarted, until the user logs out.
#[test]
fn a_session_survives_a_restart() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut server = Server::start(&[], &[]);
    // the first start creates the admin account (default password "Hello,world!")
    let login = r#"{"username":"admin","password":"Hello,world!","id":"E2E","uuid":"ZTJl"}"#;
    let (status, body) = server.http("POST", "/api/login", None, login);
    assert_eq!(status, 200, "login: {body}");
    let token = body
        .split("\"access_token\":\"")
        .nth(1)
        .and_then(|t| t.split('"').next())
        .expect("an access token")
        .to_owned();
    assert_eq!(server.post_with_bearer("/api/currentUser", &token), 200);
    // the client treats any "error" key, even false, as a failure
    let (_, user) = server.http(
        "POST",
        "/api/currentUser",
        Some(&token),
        r#"{"id":"E2E","uuid":"ZTJl"}"#,
    );
    assert!(
        user.contains("\"name\"") && !user.contains("\"error\""),
        "currentUser body: {user}"
    );

    server.restart(&[]);
    assert_eq!(
        server.post_with_bearer("/api/currentUser", &token),
        200,
        "the session was lost with the restart"
    );
    // the page of device groups the client asks for after login
    let (status, body) = server.http(
        "GET",
        "/api/device-group/accessible?current=1&pageSize=100",
        Some(&token),
        "",
    );
    assert_eq!(status, 200, "device groups: {body}");
    assert!(
        body.contains("\"total\"") && body.contains("\"data\""),
        "{body}"
    );

    let (status, _) = server.http(
        "POST",
        "/api/logout",
        Some(&token),
        r#"{"id":"E2E","uuid":"ZTJl"}"#,
    );
    assert_eq!(status, 200);
    server.restart(&[]);
    assert_eq!(
        server.post_with_bearer("/api/currentUser", &token),
        401,
        "a logged out session came back"
    );
}

// ---- access control of the API (issues #18, #21, #27) ----

fn json(body: &str) -> serde_json::Value {
    serde_json::from_str(body).unwrap_or_else(|e| panic!("not JSON ({e}): {body}"))
}

/// Logs in on the device `device` and returns the access token.
fn login(server: &Server, name: &str, password: &str, device: &str) -> String {
    let body =
        format!(r#"{{"username":"{name}","password":"{password}","id":"{device}","uuid":"ZTJl"}}"#);
    let (status, answer) = server.http("POST", "/api/login", None, &body);
    assert_eq!(status, 200, "login of {name}: {answer}");
    json(&answer)["access_token"].as_str().unwrap().to_owned()
}

fn names(value: &serde_json::Value, key: &str) -> Vec<String> {
    let mut names: Vec<String> = value["data"]
        .as_array()
        .unwrap_or_else(|| panic!("no data in {value}"))
        .iter()
        .map(|item| item[key].as_str().unwrap_or_default().to_owned())
        .collect();
    names.sort();
    names
}

/// Before the fix every logged-in user could read and change any address book, saw all the users, the groups and the
/// devices, was shown full rights on a read-only address book, and could make itself an administrator.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn a_user_only_gets_what_its_group_gives_access_to() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    let admin = login(&server, "admin", "Hello,world!", "ADMIN");
    let post = |path: &str, token: &str, body: &str| server.http("POST", path, Some(token), body);
    let get = |path: &str, token: &str| server.http("GET", path, Some(token), "");

    // three groups; A may connect to B, nobody to C
    for group in ["grpA", "grpB", "grpC"] {
        let body = format!(
            r#"{{"name":"{group}","note":"","allowed_outgoings":[],"allowed_incomings":[]}}"#
        );
        assert_eq!(post("/api/group", &admin, &body).0, 200);
    }
    let (_, groups) = get("/api/groups?current=1&pageSize=100", &admin);
    let guid_of = |name: &str| -> String {
        json(&groups)["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["name"] == name)
            .unwrap_or_else(|| panic!("no group {name}"))["guid"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let (guid_a, guid_b) = (guid_of("grpA"), guid_of("grpB"));
    let update = format!(
        r#"{{"guid":"{guid_a}","name":"grpA","note":"","allowed_outgoings":["{guid_b}"],"allowed_incomings":[]}}"#
    );
    let (status, answer) = server.http("PUT", "/api/group", Some(&admin), &update);
    assert_eq!(status, 200, "{answer}");
    // the access is stored and given back, from both sides
    let (_, group_a) = get(&format!("/api/group/{guid_a}"), &admin);
    assert_eq!(
        json(&group_a)["access_to"],
        json(&format!(r#"["{guid_b}"]"#)),
        "{group_a}"
    );
    let (_, group_b) = get(&format!("/api/group/{guid_b}"), &admin);
    assert_eq!(
        json(&group_b)["accessed_from"],
        json(&format!(r#"["{guid_a}"]"#)),
        "{group_b}"
    );

    for (user, group) in [("alice", "grpA"), ("bob", "grpB"), ("carol", "grpC")] {
        let body = format!(
            r#"{{"name":"{user}","password":"pw-{user}-123","confirm-password":"pw-{user}-123","email":"{user}@x.org","is_admin":false,"group_name":"{group}"}}"#
        );
        assert_eq!(post("/api/user", &admin, &body).0, 200);
    }

    // devices: one per user, registered by hand (a real one registers over the rendezvous protocol)
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect(&format!("sqlite://{}/db_v2.sqlite3", server.dir.display()))
        .await
        .expect("the database of hbbs");
    for peer in ["PEER_A", "PEER_B", "PEER_C", "PEER_X"] {
        sqlx::query(
            "INSERT INTO peer (guid, id, uuid, pk, info) VALUES (randomblob(16), ?, randomblob(16), randomblob(32), '{}')",
        )
        .bind(peer)
        .execute(&pool)
        .await
        .unwrap();
    }
    // logging in on a device makes it the user's (PEER_X is nobody's)
    let alice = login(&server, "alice", "pw-alice-123", "PEER_A");
    let bob = login(&server, "bob", "pw-bob-123", "PEER_B");
    let carol = login(&server, "carol", "pw-carol-123", "PEER_C");

    // #27: users, groups and devices
    let (_, users) = get("/api/users?current=1&pageSize=50", &alice);
    assert_eq!(
        names(&json(&users), "name"),
        ["alice", "bob"],
        "alice sees her group and the one she may reach: {users}"
    );
    let (_, users) = get("/api/users?current=1&pageSize=50", &bob);
    assert_eq!(names(&json(&users), "name"), ["bob"], "{users}");
    let (_, users) = get("/api/users?current=1&pageSize=50", &carol);
    assert_eq!(names(&json(&users), "name"), ["carol"], "{users}");
    let (_, users) = get("/api/users?current=1&pageSize=50", &admin);
    assert_eq!(
        names(&json(&users), "name").len(),
        4,
        "the administrator sees everybody: {users}"
    );

    let groups_of = |token: &str| {
        let (status, body) = get("/api/device-group/accessible?current=1&pageSize=100", token);
        assert_eq!(status, 200, "{body}");
        let value = json(&body);
        assert_eq!(
            value["total"],
            value["data"].as_array().unwrap().len(),
            "{body}"
        );
        names(&value, "name")
    };
    assert_eq!(groups_of(&alice), ["grpA", "grpB"]);
    assert_eq!(groups_of(&bob), ["grpB"]);
    assert_eq!(groups_of(&admin), ["Default", "grpA", "grpB", "grpC"]);

    let peers_of = |token: &str| {
        let (status, body) = get("/api/peers", token);
        assert_eq!(status, 200, "{body}");
        names(&json(&body), "id")
    };
    assert_eq!(peers_of(&alice), ["PEER_A", "PEER_B"]);
    assert_eq!(peers_of(&bob), ["PEER_B"]);
    assert_eq!(peers_of(&carol), ["PEER_C"]);
    assert_eq!(peers_of(&admin), ["PEER_A", "PEER_B", "PEER_C", "PEER_X"]);
    // statistics are for the administrator
    assert_ne!(get("/api/peers/count/all", &alice).0, 200);
    assert_ne!(get("/api/peers/cpus", &alice).0, 200);
    assert_eq!(get("/api/peers/count/all", &admin).0, 200);

    // an address book shared with grpA, read only
    let (_, book) = post(
        "/api/ab/shared/add",
        &admin,
        r#"{"name":"secret","note":null}"#,
    );
    let ab = json(&book)["data"][0]["guid"].as_str().unwrap().to_owned();
    let rule = |rule: u32| format!(r#"{{"guid":"{ab}","group":"{guid_a}","rule":{rule}}}"#);
    assert_eq!(post("/api/ab/rule", &admin, &rule(1)).0, 200);
    let peer = r#"{"id":"123456789","alias":"CONFIDENTIAL","username":"root","password":"s3cret"}"#;
    assert_eq!(post(&format!("/api/ab/peer/add/{ab}"), &admin, peer).0, 200);

    // #18: the right the client is told is the right of the rule, and it is enforced
    let rule_of = |token: &str| {
        let (_, body) = post("/api/ab/shared/profiles", token, "");
        let value = json(&body);
        value["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["name"] == "secret")
            .map(|b| b["rule"].as_u64().unwrap())
    };
    assert_eq!(rule_of(&alice), Some(1));
    assert_eq!(rule_of(&bob), None, "bob has no rule on this address book");
    let list = format!("/api/ab/peers?current=1&pageSize=100&ab={ab}");
    assert_eq!(post(&list, &alice, "").0, 200, "a read-only user reads");
    assert_eq!(
        post(
            &format!("/api/ab/peer/add/{ab}"),
            &alice,
            r#"{"id":"666","alias":"x"}"#
        )
        .0,
        403
    );
    assert_eq!(
        server
            .http(
                "DELETE",
                &format!("/api/ab/peer/{ab}"),
                Some(&alice),
                r#"["123456789"]"#
            )
            .0,
        403
    );
    assert_eq!(
        post(
            &format!("/api/ab/tag/add/{ab}"),
            &alice,
            r#"{"name":"t","color":1}"#
        )
        .0,
        403
    );
    assert_eq!(post(&list, &admin, "").0, 200);
    let (_, peers) = post(&list, &admin, "");
    assert_eq!(json(&peers)["total"], 1, "nothing was changed: {peers}");

    // #21: no rule, no access, whatever the guid is known
    assert_eq!(post(&list, &bob, "").0, 403);
    assert_eq!(
        post(
            &format!("/api/ab/peer/add/{ab}"),
            &bob,
            r#"{"id":"666","alias":"x"}"#
        )
        .0,
        403
    );
    assert_eq!(post(&format!("/api/ab/tags/{ab}"), &bob, "").0, 403);
    assert_eq!(
        get(
            &format!("/api/ab/rules?current=1&pageSize=10&ab={ab}"),
            &bob
        )
        .0,
        403
    );
    // nor does a rule of read-write give the right to hand out rights
    assert_eq!(post("/api/ab/rule", &alice, &rule(3)).0 == 200, false);

    // read and write
    assert_eq!(post("/api/ab/rule", &admin, &rule(2)).0, 200);
    assert_eq!(rule_of(&alice), Some(2));
    assert_eq!(
        post(
            &format!("/api/ab/peer/add/{ab}"),
            &alice,
            r#"{"id":"777","alias":"added"}"#
        )
        .0,
        200
    );
    let (_, peers) = post(&list, &alice, "");
    assert_eq!(json(&peers)["total"], 2, "{peers}");
    // the personal address book is its owner's
    let (_, personal) = post("/api/ab/personal", &bob, "");
    let personal = json(&personal)["guid"].as_str().unwrap().to_owned();
    assert_eq!(
        post(
            &format!("/api/ab/peers?current=1&pageSize=100&ab={personal}"),
            &bob,
            ""
        )
        .0,
        200
    );
    assert_eq!(
        post(
            &format!("/api/ab/peers?current=1&pageSize=100&ab={personal}"),
            &alice,
            ""
        )
        .0,
        403
    );

    // a user cannot make itself an administrator
    let (_, users) = get("/api/users?current=1&pageSize=50", &alice);
    let alice_guid = json(&users)["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["name"] == "alice")
        .unwrap()["guid"]
        .as_str()
        .unwrap()
        .to_owned();
    let promote = format!(r#"{{"uuid":"{alice_guid}","is_admin":true,"status":0}}"#);
    let _ = server.http("PUT", "/api/user", Some(&alice), &promote);
    let (_, again) = server.http(
        "POST",
        "/api/login",
        None,
        r#"{"username":"alice","password":"pw-alice-123","id":"PEER_A","uuid":"ZTJl"}"#,
    );
    assert_eq!(
        json(&again)["user"]["admin"],
        false,
        "alice promoted herself: {again}"
    );
    assert_eq!(get("/api/user-list?current=1&pageSize=10", &alice).0, 401);
}

/// Issue #110: the group sent when a user is updated was accepted and then dropped, so a user never left its group.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn an_administrator_moves_a_user_to_another_group() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    let admin = login(&server, "admin", "Hello,world!", "ADMIN");
    let group = r#"{"name":"grpA","note":"","allowed_outgoings":[],"allowed_incomings":[]}"#;
    assert_eq!(
        server.http("POST", "/api/group", Some(&admin), group).0,
        200
    );
    let body = r#"{"name":"alice","password":"pw-alice-123","confirm-password":"pw-alice-123","email":"alice@x.org","is_admin":false,"group_name":"Default"}"#;
    assert_eq!(server.http("POST", "/api/user", Some(&admin), body).0, 200);

    let group_of = |name: &str| -> String {
        let (status, users) =
            server.http("GET", "/api/users?current=1&pageSize=100", Some(&admin), "");
        assert_eq!(status, 200, "{users}");
        json(&users)["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["name"] == name)
            .unwrap_or_else(|| panic!("no user {name}: {users}"))["group_name"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let guid = {
        let (_, users) = server.http("GET", "/api/users?current=1&pageSize=100", Some(&admin), "");
        json(&users)["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["name"] == "alice")
            .unwrap()["guid"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(group_of("alice"), "Default");

    // the group is applied
    let put = |token: &str, body: &str| server.http("PUT", "/api/user", Some(token), body);
    let (status, answer) = put(
        &admin,
        &format!(r#"{{"uuid":"{guid}","group_name":"grpA"}}"#),
    );
    assert_eq!(status, 200, "{answer}");
    assert_eq!(group_of("alice"), "grpA");

    // an unknown group is refused, and the user stays where it is
    let (status, _) = put(
        &admin,
        &format!(r#"{{"uuid":"{guid}","group_name":"nope"}}"#),
    );
    assert_eq!(status, 404);
    assert_eq!(group_of("alice"), "grpA");

    // an update that changes nothing is not an SQL error
    let (status, answer) = put(&admin, &format!(r#"{{"uuid":"{guid}"}}"#));
    assert_eq!(status, 200, "{answer}");

    // other fields are still applied together with the group
    let (status, _) = put(
        &admin,
        &format!(r#"{{"uuid":"{guid}","email":"new@x.org","group_name":"Default"}}"#),
    );
    assert_eq!(status, 200);
    assert_eq!(group_of("alice"), "Default");

    // a user cannot choose its own group
    let alice = login(&server, "alice", "pw-alice-123", "ALICE");
    let (status, _) = put(
        &alice,
        &format!(r#"{{"uuid":"{guid}","group_name":"grpA"}}"#),
    );
    assert_eq!(status, 200);
    assert_eq!(group_of("alice"), "Default");
}

#[test]
fn a_failed_login_answers_a_json_error() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    let (status, body) = server.http(
        "POST",
        "/api/login",
        None,
        r#"{"username":"admin","password":"wrong","id":"E2E","uuid":"ZTJl"}"#,
    );
    assert_eq!(status, 401);
    // the clients jsonDecode this body: an empty one makes them crash
    assert!(
        json(&body)["error"].as_str().is_some_and(|e| !e.is_empty()),
        "body: {body:?}"
    );
}

#[test]
fn the_secret_key_is_generated() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    // generated at the first start, not a constant of the source
    let key = std::fs::read_to_string(server.dir.join("secret_key.txt")).unwrap();
    assert!(key.trim().len() >= 64, "secret_key.txt: {key:?}");
    assert_ne!(key.trim(), "wJq+s/xvwZjmMX3ev0p4gQTs9Ej5wt0brsk3ZGhoBTg=");
}

#[test]
fn the_probes_answer() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    for path in ["/livez", "/readyz"] {
        let (status, body) = server.http("GET", path, None, "");
        assert_eq!((status, body.as_str()), (200, "ok"), "{path}");
    }
}

#[test]
fn hbbr_answers_its_probes() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let get = |port: u16, path: &str| -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out.lines().next().unwrap_or("").to_owned()
    };
    let free = |_: ()| {
        TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    };
    let (relay, health) = (free(()), free(()));
    let dir = std::env::temp_dir().join(format!("hbbr-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_hbbr"))
        .arg(format!("--port={relay}"))
        .current_dir(&dir)
        .env("HEALTH_PORT", health.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", health)).is_err()
        || TcpStream::connect(("127.0.0.1", relay)).is_err()
    {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "hbbr did not start"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(get(health, "/livez"), "HTTP/1.1 200 OK");
    assert_eq!(get(health, "/readyz"), "HTTP/1.1 200 OK");
    assert_eq!(get(health, "/nope"), "HTTP/1.1 404 Not Found");
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Both ends of a session often reach hbbr at the same moment. Each round is one session, over its WebSocket port: over
/// TCP, hbbr takes 127.0.0.1 for its administrator.
#[test]
fn hbbr_pairs_two_ends_that_arrive_together() {
    const ROUNDS: usize = 1_000;
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    // the port and the second next one, for the WebSockets, have to be free
    let port = loop {
        let first = TcpListener::bind(("0.0.0.0", 0)).unwrap();
        let port = first.local_addr().unwrap().port();
        if port < 65_000 && TcpListener::bind(("0.0.0.0", port + 2)).is_ok() {
            break port;
        }
    };
    let dir = std::env::temp_dir().join(format!("hbbr-pairs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_hbbr"))
        .arg(format!("--port={port}"))
        .current_dir(&dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port + 2)).is_err() {
        assert!(start.elapsed() < STARTUP_TIMEOUT, "hbbr did not start");
        std::thread::sleep(Duration::from_millis(100));
    }

    let connect = || {
        let stream = TcpStream::connect(("127.0.0.1", port + 2)).unwrap();
        stream.set_nodelay(true).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let url = format!("ws://127.0.0.1:{}/", port + 2);
        tungstenite::client(url, stream).unwrap().0
    };
    let together = std::sync::Barrier::new(2);
    // the first session whose ends did not hear from each other
    let lost = (0..ROUNDS).find(|round| {
        let mut msg = RendezvousMessage::new();
        msg.set_request_relay(RequestRelay {
            uuid: format!("session {round}"),
            ..Default::default()
        });
        let request = msg.write_to_bytes().unwrap();
        let hears_the_other = |ws: &mut tungstenite::WebSocket<TcpStream>| {
            let request = tungstenite::Message::Binary(request.clone());
            let hello = tungstenite::Message::Binary(b"hello".to_vec());
            together.wait();
            ws.send(request).is_ok()
                && ws.send(hello.clone()).is_ok()
                && ws.read().is_ok_and(|m| m == hello)
        };
        let (mut a, mut b) = (connect(), connect());
        let paired = std::thread::scope(|s| {
            let other = s.spawn(|| hears_the_other(&mut b));
            hears_the_other(&mut a) & other.join().unwrap()
        });
        !paired
    });
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(lost, None);
}

// ---- the backup downloaded by an administrator (--allow-remote-backup) ----

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn the_backup_is_refused_without_the_flag() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    let admin = audit_login(&server, "admin", "Hello,world!");
    // an administrator, but the flag is not set: the endpoint does not exist
    assert_eq!(server.get_bytes("/api/backup", Some(&admin)).0, 404);
    // documented in the OpenAPI description whatever the flag is, with the 404 explained
    let (status, spec) = server.get_bytes("/openapi.json", None);
    assert_eq!(status, 200);
    let spec: serde_json::Value = serde_json::from_slice(&spec).unwrap();
    let op = &spec["paths"]["/api/backup"]["get"];
    assert_eq!(op["tags"][0], "backup", "{op}");
    assert!(op["responses"]["200"]["content"]["application/gzip"].is_object());
    assert!(op["responses"]["404"].is_object());
}

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn an_administrator_downloads_a_backup() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&["--allow-remote-backup"], &[]);
    let admin = audit_login(&server, "admin", "Hello,world!");
    let body = r#"{"name":"alice","password":"pw-alice-123","confirm-password":"pw-alice-123","email":"alice@x.org","is_admin":false,"group_name":"Default"}"#;
    assert_eq!(server.http("POST", "/api/user", Some(&admin), body).0, 200);
    let alice = audit_login(&server, "alice", "pw-alice-123");

    // neither anonymous nor a plain user
    assert_eq!(server.get_bytes("/api/backup", None).0, 401);
    assert_eq!(server.get_bytes("/api/backup", Some(&alice)).0, 401);

    let (status, bytes) = server.get_bytes("/api/backup", Some(&admin));
    assert_eq!(status, 200);
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(&bytes[..]));
    let mut files = std::collections::HashMap::new();
    for entry in archive.entries().unwrap() {
        let mut entry = entry.unwrap();
        let name = entry.path().unwrap().to_string_lossy().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        files.insert(name, data);
    }
    let db = &files["sctgdesk-backup/db_v2.sqlite3"];
    assert!(db.starts_with(b"SQLite format 3\0"), "not a SQLite file");
    // the copy is consistent: it holds the user created above, without the -wal file of the server
    assert!(
        db.windows(5).any(|w| w == b"alice"),
        "the user created before the backup is not in the copy"
    );
    assert!(files.contains_key("sctgdesk-backup/id_ed25519"));
    assert!(files.contains_key("sctgdesk-backup/id_ed25519.pub"));
    assert!(files.contains_key("sctgdesk-backup/MANIFEST.txt"));
}

// ---- the deletion of a device by an administrator ----

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn only_an_administrator_deletes_a_device() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    let admin = audit_login(&server, "admin", "Hello,world!");
    let body = r#"{"name":"alice","password":"pw-alice-123","confirm-password":"pw-alice-123","email":"alice@x.org","is_admin":false,"group_name":"Default"}"#;
    assert_eq!(server.http("POST", "/api/user", Some(&admin), body).0, 200);
    let alice = audit_login(&server, "alice", "pw-alice-123");
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect(&format!("sqlite://{}/db_v2.sqlite3", server.dir.display()))
        .await
        .expect("the database of hbbs");
    sqlx::query(
        "INSERT INTO peer (guid, id, uuid, pk, info) VALUES (randomblob(16), 'DEL1', randomblob(16), randomblob(32), '{}')",
    )
    .execute(&pool)
    .await
    .unwrap();
    // a plain user is refused and the device stays; so is an anonymous caller
    assert_eq!(
        server.http("DELETE", "/api/peers/DEL1", Some(&alice), "").0,
        403
    );
    assert_eq!(server.http("DELETE", "/api/peers/DEL1", None, "").0, 401);
    let count = || async {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM peer WHERE id = 'DEL1'")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    assert_eq!(count().await, 1);
    assert_eq!(
        server.delete_like_a_browser("/api/peers/DEL1", Some(&admin)),
        200
    );
    assert_eq!(count().await, 0);
    // a second deletion finds nothing
    assert_eq!(
        server.delete_like_a_browser("/api/peers/DEL1", Some(&admin)),
        404
    );
}

// ---- the embedded web assets are compressed ----

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn the_embedded_assets_are_served_with_or_without_gzip() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    let decompress = |bytes: &[u8]| {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(bytes)
            .read_to_end(&mut out)
            .expect("not a gzip stream");
        out
    };
    let has = |head: &str, line: &str| head.to_lowercase().contains(&line.to_lowercase());

    for path in ["/js/sctgdesk-server.min.js", "/ui/index.html"] {
        // a client that accepts gzip gets the compressed bytes as they are
        let (status, head, gz) =
            server.get_with_headers(path, "Accept-Encoding: gzip, deflate\r\n");
        assert_eq!(status, 200, "{path}");
        assert!(has(&head, "content-encoding: gzip"), "{path}: {head}");
        assert!(has(&head, "vary: accept-encoding"), "{path}: {head}");
        assert_eq!(&gz[..2], &[0x1f, 0x8b], "{path} is not gzip");
        // one that does not (or refuses it) gets the same content, decompressed
        for refusal in [
            "",
            "Accept-Encoding: identity\r\n",
            "Accept-Encoding: gzip;q=0\r\n",
        ] {
            let (status, head, plain) = server.get_with_headers(path, refusal);
            assert_eq!(status, 200, "{path} with [{refusal}]");
            assert!(
                !has(&head, "content-encoding"),
                "{path} with [{refusal}]: {head}"
            );
            assert_eq!(plain, decompress(&gz), "{path} with [{refusal}]");
        }
    }
    // the type is the one of the requested name, not of the stored .gz
    let (_, head, _) = server.get_with_headers("/js/sctgdesk-server.min.js", "");
    assert!(
        has(&head, "content-type: text/javascript")
            || has(&head, "content-type: application/javascript"),
        "{head}"
    );
    // a path of the single-page application falls back to the index
    let (status, head, _) = server.get_with_headers("/ui/some/page", "");
    assert_eq!(status, 200);
    assert!(has(&head, "content-type: text/html"), "{head}");
    // the source map is not embedded any more
    assert_eq!(
        server
            .get_with_headers("/js/sctgdesk-server.min.js.map", "")
            .0,
        404
    );
}

/// A group is deleted with a body-less DELETE (what a browser sends), an unknown group is a 404 and a group that
/// still has users is a 409: deleting it would leave those users pointing at a group that no longer exists.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn a_group_is_deleted_only_when_it_has_no_user() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    let admin = login(&server, "admin", "Hello,world!", "ADMIN");
    let group = r#"{"name":"grpDel","note":"","allowed_outgoings":[],"allowed_incomings":[]}"#;
    assert_eq!(
        server.http("POST", "/api/group", Some(&admin), group).0,
        200
    );
    let guid_of = |path: &str, name: &str| -> String {
        let (status, list) = server.http("GET", path, Some(&admin), "");
        assert_eq!(status, 200, "{list}");
        json(&list)["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["name"] == name)
            .unwrap_or_else(|| panic!("no {name}: {list}"))["guid"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let group_guid = guid_of("/api/groups?current=1&pageSize=100", "grpDel");
    let body = r#"{"name":"bob","password":"pw-bob-12345","confirm-password":"pw-bob-12345","email":"bob@x.org","is_admin":false,"group_name":"grpDel"}"#;
    assert_eq!(server.http("POST", "/api/user", Some(&admin), body).0, 200);

    let path = format!("/api/group/{group_guid}");
    // a group with a member is kept
    assert_eq!(server.delete_like_a_browser(&path, Some(&admin)), 409);
    // an anonymous caller cannot delete anything
    assert_ne!(server.delete_like_a_browser(&path, None), 200);

    // once its member left, it can go; the second attempt finds nothing
    let bob = guid_of("/api/users?current=1&pageSize=100", "bob");
    let (status, answer) = server.http(
        "PUT",
        "/api/user",
        Some(&admin),
        &format!(r#"{{"uuid":"{bob}","group_name":"Default"}}"#),
    );
    assert_eq!(status, 200, "{answer}");
    assert_eq!(server.delete_like_a_browser(&path, Some(&admin)), 200);
    assert_eq!(server.delete_like_a_browser(&path, Some(&admin)), 404);
    assert_eq!(
        server.delete_like_a_browser("/api/group/not-a-guid", Some(&admin)),
        404
    );
}

/// The server accepts the uuid of a device as proof of being that device (`/api/sysinfo`, `/api/heartbeat`,
/// `RegisterPk`). Before the fix `GET /api/peers` gave it to every user who could see the device.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn the_uuid_of_a_device_is_not_given_to_any_user() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    let admin = login(&server, "admin", "Hello,world!", "ADMIN");
    for user in ["alice", "bob"] {
        let body = format!(
            r#"{{"name":"{user}","password":"pw-{user}-123","confirm-password":"pw-{user}-123","email":"{user}@x.org","is_admin":false,"group_name":"Default"}}"#
        );
        assert_eq!(server.http("POST", "/api/user", Some(&admin), &body).0, 200);
    }
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect(&format!("sqlite://{}/db_v2.sqlite3", server.dir.display()))
        .await
        .expect("the database of hbbs");
    // "dXVpZC1h" is the base64 of "uuid-a", which is how a client sends it
    sqlx::query(
        "INSERT INTO peer (guid, id, uuid, pk, info) VALUES (randomblob(16), 'PEER_A', CAST('uuid-a' AS BLOB), randomblob(32), '{}')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let alice = login(&server, "alice", "pw-alice-123", "PEER_A");
    let bob = login(&server, "bob", "pw-bob-123", "");

    // the reports of the device still work, and the uuid stays in the stored record
    let sysinfo = r#"{"cpu":"cpu-a","hostname":"host-a","id":"PEER_A","memory":"8GB","os":"linux / Ubuntu","username":"user-a","uuid":"dXVpZC1h","version":"1.5.5"}"#;
    let (status, answer) = server.http("POST", "/api/sysinfo", None, sysinfo);
    assert_eq!((status, answer.as_str()), (200, "SYSINFO_UPDATED"));
    let last_online = || async {
        sqlx::query_scalar::<_, String>("SELECT last_online FROM peer WHERE id = 'PEER_A'")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let before = last_online().await;
    let heartbeat = r#"{"id":"PEER_A","modified_at":0,"uuid":"dXVpZC1h","ver":1005005}"#;
    assert_eq!(
        server.http("POST", "/api/heartbeat", None, heartbeat).0,
        200
    );
    assert_ne!(last_online().await, before);
    let stored: String = sqlx::query_scalar("SELECT info FROM peer WHERE id = 'PEER_A'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(json(&stored)["uuid"], "dXVpZC1h");

    // bob sees the device of alice, who is in his group
    for (user, token) in [("alice", &alice), ("bob", &bob), ("admin", &admin)] {
        let (status, body) = server.http("GET", "/api/peers", Some(token), "");
        assert_eq!(status, 200, "{user}: {body}");
        let peers = json(&body);
        assert_eq!(names(&peers, "id"), ["PEER_A"], "{user}: {body}");
        let info = &peers["data"][0]["info"];
        assert!(info.get("uuid").is_none(), "{user}: {body}");
        assert!(!body.contains("dXVpZC1h"), "{user}: {body}");
        for (field, value) in [
            ("cpu", "cpu-a"),
            ("hostname", "host-a"),
            ("id", "PEER_A"),
            ("memory", "8GB"),
            ("os", "linux / Ubuntu"),
            ("username", "user-a"),
            ("version", "1.5.5"),
        ] {
            assert_eq!(info[field], value, "{user}: {field}");
        }
    }
}

/// The guid of a user, as an administrator reads it.
fn guid_of(server: &Server, admin: &str, name: &str) -> String {
    let (status, users) = server.http(
        "GET",
        "/api/user-list?current=1&pageSize=100",
        Some(admin),
        "",
    );
    assert_eq!(status, 200, "{users}");
    json(&users)["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["name"] == name)
        .unwrap_or_else(|| panic!("no user {name}: {users}"))["guid"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn add_user(server: &Server, admin: &str, name: &str, is_admin: bool) {
    let body = format!(
        r#"{{"name":"{name}","password":"pw-{name}-123","confirm-password":"pw-{name}-123","email":"{name}@x.org","is_admin":{is_admin},"group_name":"Default"}}"#
    );
    let (status, answer) = server.http("POST", "/api/user", Some(admin), &body);
    assert_eq!(status, 200, "{answer}");
}

/// The rights of a session were read once, at the login: a disabled, demoted or deleted user kept them until the
/// server restarted.
#[test]
fn disabling_demoting_or_deleting_a_user_applies_at_once() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    let admin = login(&server, "admin", "Hello,world!", "ADMIN");
    for (name, is_admin) in [("bob", true), ("alice", false), ("carol", false)] {
        add_user(&server, &admin, name, is_admin);
    }
    let session = |name: &str| login(&server, name, &format!("pw-{name}-123"), name);
    let (bob, alice, carol) = (session("bob"), session("alice"), session("carol"));
    let logged_in = |token: &str| server.post_with_bearer("/api/currentUser", token);
    let admin_page = |token: &str| {
        server
            .http(
                "GET",
                "/api/user-list?current=1&pageSize=10",
                Some(token),
                "",
            )
            .0
    };
    let put = |body: String| {
        let (status, answer) = server.http("PUT", "/api/user", Some(&admin), &body);
        assert_eq!(status, 200, "{answer}");
    };
    let mut failures = Vec::new();
    let mut check = |what: &str, got: u16, expected: u16| {
        if got != expected {
            failures.push(format!("{what}: {got} instead of {expected}"));
        }
    };

    // demoted: still logged in, no longer an administrator
    let guid = guid_of(&server, &admin, "bob");
    check("bob, administrator", admin_page(&bob), 200);
    put(format!(r#"{{"uuid":"{guid}","is_admin":false}}"#));
    check("bob, demoted, on an admin route", admin_page(&bob), 401);
    check("bob, demoted, still logged in", logged_in(&bob), 200);
    put(format!(r#"{{"uuid":"{guid}","is_admin":true}}"#));
    check("bob, promoted again", admin_page(&bob), 200);

    // disabled: logged out, and enabling the account again does not revive the old session
    let guid = guid_of(&server, &admin, "alice");
    check("alice, active", logged_in(&alice), 200);
    // the flag is the one the console sends: `disable` holds the new *active* state
    let set_active = |active: bool| {
        let body = format!(r#"{{"rows":["{guid}"],"disable":{active}}}"#);
        let (status, answer) = server.http("POST", "/api/enable-users", Some(&admin), &body);
        assert_eq!((status, &json(&answer)["msg"]), (200, &"success".into()));
    };
    set_active(false);
    check("alice, disabled", logged_in(&alice), 401);
    set_active(true);
    check("alice, enabled again, old session", logged_in(&alice), 401);
    let alice = session("alice");
    check("alice, enabled again, new session", logged_in(&alice), 200);
    put(format!(r#"{{"uuid":"{guid}","status":0}}"#));
    check("alice, disabled by an update", logged_in(&alice), 401);

    // deleted
    let guid = guid_of(&server, &admin, "carol");
    check("carol, active", logged_in(&carol), 200);
    let (status, answer) = server.http(
        "DELETE",
        "/api/user",
        Some(&admin),
        &format!(r#"{{"rows":["{guid}"]}}"#),
    );
    assert_eq!((status, &json(&answer)["total"]), (200, &1.into()));
    check("carol, deleted", logged_in(&carol), 401);

    check("the administrator", admin_page(&admin), 200);
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The default administrator was inserted at every start if missing: deleting it brought it back at the next restart,
/// with its public password.
#[test]
fn a_deleted_default_admin_does_not_come_back() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut server = Server::start(&[], &[]);
    let admin = login(&server, "admin", "Hello,world!", "ADMIN");
    add_user(&server, &admin, "root2", true);
    let root2 = login(&server, "root2", "pw-root2-123", "ROOT2");
    let delete = |server: &Server, name: &str| {
        let body = format!(r#"{{"rows":["{}"]}}"#, guid_of(server, &root2, name));
        let (status, answer) = server.http("DELETE", "/api/user", Some(&root2), &body);
        assert_eq!(status, 200, "{answer}");
        json(&answer)
    };
    assert_eq!(delete(&server, "admin")["total"], 1);

    let default_login =
        r#"{"username":"admin","password":"Hello,world!","id":"E2E","uuid":"ZTJl"}"#;
    assert_eq!(
        server.http("POST", "/api/login", None, default_login).0,
        401
    );
    server.restart(&[]);
    assert_eq!(
        server.http("POST", "/api/login", None, default_login).0,
        401,
        "the default administrator is back with its default password"
    );
    assert_eq!(
        server.post_with_bearer("/api/currentUser", &admin),
        401,
        "the session of the deleted administrator is back"
    );

    // nothing recreates an administrator any more, so the last one cannot be deleted
    let answer = delete(&server, "root2");
    assert_eq!(answer["total"], 0, "{answer}");
    // the console compares this text to explain the refusal (UsersCard.vue)
    assert_eq!(
        answer["msg"], "error: The last active administrator must be kept",
        "{answer}"
    );
    login(&server, "root2", "pw-root2-123", "ROOT2");
}

/// Writes a device in the database of the server, with the uuid `uuid-a` (`dXVpZC1h` as the clients send it).
async fn insert_devices(server: &Server, ids: &[&str]) -> sqlx::SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect(&format!("sqlite://{}/db_v2.sqlite3", server.dir.display()))
        .await
        .expect("the database of hbbs");
    for id in ids {
        sqlx::query(
            "INSERT INTO peer (guid, id, uuid, pk, info) VALUES (randomblob(16), ?, CAST('uuid-a' AS BLOB), randomblob(32), '{}')",
        )
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    }
    pool
}

/// A machine keeps its uuid when its id changes: a report used to change every device with this uuid, whatever the id,
/// and a report without uuid made the handler panic.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn a_device_report_needs_both_its_id_and_its_uuid() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    let pool = insert_devices(&server, &["OLD_ID", "NEW_ID"]).await;
    let sysinfo = |id: &str, uuid: &str| {
        let body = format!(r#"{{"id":"{id}","hostname":"host-{id}"{uuid}}}"#);
        server.http("POST", "/api/sysinfo", None, &body)
    };
    let not_found = (200, "ID_NOT_FOUND".to_owned());
    assert_eq!(sysinfo("NOBODY", r#","uuid":"dXVpZC1h""#), not_found);
    assert_eq!(sysinfo("NEW_ID", r#","uuid":"b3RoZXI=""#), not_found);
    assert_eq!(sysinfo("NEW_ID", r#","uuid":"%%%""#), not_found);
    assert_eq!(sysinfo("NEW_ID", ""), not_found);
    assert_eq!(
        sysinfo("NEW_ID", r#","uuid":"dXVpZC1h""#),
        (200, "SYSINFO_UPDATED".to_owned())
    );
    let heartbeat = r#"{"id":"NEW_ID","modified_at":0,"uuid":"dXVpZC1h","ver":1005005}"#;
    assert_eq!(
        server.http("POST", "/api/heartbeat", None, heartbeat).0,
        200
    );

    let rows: Vec<(String, String, bool)> =
        sqlx::query_as("SELECT id, info, last_online > '2020-01-01' FROM peer ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    let (new, old) = (&rows[0], &rows[1]);
    assert_eq!(json(&new.1)["hostname"], "host-NEW_ID");
    assert!(new.2, "the device that reports is online");
    assert_eq!((old.1.as_str(), old.2), ("{}", false), "the former id");
}

/// With `RUST_LOG=debug` the log held the passwords, the tokens, the uuids of the devices and the address books.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn the_debug_log_holds_no_secret() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[("RUST_LOG", "debug")]);
    insert_devices(&server, &["PEER_A"]).await;
    // not the default administrator: its password is public, and in the SQL of the migrations
    let admin = login(&server, "admin", "Hello,world!", "ADMIN");
    add_user(&server, &admin, "alice", false);
    let body = r#"{"username":"alice","password":"pw-alice-123","id":"PEER_A","uuid":"dXVpZC1h"}"#;
    let (status, answer) = server.http("POST", "/api/login", None, body);
    assert_eq!(status, 200, "{answer}");
    let token = json(&answer)["access_token"].as_str().unwrap().to_owned();
    let device = r#"{"id":"PEER_A","uuid":"dXVpZC1h"}"#;
    let post = |path: &str, body: &str| server.http("POST", path, Some(&token), body).0;
    assert_eq!(post("/api/currentUser", device), 200);
    assert_eq!(
        post(
            "/api/heartbeat",
            r#"{"id":"PEER_A","modified_at":0,"uuid":"dXVpZC1h","ver":1}"#
        ),
        200
    );
    assert_eq!(post("/api/sysinfo", device), 200);
    assert_eq!(
        post(
            "/api/ab",
            r#"{"data":"{\"peers\":[{\"id\":\"1\",\"password\":\"ab-secret\"}]}"}"#
        ),
        200
    );
    server.http(
        "POST",
        "/api/oidc/auth",
        Some(&token),
        r#"{"op":"github","id":"PEER_A","uuid":"dXVpZC1h"}"#,
    );
    server.http(
        "GET",
        "/api/oidc/auth-query?code=oidc-secret&id=PEER_A&uuid=dXVpZC1h",
        None,
        "",
    );
    // a login without `uuid` is refused before the handler, by Rocket, which quotes the body
    let incomplete = r#"{"username":"alice","password":"pw-alice-123","id":"PEER_A"}"#;
    assert_eq!(server.http("POST", "/api/login", None, incomplete).0, 422);
    assert_eq!(post("/api/logout", device), 200);

    // the last request is in the log: so are the others
    assert!(!server.log_lines("logout on the device", 1).is_empty());
    let log = std::fs::read_to_string(server.dir.join("hbbs.log")).unwrap();
    assert!(
        log.contains("login: \"alice\""),
        "the login itself is logged"
    );
    let uuid_bytes = format!("{:?}", b"uuid-a".to_vec());
    for secret in [
        "pw-alice-123",
        &token,
        "dXVpZC1h",
        "uuid-a",
        &uuid_bytes,
        "ab-secret",
        "oidc-secret",
    ] {
        let lines: Vec<_> = log.lines().filter(|l| l.contains(secret)).collect();
        assert!(lines.is_empty(), "{secret:?} is in the log: {lines:#?}");
    }
}

/// Registers a device through the WebSocket port with a forged `X-Real-IP`, and returns the address that hbbs stored.
async fn address_registered_with_a_header(server: &Server, id: &str) -> String {
    use hbb_common::futures::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message as WsMessage};
    let mut request = "ws://127.0.0.1:21118".into_client_request().unwrap();
    request
        .headers_mut()
        .insert("X-Real-IP", "203.0.113.7".parse().unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    let mut msg = RendezvousMessage::new();
    msg.set_register_pk(RegisterPk {
        id: id.into(),
        uuid: "uuid-ws".into(),
        pk: "pk".into(),
        ..Default::default()
    });
    ws.send(WsMessage::Binary(msg.write_to_bytes().unwrap()))
        .await
        .unwrap();
    // the answer to the registration, after the messages of the key exchange if there are any
    let _ = timeout(5_000, async {
        while let Some(Ok(WsMessage::Binary(bytes))) = ws.next().await {
            let answer = RendezvousMessage::parse_from_bytes(&bytes).unwrap();
            if let Some(rendezvous_message::Union::RegisterPkResponse(r)) = answer.union {
                assert_eq!(r.result, register_pk_response::Result::OK.into());
                return;
            }
        }
    })
    .await;
    let pool = insert_devices(server, &[]).await;
    let info: String = sqlx::query_scalar("SELECT info FROM peer WHERE id = ?")
        .bind(id)
        .fetch_one(&pool)
        .await
        .expect("the device is registered");
    json(&info)["ip"].as_str().unwrap().to_owned()
}

/// Any client could write `X-Real-IP` and choose its address, which protects the key of a device.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn the_address_in_a_header_is_only_read_from_a_trusted_proxy() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    {
        let server = Server::start(&[], &[]);
        let ip = address_registered_with_a_header(&server, "DEVICE_WS").await;
        assert!(ip.ends_with("127.0.0.1"), "{ip}");
        assert_eq!(server.log_lines("TRUSTED_PROXIES", 1).len(), 1);
    }
    let server = Server::start(&[], &[("TRUSTED_PROXIES", "127.0.0.1")]);
    let ip = address_registered_with_a_header(&server, "DEVICE_WS").await;
    assert!(ip.ends_with("203.0.113.7"), "{ip}");
}

// ---- "Change ID" of the client ----

/// Registers a device over UDP, or sends any other `RegisterPk` that way.
fn register_pk_over_udp(rk: RegisterPk) -> register_pk_response::Result {
    let mut msg = RendezvousMessage::new();
    msg.set_register_pk(rk);
    let socket = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    socket
        .send_to(
            &msg.write_to_bytes().unwrap(),
            ("127.0.0.1", RENDEZVOUS_PORT),
        )
        .unwrap();
    let mut buf = [0u8; 1500];
    let n = socket.recv(&mut buf).expect("no answer over UDP");
    register_pk_result(&buf[..n]).expect("not a RegisterPkResponse")
}

/// Sends a `RegisterPk` over TCP as `check_id` of the client does: the key exchange offered by the server is skipped.
async fn register_pk_over_tcp(rk: RegisterPk) -> register_pk_response::Result {
    let mut conn =
        socket_client::connect_tcp(format!("127.0.0.1:{RENDEZVOUS_PORT}"), CONNECT_TIMEOUT)
            .await
            .unwrap();
    let mut msg = RendezvousMessage::new();
    msg.set_register_pk(rk);
    conn.send(&msg).await.unwrap();
    for _ in 0..2 {
        let answer = conn.next_timeout(5_000).await.expect("no answer").unwrap();
        if let Some(result) = register_pk_result(&answer) {
            return result;
        }
    }
    panic!("no RegisterPkResponse");
}

/// Sends a `RegisterPk` to the WebSocket port, as a reverse proxy that forwards a client at `real_ip` does.
fn register_pk_over_ws(rk: RegisterPk, real_ip: &str) -> register_pk_response::Result {
    use tungstenite::{client::IntoClientRequest, Message as WsMessage};
    let mut request = "ws://127.0.0.1:21118".into_client_request().unwrap();
    request
        .headers_mut()
        .insert("X-Real-IP", real_ip.parse().unwrap());
    let stream = TcpStream::connect(("127.0.0.1", 21118)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let (mut ws, _) = tungstenite::client(request, stream).unwrap();
    let mut msg = RendezvousMessage::new();
    msg.set_register_pk(rk);
    ws.send(WsMessage::Binary(msg.write_to_bytes().unwrap()))
        .unwrap();
    let answer = ws.read().expect("no answer").into_data();
    register_pk_result(&answer).expect("not a RegisterPkResponse")
}

fn register_pk_result(bytes: &[u8]) -> Option<register_pk_response::Result> {
    match RendezvousMessage::parse_from_bytes(bytes).unwrap().union {
        Some(rendezvous_message::Union::RegisterPkResponse(r)) => {
            Some(r.result.enum_value().unwrap())
        }
        Some(rendezvous_message::Union::KeyExchange(_)) => None,
        other => panic!("unexpected answer {other:?}"),
    }
}

fn registration(id: &str, uuid: &str, pk: &str) -> RegisterPk {
    RegisterPk {
        id: id.into(),
        uuid: uuid.to_owned().into(),
        pk: pk.to_owned().into(),
        ..Default::default()
    }
}

/// What the client sends: no pk.
fn id_change(old_id: &str, id: &str, uuid: &str) -> RegisterPk {
    RegisterPk {
        old_id: old_id.into(),
        ..registration(id, uuid, "")
    }
}

type PeerRow = (Vec<u8>, Vec<u8>, Vec<u8>, Option<Vec<u8>>);

async fn peer_row(pool: &sqlx::SqlitePool, id: &str) -> Option<PeerRow> {
    sqlx::query_as(r#"SELECT guid, uuid, pk, "user" FROM peer WHERE id = ?"#)
        .bind(id)
        .fetch_optional(pool)
        .await
        .unwrap()
}

async fn hbbs_database(server: &Server) -> sqlx::SqlitePool {
    sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect(&format!("sqlite://{}/db_v2.sqlite3", server.dir.display()))
        .await
        .expect("the database of hbbs")
}

/// Before the fix the server refused the request for its missing pk, and the client showed "Invalid format".
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn a_device_changes_its_id_and_keeps_its_record() {
    use register_pk_response::Result::*;
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut server = Server::start(&[], &[]);
    let pool = hbbs_database(&server).await;
    assert_eq!(
        register_pk_over_udp(registration("111111111", "uuid-a", "pk-a")),
        OK
    );
    sqlx::query(r#"UPDATE peer SET "user" = (SELECT guid FROM "user" WHERE name = 'admin') WHERE id = '111111111'"#)
        .execute(&pool)
        .await
        .unwrap();
    let before = peer_row(&pool, "111111111").await.expect("registered");
    assert!(before.3.is_some(), "the device has an owner");

    assert_eq!(
        register_pk_over_tcp(id_change("111111111", "office-pc", "uuid-a")).await,
        OK
    );
    assert_eq!(peer_row(&pool, "office-pc").await, Some(before.clone()));
    assert_eq!(peer_row(&pool, "111111111").await, None);
    // in memory too: the old id is unknown, the new one belongs to the device
    assert_eq!(
        register_pk_over_tcp(id_change("111111111", "other-pc", "uuid-a")).await,
        UUID_MISMATCH
    );
    assert_eq!(
        register_pk_over_udp(registration("office-pc", "uuid-b", "pk-b")),
        UUID_MISMATCH
    );
    assert_eq!(
        register_pk_over_udp(registration("office-pc", "uuid-a", "pk-a")),
        OK
    );

    // the peers are read from the database again
    server.restart(&[]);
    assert_eq!(
        register_pk_over_tcp(id_change("office-pc", "home-pc", "uuid-a")).await,
        OK
    );
    assert_eq!(peer_row(&pool, "home-pc").await, Some(before));
    assert_eq!(peer_row(&pool, "office-pc").await, None);
}

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn an_id_change_is_refused_without_changing_anything() {
    use register_pk_response::Result::*;
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], &[]);
    let pool = hbbs_database(&server).await;
    for (id, uuid, pk) in [
        ("111111111", "uuid-a", "pk-a"),
        ("222222222", "uuid-b", "pk-b"),
        ("333333333", "uuid-c", "pk-c"),
    ] {
        assert_eq!(register_pk_over_udp(registration(id, uuid, pk)), OK);
    }
    for (old_id, id, uuid, expected) in [
        ("111111111", "office-pc", "uuid-b", UUID_MISMATCH),
        ("999999999", "office-pc", "uuid-a", UUID_MISMATCH),
        ("111111111", "222222222", "uuid-a", INVALID_ID_FORMAT),
        ("111111111", "short", "uuid-a", INVALID_ID_FORMAT),
        ("111111111", "office pc", "uuid-a", INVALID_ID_FORMAT),
        (
            "111111111",
            "seventeen-letters",
            "uuid-a",
            INVALID_ID_FORMAT,
        ),
        ("111111111", "office-pc", "", INVALID_ID_FORMAT),
        ("222222222", "office-pc", "uuid-b", OK),
        ("111111111", "office-pc", "uuid-a", ID_EXISTS),
    ] {
        assert_eq!(
            register_pk_over_tcp(id_change(old_id, id, uuid)).await,
            expected,
            "{old_id} -> {id} with {uuid:?}"
        );
    }
    assert!(peer_row(&pool, "111111111").await.is_some());

    // the registration was the first request of this device within 6 s, two more are allowed
    for (id, expected) in [
        ("laptop-1", OK),
        ("laptop-2", OK),
        ("laptop-3", TOO_FREQUENT),
    ] {
        let old_id = match id {
            "laptop-1" => "333333333",
            "laptop-2" => "laptop-1",
            _ => "laptop-2",
        };
        assert_eq!(
            register_pk_over_tcp(id_change(old_id, id, "uuid-c")).await,
            expected,
            "{old_id} -> {id}"
        );
    }
    assert!(peer_row(&pool, "laptop-2").await.is_some());

    // as before: a registration needs a pk, and old_id means nothing over UDP
    assert_eq!(
        register_pk_over_tcp(registration("office-tv", "uuid-d", "")).await,
        INVALID_ID_FORMAT
    );
    assert_eq!(
        register_pk_over_tcp(registration("office-tv", "uuid-d", "pk-d")).await,
        OK
    );
    assert_eq!(
        register_pk_over_udp(id_change("office-tv", "living-room", "uuid-d")),
        INVALID_ID_FORMAT
    );
    assert!(peer_row(&pool, "office-tv").await.is_some());
}

/// There is no pk in the request, so the uuid is only accepted from the address the device registered from.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn an_id_change_is_refused_from_another_address() {
    use register_pk_response::Result::*;
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    // the header is only read from a trusted proxy
    let mut server = Server::start(&[], &[("TRUSTED_PROXIES", "127.0.0.1")]);
    let pool = hbbs_database(&server).await;
    assert_eq!(
        register_pk_over_udp(registration("111111111", "uuid-a", "pk-a")),
        OK
    );
    let before = peer_row(&pool, "111111111").await.expect("registered");
    for other_ip in ["203.0.113.7", "2001:db8::7"] {
        assert_eq!(
            register_pk_over_ws(id_change("111111111", "office-pc", "uuid-a"), other_ip),
            UUID_MISMATCH,
            "from {other_ip}"
        );
    }
    assert_eq!(peer_row(&pool, "111111111").await, Some(before.clone()));
    assert_eq!(peer_row(&pool, "office-pc").await, None);

    // the same address in both notations: the UDP listener stored ::ffff:127.0.0.1
    let stored: String =
        sqlx::query_scalar("SELECT json_extract(info, '$.ip') FROM peer WHERE id = '111111111'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, "::ffff:127.0.0.1");
    assert_eq!(
        register_pk_over_ws(id_change("111111111", "office-pc", "uuid-a"), "127.0.0.1"),
        OK
    );
    assert_eq!(peer_row(&pool, "office-pc").await, Some(before.clone()));

    // a device without a stored address has to register first
    sqlx::query("UPDATE peer SET info = '{}' WHERE id = 'office-pc'")
        .execute(&pool)
        .await
        .unwrap();
    server.restart(&[]);
    assert_eq!(
        register_pk_over_tcp(id_change("office-pc", "home-pc", "uuid-a")).await,
        UUID_MISMATCH
    );
    assert_eq!(
        register_pk_over_udp(registration("office-pc", "uuid-a", "pk-a")),
        OK
    );
    assert_eq!(
        register_pk_over_tcp(id_change("office-pc", "home-pc", "uuid-a")).await,
        OK
    );
    assert_eq!(peer_row(&pool, "home-pc").await, Some(before));
}

// ---- devices that registered over WebSocket ("Use WebSocket" in the client) ----

/// `ws_connect` names its client as a proxy does, which is only read from a trusted one.
const BEHIND_A_PROXY: &[(&str, &str)] = &[("TRUSTED_PROXIES", "127.0.0.1")];

type WsConn = tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>;

/// A WebSocket to hbbs, as the reverse proxy opens it for a client at `ip`.
fn ws_connect(ip: &str) -> WsConn {
    use tungstenite::client::IntoClientRequest;
    let mut request = "ws://127.0.0.1:21118/".into_client_request().unwrap();
    request
        .headers_mut()
        .insert("X-Real-IP", ip.parse().unwrap());
    let (ws, _) = tungstenite::connect(request).unwrap();
    ws
}

fn ws_send(ws: &mut WsConn, msg: &RendezvousMessage) {
    let bytes = msg.write_to_bytes().unwrap();
    ws.send(tungstenite::Message::Binary(bytes)).unwrap();
}

/// The next message within `secs`, answering the heartbeats as the client does. None: closed or nothing.
fn ws_next(ws: &mut WsConn, secs: u64) -> Option<rendezvous_message::Union> {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        let left = end.checked_duration_since(Instant::now())?;
        if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws.get_mut() {
            s.set_read_timeout(Some(left.max(Duration::from_millis(1))))
                .unwrap();
        }
        match ws.read() {
            Ok(tungstenite::Message::Binary(b)) if b.is_empty() => {
                ws.send(tungstenite::Message::Binary(b)).unwrap();
            }
            Ok(tungstenite::Message::Binary(b)) => {
                return RendezvousMessage::parse_from_bytes(&b).unwrap().union;
            }
            _ => return None,
        }
    }
}

fn is_closed(ws: &mut WsConn, secs: u64) -> bool {
    let start = Instant::now();
    ws_next(ws, secs).is_none() && start.elapsed() < Duration::from_secs(secs)
}

fn register_pk_msg(id: &str, uuid: &str, pk: &str) -> RendezvousMessage {
    let mut msg = RendezvousMessage::new();
    msg.set_register_pk(RegisterPk {
        id: id.into(),
        uuid: uuid.to_owned().into(),
        pk: pk.to_owned().into(),
        ..Default::default()
    });
    msg
}

/// What `start_tcp` of the client sends: a RegisterPk per connection, never a RegisterPeer.
fn ws_register(ip: &str, id: &str, uuid: &str) -> (WsConn, register_pk_response::Result) {
    let mut ws = ws_connect(ip);
    ws_send(&mut ws, &register_pk_msg(id, uuid, &format!("pk-{uuid}")));
    match ws_next(&mut ws, 5) {
        Some(rendezvous_message::Union::RegisterPkResponse(r)) => {
            let result = r.result.enum_value().unwrap();
            (ws, result)
        }
        other => panic!("expected a RegisterPkResponse, got {other:?}"),
    }
}

fn udp_ask(socket: &std::net::UdpSocket, msg: &RendezvousMessage) -> rendezvous_message::Union {
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    socket
        .send_to(
            &msg.write_to_bytes().unwrap(),
            ("127.0.0.1", RENDEZVOUS_PORT),
        )
        .unwrap();
    udp_next(socket)
}

fn udp_next(socket: &std::net::UdpSocket) -> rendezvous_message::Union {
    let mut buf = [0u8; 1500];
    let n = socket.recv(&mut buf).expect("nothing over UDP");
    RendezvousMessage::parse_from_bytes(&buf[..n])
        .unwrap()
        .union
        .unwrap()
}

fn register_peer_msg(id: &str) -> RendezvousMessage {
    let mut msg = RendezvousMessage::new();
    msg.set_register_peer(RegisterPeer {
        id: id.into(),
        ..Default::default()
    });
    msg
}

fn punch_hole_msg(id: &str, key: &str) -> RendezvousMessage {
    let mut msg = RendezvousMessage::new();
    msg.set_punch_hole_request(PunchHoleRequest {
        id: id.into(),
        licence_key: key.into(),
        ..Default::default()
    });
    msg
}

/// What the client answers to a PunchHole when it uses WebSocket, on a connection of its own.
fn relay_response(id: &str, uuid: &str, to: &PunchHole) -> RendezvousMessage {
    let mut rr = RelayResponse {
        socket_addr: to.socket_addr.clone(),
        uuid: uuid.into(),
        relay_server: "relay.example.org".into(),
        version: "1.5.5".into(),
        ..Default::default()
    };
    rr.set_id(id.into());
    let mut msg = RendezvousMessage::new();
    msg.set_relay_response(rr);
    msg
}

fn expect_punch_hole(got: Option<rendezvous_message::Union>) -> PunchHole {
    match got {
        Some(rendezvous_message::Union::PunchHole(ph)) => ph,
        other => panic!("expected a PunchHole, got {other:?}"),
    }
}

/// Asks on the WebSocket port, as a client with "Use WebSocket" does for its list of devices.
fn online(ids: &[&str]) -> Vec<bool> {
    let mut msg = RendezvousMessage::new();
    msg.set_online_request(OnlineRequest {
        id: "asking".into(),
        peers: ids.iter().map(|id| id.to_string()).collect(),
        ..Default::default()
    });
    let mut ws = ws_connect("198.51.100.200");
    ws_send(&mut ws, &msg);
    match ws_next(&mut ws, 5) {
        Some(rendezvous_message::Union::OnlineResponse(r)) => (0..ids.len())
            .map(|i| r.states[i / 8] & (1 << (7 - i % 8)) != 0)
            .collect(),
        other => panic!("expected an OnlineResponse, got {other:?}"),
    }
}

/// A device that uses WebSocket could register but was never reached: hbbs wrote to it over UDP.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn a_device_on_websocket_is_reached_from_tcp_and_websocket() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], BEHIND_A_PROXY);
    let key = server.public_key();
    let (mut device, result) = ws_register("203.0.113.7", "111111111", "uuid-a");
    assert_eq!(result, register_pk_response::Result::OK);
    assert_eq!(online(&["111111111", "222222222"]), [true, false]);

    // from TCP
    let mut controller = connect_and_exchange_keys(&key).await.unwrap();
    controller
        .send(&punch_hole_msg("111111111", &key))
        .await
        .unwrap();
    let ph = expect_punch_hole(ws_next(&mut device, 5));
    let mut answer = ws_connect("203.0.113.7");
    ws_send(&mut answer, &relay_response("111111111", "session-1", &ph));
    let got = controller
        .next_timeout(5_000)
        .await
        .expect("no answer")
        .unwrap();
    match RendezvousMessage::parse_from_bytes(&got).unwrap().union {
        Some(rendezvous_message::Union::RelayResponse(rr)) => assert_eq!(rr.uuid, "session-1"),
        other => panic!("expected a RelayResponse, got {other:?}"),
    }

    // two controllers on WebSocket behind one address, at the same time: each gets its own answer
    let mut first = ws_connect("198.51.100.9");
    let mut second = ws_connect("198.51.100.9");
    ws_send(&mut first, &punch_hole_msg("111111111", &key));
    let for_first = expect_punch_hole(ws_next(&mut device, 5));
    ws_send(&mut second, &punch_hole_msg("111111111", &key));
    let for_second = expect_punch_hole(ws_next(&mut device, 5));
    for (ph, session) in [(&for_first, "session-2"), (&for_second, "session-3")] {
        let mut answer = ws_connect("203.0.113.7");
        ws_send(&mut answer, &relay_response("111111111", session, ph));
    }
    for (controller, session) in [(&mut first, "session-2"), (&mut second, "session-3")] {
        match ws_next(controller, 5) {
            Some(rendezvous_message::Union::RelayResponse(rr)) => assert_eq!(rr.uuid, session),
            other => panic!("expected a RelayResponse, got {other:?}"),
        }
    }

    // the other message a controller has forwarded to a device
    let mut msg = RendezvousMessage::new();
    msg.set_request_relay(RequestRelay {
        id: "111111111".into(),
        uuid: "session-4".into(),
        ..Default::default()
    });
    ws_send(&mut ws_connect("198.51.100.9"), &msg);
    match ws_next(&mut device, 5) {
        Some(rendezvous_message::Union::RequestRelay(rf)) => assert_eq!(rf.uuid, "session-4"),
        other => panic!("expected a RequestRelay, got {other:?}"),
    }

    // a wrong key is refused before the device hears of it
    let mut stranger = ws_connect("198.51.100.10");
    ws_send(&mut stranger, &punch_hole_msg("111111111", "wrong"));
    match ws_next(&mut stranger, 5) {
        Some(rendezvous_message::Union::PunchHoleResponse(r)) => assert_eq!(
            r.failure.enum_value().unwrap(),
            punch_hole_response::Failure::LICENSE_MISMATCH
        ),
        other => panic!("expected a PunchHoleResponse, got {other:?}"),
    }
    assert!(ws_next(&mut device, 1).is_none());

    drop(device);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(online(&["111111111"]), [false]);
}

/// The same with "Disable UDP" in the client: the connection is encrypted.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn a_device_on_tcp_is_reached() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], BEHIND_A_PROXY);
    let key = server.public_key();
    let mut device = connect_and_exchange_keys(&key).await.unwrap();
    device
        .send(&register_pk_msg("111111111", "uuid-a", "pk-a"))
        .await
        .unwrap();
    device
        .next_timeout(5_000)
        .await
        .expect("no answer")
        .unwrap();
    let mut controller = ws_connect("198.51.100.9");
    ws_send(&mut controller, &punch_hole_msg("111111111", &key));
    let got = device
        .next_timeout(5_000)
        .await
        .expect("no PunchHole")
        .unwrap();
    expect_punch_hole(RendezvousMessage::parse_from_bytes(&got).unwrap().union);
    // the heartbeat is an empty frame outside the encryption
    let got = device
        .next_timeout(20_000)
        .await
        .expect("no heartbeat")
        .unwrap();
    assert!(got.is_empty());
}

#[test]
fn a_device_moves_between_connections_and_udp() {
    use register_pk_response::Result::{OK, UUID_MISMATCH};
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], BEHIND_A_PROXY);
    let key = server.public_key();
    let id = "111111111";
    let (mut old, result) = ws_register("127.0.0.1", id, "uuid-a");
    assert_eq!(result, OK);

    // only who has the uuid takes the place of a connection
    assert_eq!(ws_register("127.0.0.1", id, "uuid-b").1, UUID_MISMATCH);
    let mut controller = ws_connect("198.51.100.9");
    ws_send(&mut controller, &punch_hole_msg(id, &key));
    expect_punch_hole(ws_next(&mut old, 5));

    // the device connects again: the old connection is closed, and its end does not take the new one down
    let (mut new, result) = ws_register("127.0.0.1", id, "uuid-a");
    assert_eq!(result, OK);
    assert!(is_closed(&mut old, 5));
    assert_eq!(online(&[id]), [true]);
    let mut controller = ws_connect("198.51.100.9");
    ws_send(&mut controller, &punch_hole_msg(id, &key));
    expect_punch_hole(ws_next(&mut new, 5));

    // to UDP: a RegisterPeer is asked for the key and changes nothing by itself
    let udp = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    match udp_ask(&udp, &register_peer_msg(id)) {
        rendezvous_message::Union::RegisterPeerResponse(r) => assert!(r.request_pk),
        other => panic!("expected a RegisterPeerResponse, got {other:?}"),
    }
    let mut controller = ws_connect("198.51.100.9");
    ws_send(&mut controller, &punch_hole_msg(id, &key));
    expect_punch_hole(ws_next(&mut new, 5));

    std::thread::sleep(Duration::from_secs(7)); // the limit of registrations of a device
    let answer = udp_ask(&udp, &register_pk_msg(id, "uuid-a", "pk-uuid-a"));
    assert!(matches!(
        answer,
        rendezvous_message::Union::RegisterPkResponse(ref r) if r.result.enum_value() == Ok(OK)
    ));
    assert!(is_closed(&mut new, 5));
    match udp_ask(&udp, &register_peer_msg(id)) {
        rendezvous_message::Union::RegisterPeerResponse(r) => assert!(!r.request_pk),
        other => panic!("expected a RegisterPeerResponse, got {other:?}"),
    }
    let mut controller = ws_connect("198.51.100.9");
    ws_send(&mut controller, &punch_hole_msg(id, &key));
    expect_punch_hole(Some(udp_next(&udp)));

    // and back
    let (mut ws, result) = ws_register("127.0.0.1", id, "uuid-a");
    assert_eq!(result, OK);
    let mut controller = ws_connect("198.51.100.9");
    ws_send(&mut controller, &punch_hole_msg(id, &key));
    expect_punch_hole(ws_next(&mut ws, 5));
}

/// Takes 50 s: the server closes a connection after 30 s without a message.
#[test]
fn a_device_on_websocket_stays_online_as_long_as_it_answers_the_heartbeats() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], BEHIND_A_PROXY);
    let key = server.public_key();
    let (mut answering, _) = ws_register("203.0.113.7", "111111111", "uuid-a");
    let (_silent, _) = ws_register("203.0.113.7", "222222222", "uuid-b");
    assert_eq!(online(&["111111111", "222222222"]), [true, true]);
    assert!(ws_next(&mut answering, 50).is_none());
    assert_eq!(online(&["111111111", "222222222"]), [true, false]);
    let mut controller = ws_connect("198.51.100.9");
    ws_send(&mut controller, &punch_hole_msg("111111111", &key));
    expect_punch_hole(ws_next(&mut answering, 5));
}

/// The client asks for its new id on a connection of its own, which it closes at once.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn an_id_change_leaves_the_connection_of_the_device_alone() {
    use register_pk_response::Result::OK;
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&[], BEHIND_A_PROXY);
    let key = server.public_key();
    let (mut device, result) = ws_register("127.0.0.1", "111111111", "uuid-a");
    assert_eq!(result, OK);
    assert_eq!(
        register_pk_over_tcp(id_change("111111111", "office-pc", "uuid-a")).await,
        OK
    );
    assert_eq!(online(&["111111111", "office-pc"]), [false, true]);
    let mut controller = ws_connect("198.51.100.9");
    ws_send(&mut controller, &punch_hole_msg("office-pc", &key));
    expect_punch_hole(ws_next(&mut device, 5));
}

// ---- the approval of relay sessions (--relay-approval) ----

/// hbbr with the key pair of a running hbbs.
struct Relay {
    child: Child,
    host: String,
    port: u16,
}

impl Relay {
    /// A free port whose second next one, for the WebSockets, is free too.
    fn free_port() -> u16 {
        loop {
            let first = TcpListener::bind(("0.0.0.0", 0)).unwrap();
            let port = first.local_addr().unwrap().port();
            if port < 65_000 && TcpListener::bind(("0.0.0.0", port + 2)).is_ok() {
                return port;
            }
        }
    }

    fn start(server: &Server, host: &str, port: u16, args: &[&str]) -> Relay {
        let child = Command::new(env!("CARGO_BIN_EXE_hbbr"))
            .arg(format!("--port={port}"))
            .args(["-k", "_"])
            .args(args)
            .current_dir(&server.dir)
            .env_remove("RELAY_APPROVAL")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while TcpStream::connect(("127.0.0.1", port + 2)).is_err() {
            assert!(start.elapsed() < STARTUP_TIMEOUT, "hbbr did not start");
            std::thread::sleep(Duration::from_millis(100));
        }
        Relay {
            child,
            host: host.to_owned(),
            port,
        }
    }

    /// Connects like a client and asks for the session `uuid`. Over TCP, hbbr takes 127.0.0.1 for its administrator.
    async fn join(&self, key: &str, uuid: &str) -> RelayClient {
        let mut client = if self.host == "127.0.0.1" {
            let url = format!("ws://127.0.0.1:{}", self.port + 2);
            RelayClient::Ws(tokio_tungstenite::connect_async(url).await.unwrap().0)
        } else {
            RelayClient::Tcp(
                hbb_common::tcp::FramedStream::new(
                    format!("{}:{}", self.host, self.port),
                    None,
                    5_000,
                )
                .await
                .unwrap(),
            )
        };
        let mut msg = RendezvousMessage::new();
        msg.set_request_relay(RequestRelay {
            licence_key: key.to_owned(),
            uuid: uuid.to_owned(),
            ..Default::default()
        });
        client.send(msg.write_to_bytes().unwrap()).await;
        client
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

enum RelayClient {
    Tcp(hbb_common::tcp::FramedStream),
    Ws(
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<hbb_common::tokio::net::TcpStream>,
        >,
    ),
}

impl RelayClient {
    async fn send(&mut self, bytes: Vec<u8>) {
        use hbb_common::futures_util::SinkExt;
        // an error is a refusal, which `reaches` finds
        match self {
            RelayClient::Tcp(s) => drop(s.send_bytes(bytes.into()).await),
            RelayClient::Ws(s) => drop(s.send(tungstenite::Message::Binary(bytes)).await),
        }
    }

    async fn next(&mut self) -> Option<Vec<u8>> {
        use hbb_common::futures_util::StreamExt;
        match self {
            RelayClient::Tcp(s) => Some(s.next().await?.ok()?.to_vec()),
            RelayClient::Ws(s) => match s.next().await?.ok()? {
                tungstenite::Message::Binary(bytes) => Some(bytes),
                _ => None,
            },
        }
    }

    /// Whether what this client sends arrives at the other one.
    async fn reaches(&mut self, other: &mut RelayClient) -> bool {
        // the relay may still be waiting for the approval, longer than the 5 s it takes to give up
        hbb_common::tokio::time::sleep(Duration::from_millis(300)).await;
        self.send(b"hello".to_vec()).await;
        matches!(timeout(7_000, other.next()).await, Ok(Some(bytes)) if bytes == b"hello")
    }
}

const RELAY_DEVICE: &str = "123456789";

/// A device registered over UDP, the way the official client does.
async fn register_relay_device() -> hbb_common::udp::FramedSocket {
    let mut socket = hbb_common::udp::FramedSocket::new("127.0.0.1:0")
        .await
        .unwrap();
    let hbbs = format!("127.0.0.1:{RENDEZVOUS_PORT}");
    let mut msg = RendezvousMessage::new();
    msg.set_register_pk(RegisterPk {
        id: RELAY_DEVICE.into(),
        uuid: b"uuid"[..].into(),
        pk: b"pk"[..].into(),
        ..Default::default()
    });
    socket.send(&msg, hbbs.clone()).await.unwrap();
    relay_device_message(&mut socket).await;
    let mut msg = RendezvousMessage::new();
    msg.set_register_peer(RegisterPeer {
        id: RELAY_DEVICE.into(),
        ..Default::default()
    });
    socket.send(&msg, hbbs).await.unwrap();
    relay_device_message(&mut socket).await;
    socket
}

async fn relay_device_message(
    socket: &mut hbb_common::udp::FramedSocket,
) -> rendezvous_message::Union {
    let (bytes, _) = timeout(5_000, socket.next())
        .await
        .expect("nothing arrived at the device")
        .unwrap()
        .unwrap();
    RendezvousMessage::parse_from_bytes(&bytes)
        .unwrap()
        .union
        .unwrap()
}

/// The controller asks for the device on the relay: the session uuid is its own. Returns what the device received.
async fn ask_for_session(
    key: &str,
    device: &mut hbb_common::udp::FramedSocket,
    uuid: &str,
) -> (Stream, RequestRelay) {
    let mut conn = connect_and_exchange_keys(key).await.unwrap();
    let mut msg = RendezvousMessage::new();
    msg.set_request_relay(RequestRelay {
        id: RELAY_DEVICE.into(),
        uuid: uuid.into(),
        ..Default::default()
    });
    conn.send(&msg).await.unwrap();
    match relay_device_message(device).await {
        rendezvous_message::Union::RequestRelay(rf) => (conn, rf),
        other => panic!("expected a RequestRelay, got {other:?}"),
    }
}

/// The device answers a punch hole request with a relay session of its own.
async fn answer_with_relay(key: &str, controller: Bytes, uuid: &str) {
    let mut conn = connect_and_exchange_keys(key).await.unwrap();
    let mut rr = RelayResponse {
        socket_addr: controller,
        uuid: uuid.into(),
        ..Default::default()
    };
    rr.set_id(RELAY_DEVICE.into());
    let mut msg = RendezvousMessage::new();
    msg.set_relay_response(rr);
    conn.send(&msg).await.unwrap();
    // read by hbbs before the connection is closed
    hbb_common::tokio::time::sleep(Duration::from_millis(300)).await;
}

/// Both ends of a session, on a relay reached at `host`. hbbs runs with --relay-approval.
async fn only_forwarded_sessions_are_relayed(host: &str) {
    let port = Relay::free_port();
    let relay_arg = format!("--relay-servers={host}:{port}");
    let server = Server::start(&["-k", "_", "--relay-approval", &relay_arg], &[]);
    let relay = Relay::start(&server, host, port, &["--relay-approval"]);
    let key = server.public_key();
    let mut device = register_relay_device().await;

    // a session that hbbs knows nothing about
    let (mut a, mut b) = (
        relay.join(&key, "made-up").await,
        relay.join(&key, "made-up").await,
    );
    assert!(!a.reaches(&mut b).await, "a made-up session was relayed");

    // the controller chooses the session; nobody can use it a second time
    let (_conn, rf) = ask_for_session(&key, &mut device, "from-the-controller").await;
    let mut b = relay.join(&key, &rf.uuid).await;
    let mut a = relay.join(&key, "from-the-controller").await;
    assert!(a.reaches(&mut b).await, "a forwarded session was refused");
    assert!(b.reaches(&mut a).await);
    let mut c = relay.join(&key, "from-the-controller").await;
    let mut d = relay.join(&key, "from-the-controller").await;
    assert!(!c.reaches(&mut d).await, "a session was joined twice");

    // the clients arrive before the approval, both at once
    let (mut a, mut b) = (
        relay.join(&key, "early").await,
        relay.join(&key, "early").await,
    );
    hbb_common::tokio::time::sleep(Duration::from_millis(500)).await;
    let _conn = ask_for_session(&key, &mut device, "early").await;
    assert!(a.reaches(&mut b).await, "an early client was refused");

    // the device chooses the session, in its answer to a punch hole request
    let mut conn = connect_and_exchange_keys(&key).await.unwrap();
    let mut msg = RendezvousMessage::new();
    msg.set_punch_hole_request(PunchHoleRequest {
        id: RELAY_DEVICE.into(),
        licence_key: key.clone(),
        ..Default::default()
    });
    conn.send(&msg).await.unwrap();
    let controller = match relay_device_message(&mut device).await {
        rendezvous_message::Union::PunchHole(ph) => ph.socket_addr,
        rendezvous_message::Union::FetchLocalAddr(fla) => fla.socket_addr,
        other => panic!("expected a punch hole request, got {other:?}"),
    };
    answer_with_relay(&key, controller.clone(), "from-the-device").await;
    let answer = conn.next_timeout(5_000).await.unwrap().unwrap();
    let uuid = match RendezvousMessage::parse_from_bytes(&answer).unwrap().union {
        Some(rendezvous_message::Union::RelayResponse(rr)) => rr.uuid,
        other => panic!("expected a RelayResponse, got {other:?}"),
    };
    let (mut a, mut b) = (relay.join(&key, &uuid).await, relay.join(&key, &uuid).await);
    assert!(
        a.reaches(&mut b).await,
        "the session of a device was refused"
    );

    // an answer that no request asked for: the one above is used up
    answer_with_relay(&key, controller, "unasked").await;
    let (mut a, mut b) = (
        relay.join(&key, "unasked").await,
        relay.join(&key, "unasked").await,
    );
    assert!(!a.reaches(&mut b).await, "an unasked session was relayed");
}

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn relay_approval_on_the_same_machine() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    // the approvals arrive on the administration channel of hbbr, the clients on its WebSocket port
    only_forwarded_sessions_are_relayed("127.0.0.1").await;
}

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn relay_approval_over_the_network() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    // the approvals and the TCP clients arrive as on a relay of another machine
    match local_ip_address::local_ip() {
        Ok(ip) if ip.is_ipv4() && !ip.is_loopback() => {
            only_forwarded_sessions_are_relayed(&ip.to_string()).await
        }
        _ => println!("no network address on this machine: not tested"),
    }
}

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn without_relay_approval_any_session_is_relayed() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&["-k", "_"], &[]);
    let relay = Relay::start(&server, "127.0.0.1", Relay::free_port(), &[]);
    let key = server.public_key();
    let (mut a, mut b) = (relay.join(&key, "any").await, relay.join(&key, "any").await);
    assert!(a.reaches(&mut b).await);
}

#[test]
fn relay_approval_needs_the_key_pair() {
    let dir = std::env::temp_dir().join(format!("approval-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // hbbr without a key, and hbbs with a public key whose private half it does not have
    for (binary, args) in [
        (env!("CARGO_BIN_EXE_hbbr"), vec!["--port=0"]),
        (
            env!("CARGO_BIN_EXE_hbbs"),
            vec!["-k", "OeVuKk5nlHiXp+APNn0Y3pC1Iwpwn44JGqrQCsWqmBw="],
        ),
    ] {
        let out = Command::new(binary)
            .args(args)
            .arg("--relay-approval")
            .current_dir(&dir)
            .env_remove("KEY")
            .env_remove("DB_URL")
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success());
        assert!(error.contains("RELAY_APPROVAL needs"), "{error}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// With both options, a session is only relayed for somebody who is logged in: `hbbs` must not approve a relay request
/// that it refuses to pass on.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn relay_approval_needs_a_login_with_logged_in_only() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let port = Relay::free_port();
    let relay_arg = format!("--relay-servers=127.0.0.1:{port}");
    let args = [
        "-k",
        "_",
        "--relay-approval",
        "--logged-in-only",
        &relay_arg,
    ];
    let server = Server::start(&args, &[]);
    let relay = Relay::start(&server, "127.0.0.1", port, &["--relay-approval"]);
    let key = server.public_key();
    let _device = register_relay_device().await;
    let token = login(&server, "admin", "Hello,world!", "ADMIN");
    // `request_relay` always asks for this session. The refused requests come first: an approval would stay valid.
    for (token, relayed) in [("", false), ("abc", false), (&token, true)] {
        let _conn = request_relay(&key, token).await;
        let mut a = relay.join(&key, "relay-uuid").await;
        let mut b = relay.join(&key, "relay-uuid").await;
        assert_eq!(a.reaches(&mut b).await, relayed, "token {token:?}");
    }
}

// ---- WebRTC signalling between two clients ----

const WEBRTC_KEY: &str = "sha-256 AB:CD:EF";
const WEBRTC_DEVICE: &str = "123456789";

fn webrtc_offer() -> String {
    use base64::Engine;
    let json = serde_json::json!({
        "type": "offer",
        "sdp": format!("v=0\r\na=fingerprint:{WEBRTC_KEY}\r\n"),
        "ice_policy": "all",
    });
    let json = base64::engine::general_purpose::STANDARD.encode(json.to_string());
    format!("webrtc://{json}")
}

/// A device registered over UDP. It uses `::1` and the controllers of these tests 127.0.0.1: with one address for both,
/// hbbs takes them for neighbors and asks for local addresses instead of a punch hole.
struct UdpDevice(std::net::UdpSocket);

impl UdpDevice {
    fn register() -> Self {
        let socket = std::net::UdpSocket::bind(("::1", 0)).unwrap();
        socket.connect(("::1", RENDEZVOUS_PORT)).unwrap();
        let device = Self(socket);
        let mut msg = RendezvousMessage::new();
        msg.set_register_pk(RegisterPk {
            id: WEBRTC_DEVICE.into(),
            uuid: "uuid".into(),
            pk: "pk".into(),
            ..Default::default()
        });
        device.send(&msg);
        assert!(matches!(
            device.next(5_000),
            Some(rendezvous_message::Union::RegisterPkResponse(_))
        ));
        device
    }

    fn send(&self, msg: &RendezvousMessage) {
        self.0.send(&msg.write_to_bytes().unwrap()).unwrap();
    }

    fn next(&self, ms: u64) -> Option<rendezvous_message::Union> {
        self.0
            .set_read_timeout(Some(Duration::from_millis(ms)))
            .unwrap();
        let mut buf = [0u8; 65_536];
        let n = self.0.recv(&mut buf).ok()?;
        RendezvousMessage::parse_from_bytes(&buf[..n])
            .unwrap()
            .union
    }

    fn next_punch_hole(&self) -> PunchHole {
        match self.next(5_000) {
            Some(rendezvous_message::Union::PunchHole(ph)) => ph,
            other => panic!("expected a PunchHole, got {other:?}"),
        }
    }
}

async fn next_within(conn: &mut Stream, ms: u64) -> Option<rendezvous_message::Union> {
    let bytes = conn.next_timeout(ms).await?.unwrap();
    RendezvousMessage::parse_from_bytes(&bytes).unwrap().union
}

async fn request_punch_hole(conn: &mut Stream, key: &str, offer: &str, force_relay: bool) {
    let mut msg = RendezvousMessage::new();
    msg.set_punch_hole_request(PunchHoleRequest {
        id: WEBRTC_DEVICE.into(),
        licence_key: key.into(),
        webrtc_sdp_offer: offer.into(),
        force_relay,
        ..Default::default()
    });
    conn.send(&msg).await.unwrap();
}

async fn send_candidate(conn: &mut Stream, route: &Bytes, key: &str, candidate: &str) {
    let mut msg = RendezvousMessage::new();
    msg.set_ice_candidate(IceCandidate {
        id: WEBRTC_DEVICE.into(),
        socket_addr: route.clone(),
        session_key: key.into(),
        candidate: candidate.into(),
        ..Default::default()
    });
    conn.send(&msg).await.unwrap();
}

fn candidate_of(union: Option<rendezvous_message::Union>) -> String {
    match union {
        Some(rendezvous_message::Union::IceCandidate(ice)) => {
            assert_eq!(ice.session_key, WEBRTC_KEY);
            ice.candidate
        }
        other => panic!("expected an IceCandidate, got {other:?}"),
    }
}

/// The messages in the order of the 1.5.5 client: the device answers and sends its candidates over TCP connections of
/// their own, the controller keeps the connection of its request.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn webrtc_signalling_reaches_both_sides() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&["-k", "_"], &[]);
    let key = server.public_key();
    let device = UdpDevice::register();
    for relayed in [false, true] {
        let mut controller = connect_and_exchange_keys(&key).await.unwrap();
        request_punch_hole(&mut controller, &key, &webrtc_offer(), relayed).await;
        let ph = device.next_punch_hole();
        assert_eq!(ph.webrtc_sdp_offer, webrtc_offer());
        assert_eq!(ph.force_relay, relayed);
        let route = ph.socket_addr;

        // the first candidates of the device may come before its answer
        let mut trickle = connect_and_exchange_keys(&key).await.unwrap();
        send_candidate(&mut trickle, &route, WEBRTC_KEY, "device 1").await;
        let next = next_within(&mut controller, 5_000).await;
        assert_eq!(candidate_of(next), "device 1");

        let mut reply = connect_and_exchange_keys(&key).await.unwrap();
        let mut msg = RendezvousMessage::new();
        if relayed {
            msg.set_relay_response(RelayResponse {
                socket_addr: route.clone(),
                uuid: "relay".into(),
                webrtc_sdp_answer: "webrtc://answer".into(),
                ..Default::default()
            });
        } else {
            msg.set_punch_hole_sent(PunchHoleSent {
                socket_addr: route.clone(),
                id: WEBRTC_DEVICE.into(),
                webrtc_sdp_answer: "webrtc://answer".into(),
                ..Default::default()
            });
        }
        reply.send(&msg).await.unwrap();
        let answer = match next_within(&mut controller, 5_000).await {
            Some(rendezvous_message::Union::PunchHoleResponse(r)) if !relayed => {
                r.webrtc_sdp_answer
            }
            Some(rendezvous_message::Union::RelayResponse(r)) if relayed => r.webrtc_sdp_answer,
            other => panic!("unexpected answer {other:?}"),
        };
        assert_eq!(answer, "webrtc://answer");

        // and then both ways
        send_candidate(&mut trickle, &route, WEBRTC_KEY, "device 2").await;
        let next = next_within(&mut controller, 5_000).await;
        assert_eq!(candidate_of(next), "device 2");
        send_candidate(&mut controller, &Bytes::new(), WEBRTC_KEY, "controller").await;
        assert_eq!(candidate_of(device.next(5_000)), "controller");
    }
}

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn ice_candidates_are_only_forwarded_within_a_session() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&["-k", "_"], &[]);
    let key = server.public_key();
    let device = UdpDevice::register();
    let none = Bytes::new();

    // without a request, and after one that the server refused
    let mut stranger = connect_and_exchange_keys(&key).await.unwrap();
    send_candidate(&mut stranger, &none, WEBRTC_KEY, "no request").await;
    request_punch_hole(&mut stranger, "wrong key", &webrtc_offer(), false).await;
    assert!(matches!(
        next_within(&mut stranger, 5_000).await,
        Some(rendezvous_message::Union::PunchHoleResponse(_))
    ));
    send_candidate(&mut stranger, &none, WEBRTC_KEY, "refused").await;

    // an offer that is not one is dropped and the punch goes on, without a session
    let mut legacy = connect_and_exchange_keys(&key).await.unwrap();
    request_punch_hole(&mut legacy, &key, "webrtc://?", true).await;
    let ph = device.next_punch_hole();
    assert_eq!((ph.webrtc_sdp_offer.as_str(), ph.force_relay), ("", false));
    send_candidate(&mut legacy, &none, WEBRTC_KEY, "no session").await;

    let mut controller = connect_and_exchange_keys(&key).await.unwrap();
    request_punch_hole(&mut controller, &key, &webrtc_offer(), false).await;
    let route = device.next_punch_hole().socket_addr;
    send_candidate(&mut controller, &none, "sha-256 00", "other key").await;
    send_candidate(&mut controller, &none, WEBRTC_KEY, &"c".repeat(2_000)).await;
    send_candidate(&mut stranger, &route, "sha-256 00", "other key").await;
    send_candidate(&mut stranger, &none, WEBRTC_KEY, "other connection").await;
    assert!(device.next(1_000).is_none());
    assert!(controller.next_timeout(1_000).await.is_none());

    // the session ends with the connection of the controller
    send_candidate(&mut controller, &none, WEBRTC_KEY, "last").await;
    assert_eq!(candidate_of(device.next(5_000)), "last");
    drop(controller);
    hbb_common::sleep(0.5).await;
    send_candidate(&mut stranger, &route, WEBRTC_KEY, "too late").await;
    assert!(device.next(500).is_none());
}

/// A controller over WebSocket, behind a proxy that names it by its address.
fn request_punch_hole_over_ws(key: &str, offer: &str) -> WsConn {
    let mut msg = RendezvousMessage::new();
    msg.set_punch_hole_request(PunchHoleRequest {
        id: WEBRTC_DEVICE.into(),
        licence_key: key.into(),
        webrtc_sdp_offer: offer.into(),
        ..Default::default()
    });
    let mut ws = ws_connect("192.0.2.1");
    ws_send(&mut ws, &msg);
    ws
}

/// The offer and the candidates take the connection on which the device registered.
#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn webrtc_signalling_reaches_a_device_on_websocket() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&["-k", "_"], BEHIND_A_PROXY);
    let key = server.public_key();
    let (mut device, result) = ws_register("203.0.113.7", WEBRTC_DEVICE, "uuid");
    assert_eq!(result, register_pk_response::Result::OK);
    let mut controller = connect_and_exchange_keys(&key).await.unwrap();
    request_punch_hole(&mut controller, &key, &webrtc_offer(), false).await;
    let ph = expect_punch_hole(ws_next(&mut device, 5));
    assert_eq!(ph.webrtc_sdp_offer, webrtc_offer());
    send_candidate(&mut controller, &Bytes::new(), WEBRTC_KEY, "controller").await;
    assert_eq!(candidate_of(ws_next(&mut device, 5)), "controller");
    let mut trickle = connect_and_exchange_keys(&key).await.unwrap();
    send_candidate(&mut trickle, &ph.socket_addr, WEBRTC_KEY, "device").await;
    let next = next_within(&mut controller, 5_000).await;
    assert_eq!(candidate_of(next), "device");
}

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn controllers_behind_one_address_keep_their_own_sessions() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&["-k", "_"], BEHIND_A_PROXY);
    let key = server.public_key();
    let device = UdpDevice::register();
    let answer = |ws: &mut WsConn| match ws_next(ws, 5) {
        Some(rendezvous_message::Union::PunchHoleResponse(r)) => r,
        other => panic!("expected a PunchHoleResponse, got {other:?}"),
    };
    let mut with_offer = request_punch_hole_over_ws(&key, &webrtc_offer());
    let first = device.next_punch_hole();
    assert_eq!(first.webrtc_sdp_offer, webrtc_offer());
    let mut without_offer = request_punch_hole_over_ws(&key, "");
    let second = device.next_punch_hole();
    assert_eq!(second.webrtc_sdp_offer, "");
    let mut refused = request_punch_hole_over_ws("wrong key", "");
    assert_eq!(
        answer(&mut refused).failure.enum_value(),
        Ok(punch_hole_response::Failure::LICENSE_MISMATCH)
    );

    for (to, relay) in [(&second, "relay 2"), (&first, "relay 1")] {
        let mut reply = connect_and_exchange_keys(&key).await.unwrap();
        let mut msg = RendezvousMessage::new();
        msg.set_punch_hole_sent(PunchHoleSent {
            socket_addr: to.socket_addr.clone(),
            id: WEBRTC_DEVICE.into(),
            relay_server: relay.into(),
            ..Default::default()
        });
        reply.send(&msg).await.unwrap();
    }
    assert_eq!(answer(&mut without_offer).relay_server, "relay 2");
    assert_eq!(answer(&mut with_offer).relay_server, "relay 1");

    // the session goes on after the other request and its answer
    let mut trickle = connect_and_exchange_keys(&key).await.unwrap();
    send_candidate(&mut trickle, &first.socket_addr, WEBRTC_KEY, "device").await;
    assert_eq!(candidate_of(ws_next(&mut with_offer, 5)), "device");
}

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn no_offer_is_forwarded_when_the_relay_is_mandatory() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&["-k", "_"], &[("ALWAYS_USE_RELAY", "Y")]);
    let key = server.public_key();
    let device = UdpDevice::register();
    let mut controller = connect_and_exchange_keys(&key).await.unwrap();
    request_punch_hole(&mut controller, &key, &webrtc_offer(), true).await;
    let ph = device.next_punch_hole();
    assert_eq!((ph.webrtc_sdp_offer.as_str(), ph.force_relay), ("", false));
    assert_eq!(ph.nat_type.enum_value(), Ok(NatType::SYMMETRIC));
    send_candidate(&mut controller, &Bytes::new(), WEBRTC_KEY, "no session").await;
    assert!(device.next(1_000).is_none());
}
