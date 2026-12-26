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
    use base64::Engine;
    let rs_pk = base64::engine::general_purpose::STANDARD
        .decode(public_key)
        .ok()
        .and_then(|pk| get_pk(&pk))
        .map(sign::PublicKey)
        .ok_or_else(|| hbb_common::anyhow::anyhow!("invalid public key"))?;
    let mut conn =
        socket_client::connect_tcp(format!("127.0.0.1:{RENDEZVOUS_PORT}"), CONNECT_TIMEOUT).await?;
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
    let mut conn = connect_and_exchange_keys(public_key).await.unwrap();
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

async fn next_message(conn: &mut Stream, ms: u64) -> Option<rendezvous_message::Union> {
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
        let next = next_message(&mut controller, 5_000).await;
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
        let answer = match next_message(&mut controller, 5_000).await {
            Some(rendezvous_message::Union::PunchHoleResponse(r)) if !relayed => {
                r.webrtc_sdp_answer
            }
            Some(rendezvous_message::Union::RelayResponse(r)) if relayed => r.webrtc_sdp_answer,
            other => panic!("unexpected answer {other:?}"),
        };
        assert_eq!(answer, "webrtc://answer");

        // and then both ways
        send_candidate(&mut trickle, &route, WEBRTC_KEY, "device 2").await;
        let next = next_message(&mut controller, 5_000).await;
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
        next_message(&mut stranger, 5_000).await,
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

/// A controller over WebSocket behind a proxy: hbbs knows it by the address of the header, without a port.
fn request_punch_hole_behind_proxy(
    key: &str,
    offer: &str,
) -> tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>> {
    use tungstenite::client::IntoClientRequest;
    let mut request = "ws://127.0.0.1:21118/".into_client_request().unwrap();
    request
        .headers_mut()
        .insert("X-Real-IP", "192.0.2.1".parse().unwrap());
    let (mut ws, _) = tungstenite::connect(request).unwrap();
    if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws.get_mut() {
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    }
    let mut msg = RendezvousMessage::new();
    msg.set_punch_hole_request(PunchHoleRequest {
        id: WEBRTC_DEVICE.into(),
        licence_key: key.into(),
        webrtc_sdp_offer: offer.into(),
        ..Default::default()
    });
    let bytes = msg.write_to_bytes().unwrap();
    ws.send(tungstenite::Message::Binary(bytes)).unwrap();
    ws
}

#[hbb_common::tokio::test(crate = "hbb_common::tokio")]
async fn a_request_without_an_offer_replaces_a_webrtc_session() {
    let _lock = ONE_SERVER_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let server = Server::start(&["-k", "_"], &[]);
    let key = server.public_key();
    let device = UdpDevice::register();
    let answer = |ws: &mut tungstenite::WebSocket<_>| match ws.read() {
        Ok(tungstenite::Message::Binary(bytes)) => {
            match RendezvousMessage::parse_from_bytes(&bytes).unwrap().union {
                Some(rendezvous_message::Union::PunchHoleResponse(r)) => r,
                other => panic!("expected a PunchHoleResponse, got {other:?}"),
            }
        }
        other => panic!("no answer: {other:?}"),
    };
    // the older session was answered or not, and its controller is still connected
    for answered in [true, false] {
        let mut older = request_punch_hole_behind_proxy(&key, &webrtc_offer());
        let route = device.next_punch_hole().socket_addr;
        let mut reply = connect_and_exchange_keys(&key).await.unwrap();
        let mut msg = RendezvousMessage::new();
        msg.set_punch_hole_sent(PunchHoleSent {
            socket_addr: route,
            id: WEBRTC_DEVICE.into(),
            relay_server: "relay".into(),
            ..Default::default()
        });
        if answered {
            reply.send(&msg).await.unwrap();
            assert_eq!(answer(&mut older).relay_server, "relay");
        }

        let mut newer = request_punch_hole_behind_proxy(&key, "");
        assert_eq!(device.next_punch_hole().webrtc_sdp_offer, "");
        let mut reply = connect_and_exchange_keys(&key).await.unwrap();
        reply.send(&msg).await.unwrap();
        assert_eq!(answer(&mut newer).relay_server, "relay");
    }

    // a refusal arrives too
    let _older = request_punch_hole_behind_proxy(&key, &webrtc_offer());
    device.next_punch_hole();
    let mut refused = request_punch_hole_behind_proxy("wrong key", "");
    assert_eq!(
        answer(&mut refused).failure.enum_value(),
        Ok(punch_hole_response::Failure::LICENSE_MISMATCH)
    );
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
