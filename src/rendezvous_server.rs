use crate::common::*;
use crate::peer::*;
use crate::relay_approval::{self, Approver};
use crate::webrtc_signal::{offer_session_key, Session};
use hbb_common::{
    allow_err, bail,
    bytes::{Bytes, BytesMut},
    bytes_codec::BytesCodec,
    config,
    futures::future::join_all,
    futures_util::{
        sink::SinkExt,
        stream::{SplitSink, StreamExt},
    },
    log,
    protobuf::{Message as _, MessageField},
    rendezvous_proto::{
        register_pk_response::Result::{
            ID_EXISTS, INVALID_ID_FORMAT, TOO_FREQUENT, UUID_MISMATCH,
        },
        *,
    },
    sodiumoxide::crypto::{
        box_, box_::PublicKey, box_::SecretKey, secretbox, secretbox::Key, secretbox::Nonce, sign,
    },
    sodiumoxide::hex,
    tcp::{listen_any, Encrypt, FramedStream, KxTranscript, KX_PARAMS_DOMAIN, KX_VERSION_LATEST},
    timeout,
    tokio::{
        self,
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
        sync::{mpsc, Mutex},
        time::{interval, interval_at, timeout_at, Duration, Interval},
    },
    tokio_util::codec::Framed,
    try_into_v4,
    udp::FramedSocket,
    AddrMangle, ResultType,
};
use ipnetwork::Ipv4Network;

use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    sync::Arc,
    time::Instant,
};

use reqwest::Client;
use sctgdesk_api_server::signed_in;
use serde_json::json;

#[derive(Clone, Debug)]
enum Data {
    Msg(Box<RendezvousMessage>, SocketAddr),
    RelayServers0(String),
    RelayServers(RelayServers),
}

const REG_TIMEOUT: i64 = 30_000;
type TcpStreamSink = SplitSink<Framed<TcpStream, BytesCodec>, Bytes>;
type WsSink = SplitSink<tokio_tungstenite::WebSocketStream<TcpStream>, tungstenite::Message>;
enum SinkType {
    TcpStream(TcpStreamSink),
    Ws(WsSink),
}
struct Sink {
    tx: SinkType,
    key: Arc<Mutex<Option<Encrypt>>>,
}
/// The connection of a controller that sent a WebRTC offer. Unlike in `tcp_punch`, its sink outlives the answer.
struct WebRtcRoute {
    session: Session,
    sink: Arc<Mutex<Option<Sink>>>,
    answered: bool,
}
/// A connection that says nothing for this long is closed.
const STREAM_READ_TIMEOUT: Duration = Duration::from_secs(30);
/// The client only answers heartbeats (`start_tcp`), and gives up after 90 s without any. Its answers keep the peer
/// online, so they have to come more often than `REG_TIMEOUT`.
const STREAM_HEARTBEAT: Duration = Duration::from_secs(15);
const STREAM_WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// Messages waiting for one peer. More are dropped, as UDP would.
const STREAM_QUEUE: usize = 32;
/// What a UDP datagram can carry: a controller must not fill the queue of a peer with more than that.
const STREAM_MAX_MSG: u64 = 65_507;
static NEXT_STREAM_ID: AtomicU64 = AtomicU64::new(0);

/// The peer that registered on a WebSocket or TCP connection, held by the task of that connection.
struct StreamRegistration {
    peer: LockPeer,
    id: u64,
    rx: mpsc::Receiver<RendezvousMessage>,
    heartbeat: Interval,
}

enum Push {
    Msg(RendezvousMessage),
    Heartbeat,
}

impl StreamRegistration {
    /// What to write next. None when the peer registered elsewhere since: this connection is no longer needed.
    async fn next_push(registration: &mut Option<Self>) -> Option<Push> {
        match registration {
            Some(r) => tokio::select! {
                msg = r.rx.recv() => msg.map(Push::Msg),
                _ = r.heartbeat.tick() => Some(Push::Heartbeat),
            },
            None => std::future::pending().await,
        }
    }

    /// The client answered a heartbeat: the peer is online.
    async fn touch(&self) {
        let mut peer = self.peer.write().await;
        if peer.stream.as_ref().map(|s| s.id) == Some(self.id) {
            peer.last_reg_time = Instant::now();
        }
    }

    /// The connection is closed: the peer is offline, unless it registered elsewhere since.
    async fn end(self) {
        let mut peer = self.peer.write().await;
        if peer.stream.as_ref().map(|s| s.id) == Some(self.id) {
            let offline = Peer::default();
            peer.stream = None;
            peer.socket_addr = offline.socket_addr;
            peer.last_reg_time = offline.last_reg_time;
        }
    }
}

type Sender = mpsc::UnboundedSender<Data>;
type Receiver = mpsc::UnboundedReceiver<Data>;
static ROTATION_RELAY_SERVER: AtomicUsize = AtomicUsize::new(0);
type RelayServers = Vec<String>;
const CHECK_RELAY_TIMEOUT: u64 = 3_000;
static ALWAYS_USE_RELAY: AtomicBool = AtomicBool::new(false);

// Store punch hole requests
use once_cell::sync::Lazy;
use tokio::sync::Mutex as TokioMutex; // differentiate if needed
#[derive(Clone)]
struct PunchReqEntry {
    tm: Instant,
    from_ip: String,
    to_ip: String,
    to_id: String,
}
static PUNCH_REQS: Lazy<TokioMutex<Vec<PunchReqEntry>>> = Lazy::new(|| TokioMutex::new(Vec::new()));
const PUNCH_REQ_DEDUPE_SEC: u64 = 60;

#[derive(Clone)]
struct Inner {
    serial: i32,
    version: String,
    software_url: String,
    mask: Option<Ipv4Network>,
    local_ip: String,
    sk: Option<sign::SecretKey>,
    secure_tcp_pk_b: PublicKey,
    secure_tcp_sk_b: SecretKey,
}

#[derive(Clone)]
pub struct RendezvousServer {
    tcp_punch: Arc<Mutex<HashMap<SocketAddr, Sink>>>,
    webrtc: Arc<Mutex<HashMap<SocketAddr, WebRtcRoute>>>,
    pm: PeerMap,
    tx: Sender,
    relay_servers: Arc<RelayServers>,
    relay_servers0: Arc<RelayServers>,
    rendezvous_servers: Arc<Vec<String>>,
    inner: Arc<Inner>,
    /// Set when hbbr only accepts the sessions approved here (RELAY_APPROVAL=Y)
    approver: Option<Arc<Approver>>,
    /// The relay of the clients when none is configured: they take the port after the one of hbbs
    default_relay: String,
}

/// --online-logged-in-only, or ONLINE_LOGGED_IN_ONLY=Y in the environment.
fn online_logged_in_only() -> bool {
    std::env::var("ONLINE_LOGGED_IN_ONLY").is_ok_and(|v| v.eq_ignore_ascii_case("Y"))
}

enum LoopFailure {
    UdpSocket,
    Listener3,
    Listener2,
    Listener,
}

impl RendezvousServer {
    #[tokio::main(flavor = "multi_thread")]
    pub async fn start(port: i32, serial: i32, key: &str, rmem: usize) -> ResultType<()> {
        let (key, sk) = Self::get_server_sk(key);
        let approver = if relay_approval::enabled() {
            let Some(sk) = sk.clone().or_else(|| Self::sk_of(&key)) else {
                bail!("RELAY_APPROVAL needs the private key: no id_ed25519 in the data directory matches the key of -k");
            };
            Some(Arc::new(Approver::new(sk)))
        } else {
            None
        };
        log::info!(
            "RELAY_APPROVAL={}",
            if approver.is_some() { "Y" } else { "N" }
        );
        let nat_port = port - 1;
        let ws_port = port + 2;
        let pm = PeerMap::new().await?;
        log::info!("serial={}", serial);
        let rendezvous_servers = get_servers(&get_arg("rendezvous-servers"), "rendezvous-servers");
        log::info!("Listening on tcp/udp :{}", port);
        log::info!("Listening on tcp :{}, extra port for NAT test", nat_port);
        log::info!("Listening on websocket :{}", ws_port);
        let mut socket = create_udp_listener(port, rmem).await?;
        let (tx, mut rx) = mpsc::unbounded_channel::<Data>();
        let software_url = get_arg("software-url");
        let version = hbb_common::get_version_from_url(&software_url);
        if !version.is_empty() {
            log::info!("software_url: {}, version: {}", software_url, version);
        }
        let mask = get_arg("mask").parse().ok();
        let local_ip = if mask.is_none() {
            "".to_owned()
        } else {
            get_arg_or(
                "local-ip",
                local_ip_address::local_ip()
                    .map(|x| x.to_string())
                    .unwrap_or_default(),
            )
        };
        // For privacy use per connection key pair
        let (secure_tcp_pk_b, secure_tcp_sk_b) = box_::gen_keypair();
        let mut rs = Self {
            tcp_punch: Arc::new(Mutex::new(HashMap::new())),
            webrtc: Default::default(),
            pm,
            tx: tx.clone(),
            relay_servers: Default::default(),
            relay_servers0: Default::default(),
            rendezvous_servers: Arc::new(rendezvous_servers),
            inner: Arc::new(Inner {
                serial,
                version,
                software_url,
                sk,
                mask,
                local_ip,
                secure_tcp_pk_b,
                secure_tcp_sk_b,
            }),
            approver,
            default_relay: format!("127.0.0.1:{}", port + 1),
        };
        log::info!("mask: {:?}", rs.inner.mask);
        log::info!("local-ip: {:?}", rs.inner.local_ip);
        std::env::set_var("PORT_FOR_API", port.to_string());
        rs.parse_relay_servers(&get_arg("relay-servers"));
        let mut listener = create_tcp_listener(port).await?;
        let mut listener2 = create_tcp_listener(nat_port).await?;
        let mut listener3 = create_tcp_listener(ws_port).await?;
        let test_addr = std::env::var("TEST_HBBS").unwrap_or_default();
        if std::env::var("ALWAYS_USE_RELAY")
            .unwrap_or_default()
            .to_uppercase()
            == "Y"
        {
            ALWAYS_USE_RELAY.store(true, Ordering::SeqCst);
        }
        log::info!(
            "ALWAYS_USE_RELAY={}",
            if ALWAYS_USE_RELAY.load(Ordering::SeqCst) {
                "Y"
            } else {
                "N"
            }
        );
        if online_logged_in_only()
            && !std::env::var("LOGGED_IN_ONLY").is_ok_and(|v| v.eq_ignore_ascii_case("Y"))
        {
            log::warn!("ONLINE_LOGGED_IN_ONLY without LOGGED_IN_ONLY: the answer to a connection request still tells whether a device is online");
        }
        if test_addr.to_lowercase() != "no" {
            let test_addr = if test_addr.is_empty() {
                listener.local_addr()?
            } else {
                test_addr.parse()?
            };
            tokio::spawn(async move {
                if let Err(err) = test_hbbs(test_addr).await {
                    if test_addr.is_ipv6() && test_addr.ip().is_unspecified() {
                        let mut test_addr = test_addr;
                        test_addr.set_ip(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
                        if let Err(err) = test_hbbs(test_addr).await {
                            log::error!("Failed to run hbbs test with {test_addr}: {err}");
                            std::process::exit(1);
                        }
                    } else {
                        log::error!("Failed to run hbbs test with {test_addr}: {err}");
                        std::process::exit(1);
                    }
                }
            });
        };
        let main_task = async move {
            loop {
                log::info!("Start");
                match rs
                    .io_loop(
                        &mut rx,
                        &mut listener,
                        &mut listener2,
                        &mut listener3,
                        &mut socket,
                        &key,
                    )
                    .await
                {
                    LoopFailure::UdpSocket => {
                        drop(socket);
                        socket = create_udp_listener(port, rmem).await?;
                    }
                    LoopFailure::Listener => {
                        drop(listener);
                        listener = create_tcp_listener(port).await?;
                    }
                    LoopFailure::Listener2 => {
                        drop(listener2);
                        listener2 = create_tcp_listener(nat_port).await?;
                    }
                    LoopFailure::Listener3 => {
                        drop(listener3);
                        listener3 = create_tcp_listener(ws_port).await?;
                    }
                }
            }
        };
        let listen_signal = listen_signal();
        tokio::select!(
            res = main_task => res,
            res = listen_signal => res,
        )
    }

    async fn io_loop(
        &mut self,
        rx: &mut Receiver,
        listener: &mut TcpListener,
        listener2: &mut TcpListener,
        listener3: &mut TcpListener,
        socket: &mut FramedSocket,
        key: &str,
    ) -> LoopFailure {
        let mut timer_check_relay = interval(Duration::from_millis(CHECK_RELAY_TIMEOUT));
        loop {
            tokio::select! {
                _ = timer_check_relay.tick() => {
                    if self.relay_servers0.len() > 1 {
                        let rs = self.relay_servers0.clone();
                        let tx = self.tx.clone();
                        tokio::spawn(async move {
                            check_relay_servers(rs, tx).await;
                        });
                    }
                }
                Some(data) = rx.recv() => {
                    match data {
                        Data::Msg(msg, addr) => { allow_err!(socket.send(msg.as_ref(), addr).await); }
                        Data::RelayServers0(rs) => { self.parse_relay_servers(&rs); }
                        Data::RelayServers(rs) => { self.relay_servers = Arc::new(rs); }
                    }
                }
                res = socket.next() => {
                    match res {
                        Some(Ok((bytes, addr))) => {
                            if let Err(err) = self.handle_udp(&bytes, addr.into(), socket, key).await {
                                log::error!("udp failure: {}", err);
                                return LoopFailure::UdpSocket;
                            }
                        }
                        Some(Err(err)) => {
                            log::error!("udp failure: {}", err);
                            return LoopFailure::UdpSocket;
                        }
                        None => {
                            // unreachable!() ?
                        }
                    }
                }
                res = listener2.accept() => {
                    match res {
                        Ok((stream, addr))  => {
                            stream.set_nodelay(true).ok();
                            self.handle_listener2(stream, addr).await;
                        }
                        Err(err) => {
                           log::error!("listener2.accept failed: {}", err);
                           return LoopFailure::Listener2;
                        }
                    }
                }
                res = listener3.accept() => {
                    match res {
                        Ok((stream, addr))  => {
                            stream.set_nodelay(true).ok();
                            self.handle_listener(stream, addr, key, true).await;
                        }
                        Err(err) => {
                           log::error!("listener3.accept failed: {}", err);
                           return LoopFailure::Listener3;
                        }
                    }
                }
                res = listener.accept() => {
                    match res {
                        Ok((stream, addr)) => {
                            stream.set_nodelay(true).ok();
                            self.handle_listener(stream, addr, key, false).await;
                        }
                       Err(err) => {
                           log::error!("listener.accept failed: {}", err);
                           return LoopFailure::Listener;
                       }
                    }
                }
            }
        }
    }

    #[inline]
    async fn handle_udp(
        &mut self,
        bytes: &BytesMut,
        addr: SocketAddr,
        socket: &mut FramedSocket,
        key: &str,
    ) -> ResultType<()> {
        if let Ok(msg_in) = RendezvousMessage::parse_from_bytes(bytes) {
            match msg_in.union {
                Some(rendezvous_message::Union::RegisterPeer(rp)) => {
                    // B registered
                    if !rp.id.is_empty() {
                        log::trace!("New peer registered: {:?} {:?}", &rp.id, &addr);
                        self.update_addr(rp.id, addr, socket).await?;
                        if self.inner.serial > rp.serial {
                            let mut msg_out = RendezvousMessage::new();
                            msg_out.set_configure_update(ConfigUpdate {
                                serial: self.inner.serial,
                                rendezvous_servers: (*self.rendezvous_servers).clone(),
                                ..Default::default()
                            });
                            socket.send(&msg_out, addr).await?;
                        }
                    }
                }
                Some(rendezvous_message::Union::RegisterPk(rk)) => {
                    let response = self.handle_register_pk(rk.clone(), addr).await;
                    if response.is_ok() {
                        self.leave_stream(&rk, addr).await;
                    }
                    match response {
                        Err(err) => {
                            let mut msg_out = RendezvousMessage::new();
                            msg_out.set_register_pk_response(RegisterPkResponse {
                                result: err.into(),
                                ..Default::default()
                            });
                            socket.send(&msg_out, addr).await?;
                        }
                        Ok(res) => {
                            let mut msg_out = RendezvousMessage::new();
                            msg_out.set_register_pk_response(RegisterPkResponse {
                                result: res.into(),
                                ..Default::default()
                            });
                            socket.send(&msg_out, addr).await?;
                        }
                    }
                }
                Some(rendezvous_message::Union::PunchHoleRequest(ph)) => {
                    // UDP PunchHoleRequest is intentionally unsupported.
                    // The supported client path sends PunchHoleRequest over TCP/WS.
                }
                Some(rendezvous_message::Union::PunchHoleSent(phs)) => {
                    self.handle_hole_sent(phs, addr, Some(socket)).await?;
                }
                Some(rendezvous_message::Union::LocalAddr(la)) => {
                    self.handle_local_addr(la, addr, Some(socket)).await?;
                }
                Some(rendezvous_message::Union::ConfigureUpdate(mut cu)) => {
                    if try_into_v4(addr).ip().is_loopback() && cu.serial > self.inner.serial {
                        let mut inner: Inner = (*self.inner).clone();
                        inner.serial = cu.serial;
                        self.inner = Arc::new(inner);
                        self.rendezvous_servers = Arc::new(
                            cu.rendezvous_servers
                                .drain(..)
                                .filter(|x| {
                                    !x.is_empty()
                                        && test_if_valid_server(x, "rendezvous-server").is_ok()
                                })
                                .collect(),
                        );
                        log::info!(
                            "configure updated: serial={} rendezvous-servers={:?}",
                            self.inner.serial,
                            self.rendezvous_servers
                        );
                    }
                }
                Some(rendezvous_message::Union::SoftwareUpdate(su)) => {
                    if !self.inner.version.is_empty() && su.url != self.inner.version {
                        let mut msg_out = RendezvousMessage::new();
                        msg_out.set_software_update(SoftwareUpdate {
                            url: self.inner.software_url.clone(),
                            ..Default::default()
                        });
                        socket.send(&msg_out, addr).await?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    #[inline]
    async fn handle_tcp(
        &mut self,
        bytes: &[u8],
        sink: &mut Option<Sink>,
        addr: SocketAddr,
        key: &str,
        ws: bool,
        registration: &mut Option<StreamRegistration>,
    ) -> bool {
        if bytes.is_empty() {
            if let Some(registration) = registration {
                registration.touch().await;
            }
            return registration.is_some();
        }
        if let Ok(msg_in) = RendezvousMessage::parse_from_bytes(bytes) {
            match msg_in.union {
                Some(rendezvous_message::Union::PunchHoleRequest(ph)) => {
                    // there maybe several attempt, so sink can be none
                    if let Some(sink) = sink.take() {
                        self.keep_controller(addr, sink).await;
                    }
                    allow_err!(self.handle_tcp_punch_hole_request(addr, ph, key, ws).await);
                    return true;
                }
                Some(rendezvous_message::Union::RequestRelay(rf)) => {
                    // there maybe several attempt, so sink can be none
                    if let Some(sink) = sink.take() {
                        self.keep_controller(addr, sink).await;
                    }
                    allow_err!(self.handle_relay_request(addr, rf).await);
                    return true;
                }
                Some(rendezvous_message::Union::RelayResponse(mut rr)) => {
                    let addr_b = AddrMangle::decode(&rr.socket_addr);
                    rr.socket_addr = Default::default();
                    let id = rr.id();
                    if let Some(approver) = &self.approver {
                        if !rr.uuid.is_empty() && approver.answers_request(addr_b, id) {
                            self.approve_relay(&rr.uuid);
                        }
                    }
                    if !id.is_empty() {
                        let pk = self.get_pk(&rr.version, id.to_owned()).await;
                        rr.set_pk(pk);
                    }
                    let mut msg_out = RendezvousMessage::new();
                    if !rr.relay_server.is_empty() {
                        if self.is_lan(addr_b) {
                            // https://github.com/rustdesk/rustdesk-server/issues/24
                            rr.relay_server = self.inner.local_ip.clone();
                        } else if rr.relay_server == self.inner.local_ip {
                            rr.relay_server = self.get_relay_server(addr.ip(), addr_b.ip());
                        }
                    }
                    msg_out.set_relay_response(rr);
                    allow_err!(self.send_to_tcp_sync(msg_out, addr_b).await);
                }
                Some(rendezvous_message::Union::PunchHoleSent(phs)) => {
                    allow_err!(self.handle_hole_sent(phs, addr, None).await);
                }
                Some(rendezvous_message::Union::LocalAddr(la)) => {
                    allow_err!(self.handle_local_addr(la, addr, None).await);
                }
                Some(rendezvous_message::Union::TestNatRequest(tar)) => {
                    let mut msg_out = RendezvousMessage::new();
                    let mut res = TestNatResponse {
                        port: addr.port() as _,
                        ..Default::default()
                    };
                    if self.inner.serial > tar.serial {
                        let mut cu = ConfigUpdate::new();
                        cu.serial = self.inner.serial;
                        cu.rendezvous_servers = (*self.rendezvous_servers).clone();
                        res.cu = MessageField::from_option(Some(cu));
                    }
                    msg_out.set_test_nat_response(res);
                    Self::send_to_sink(sink, msg_out).await;
                }
                Some(rendezvous_message::Union::OnlineRequest(or)) if ws => {
                    // a WebSocket client has no other port to ask on
                    let msg_out = self.get_online_response(or.peers, addr).await;
                    Self::send_to_sink(sink, msg_out).await;
                }
                Some(rendezvous_message::Union::RegisterPk(rk)) => {
                    let response = if rk.old_id.is_empty() {
                        let response = self.handle_register_pk(rk.clone(), addr).await;
                        if response.is_ok() && sink.is_some() {
                            self.register_stream(&rk, addr, registration).await;
                        }
                        response
                    } else {
                        // a connection of its own: the device stays reachable where it registered
                        self.handle_change_id(rk, addr).await
                    };
                    match response {
                        Err(err) => {
                            let mut msg_out = RendezvousMessage::new();
                            msg_out.set_register_pk_response(RegisterPkResponse {
                                result: err.into(),
                                ..Default::default()
                            });
                            Self::send_to_sink(sink, msg_out).await;
                            return false;
                        }
                        Ok(res) => {
                            let mut msg_out = RendezvousMessage::new();
                            msg_out.set_register_pk_response(RegisterPkResponse {
                                result: res.into(),
                                ..Default::default()
                            });
                            Self::send_to_sink(sink, msg_out).await;
                            return true;
                        }
                    }
                }
                Some(rendezvous_message::Union::IceCandidate(ice)) => {
                    self.handle_ice_candidate(ice, addr).await;
                    return true;
                }
                Some(rendezvous_message::Union::KeyExchange(ex)) => {
                    log::trace!("KeyExchange {:?} <- bytes: {:?}", addr, hex::encode(&bytes));
                    if ex.keys.len() != 2 {
                        log::error!("Handshake failed: invalid phase 2 key exchange message");
                        return false;
                    }
                    log::trace!("KeyExchange their_pk: {:?}", hex::encode(&ex.keys[0]));
                    log::trace!("KeyExchange box: {:?}", hex::encode(&ex.keys[1]));
                    let (their_pk, cryptobox) = match (
                        <[u8; 32]>::try_from(&ex.keys[0][..]),
                        <[u8; 48]>::try_from(&ex.keys[1][..]),
                    ) {
                        (Ok(their_pk), Ok(cryptobox)) => (their_pk, cryptobox),
                        _ => {
                            log::error!("Handshake failed: invalid key sizes in phase 2 key exchange message");
                            return false;
                        }
                    };
                    let Some(symetric_key) = get_symetric_key_from_msg(
                        self.inner.secure_tcp_sk_b.0,
                        their_pk,
                        &cryptobox,
                    ) else {
                        log::error!("Handshake failed: cannot open the sealed symetric key");
                        return false;
                    };
                    let key = secretbox::Key(symetric_key);
                    // The client picked the highest version both sides speak.
                    let picked = ex.version;
                    if picked == 0 && std::env::var("REQUIRE_KX_V1").map_or(false, |v| v == "Y") {
                        log::error!(
                            "Handshake failed: key exchange version 0 is refused (REQUIRE_KX_V1)"
                        );
                        return false;
                    }
                    if picked > KX_VERSION_LATEST {
                        log::error!(
                            "Handshake failed: unsupported key exchange version {}",
                            picked
                        );
                        return false;
                    }
                    let encrypt = match picked {
                        0 => Encrypt::new(key),
                        _ => {
                            let our_pk = kx_server_pk(&self.inner.secure_tcp_pk_b);
                            match Encrypt::new_split(
                                key,
                                false,
                                &KxTranscript {
                                    initiator_pk: &their_pk,
                                    responder_pk: &our_pk,
                                    advertised: KX_VERSION_LATEST,
                                    picked,
                                },
                            ) {
                                Ok(encrypt) => encrypt,
                                Err(err) => {
                                    log::error!("Handshake failed: {}", err);
                                    return false;
                                }
                            }
                        }
                    };
                    if let Some(sink) = sink.as_mut() {
                        sink.key.lock().await.replace(encrypt);
                    }
                    log::debug!("KeyExchange symetric key set, version {}", picked);
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    async fn handle_register_pk(
        &mut self,
        rk: RegisterPk,
        addr: SocketAddr,
    ) -> Result<register_pk_response::Result, register_pk_response::Result> {
        if rk.uuid.is_empty() || rk.pk.is_empty() {
            return Err(INVALID_ID_FORMAT);
        }
        let id = rk.id;
        let ip = addr.ip().to_string();
        if id.len() < 6 {
            return Err(UUID_MISMATCH);
            //return Err(send_rk_res(socket, addr, UUID_MISMATCH).await);
        } else if !self.check_ip_blocker(&ip, &id).await {
            return Err(TOO_FREQUENT);
            //return Err(send_rk_res(socket, addr, TOO_FREQUENT).await);
        }
        let peer = self.pm.get_or(&id).await;
        let (changed, ip_changed) = {
            let peer = peer.read().await;
            if peer.uuid.is_empty() {
                (true, false)
            } else {
                if peer.uuid == rk.uuid {
                    if peer.info.ip != ip && peer.pk != rk.pk {
                        log::warn!(
                            "Peer {} ip/pk mismatch: {}/{:?} vs {}/{:?}",
                            id,
                            ip,
                            rk.pk,
                            peer.info.ip,
                            peer.pk,
                        );
                        drop(peer);
                        return Err(UUID_MISMATCH);
                        //return Err(send_rk_res(socket, addr, UUID_MISMATCH).await);
                    }
                } else {
                    log::warn!(
                        // the uuids are left out: the server accepts them as proof of being the device
                        "Peer {} uuid mismatch, asked by {}",
                        id,
                        addr
                    );
                    drop(peer);
                    return Err(UUID_MISMATCH);
                    //return Err(send_rk_res(socket, addr, UUID_MISMATCH).await);
                }
                let ip_changed = peer.info.ip != ip;
                (
                    peer.uuid != rk.uuid || peer.pk != rk.pk || ip_changed,
                    ip_changed,
                )
            }
        };
        let mut req_pk = peer.read().await.reg_pk;
        if req_pk.1.elapsed().as_secs() > 6 {
            req_pk.0 = 0;
        } else if req_pk.0 > 2 {
            return Err(TOO_FREQUENT);
            //return Err(send_rk_res(socket, addr, TOO_FREQUENT).await);
        }
        req_pk.0 += 1;
        req_pk.1 = Instant::now();
        peer.write().await.reg_pk = req_pk;
        if ip_changed {
            let mut lock = IP_CHANGES.lock().await;
            if let Some((tm, ips)) = lock.get_mut(&id) {
                if tm.elapsed().as_secs() > IP_CHANGE_DUR {
                    *tm = Instant::now();
                    ips.clear();
                    ips.insert(ip.clone(), 1);
                } else if let Some(v) = ips.get_mut(&ip) {
                    *v += 1;
                } else {
                    ips.insert(ip.clone(), 1);
                }
            } else {
                lock.insert(
                    id.clone(),
                    (Instant::now(), HashMap::from([(ip.clone(), 1)])),
                );
            }
        }
        if changed {
            self.pm.update_pk(id, peer, addr, rk.uuid, rk.pk, ip).await;
        }
        Ok(register_pk_response::Result::OK)
        // let mut msg_out = RendezvousMessage::new();
        // msg_out.set_register_pk_response(RegisterPkResponse {
        //     result: register_pk_response::Result::OK.into(),
        //     ..Default::default()
        // });
        // Ok(msg_out)
    }

    /// "Change ID" of the client (`check_id`): a `RegisterPk` over TCP with `old_id` and without `pk`.
    /// There is no pk to compare, so the caller must have the uuid and the last registered IP of `old_id`.
    async fn handle_change_id(
        &mut self,
        rk: RegisterPk,
        addr: SocketAddr,
    ) -> Result<register_pk_response::Result, register_pk_response::Result> {
        if rk.uuid.is_empty() || !hbb_common::is_valid_custom_id(&rk.id) {
            return Err(INVALID_ID_FORMAT);
        }
        let ip = addr.ip().to_string();
        if !self.check_ip_blocker(&ip, &rk.old_id).await {
            return Err(TOO_FREQUENT);
        }
        let Some(peer) = self.pm.get(&rk.old_id).await else {
            log::warn!("Change id: {} from {} is unknown", rk.old_id, ip);
            return Err(UUID_MISMATCH);
        };
        {
            let mut peer = peer.write().await;
            if peer.uuid != rk.uuid {
                log::warn!("Change id: uuid mismatch for {} from {}", rk.old_id, ip);
                return Err(UUID_MISMATCH);
            }
            // The same IPv4 address is stored as a.b.c.d or ::ffff:a.b.c.d, depending on the listener.
            // No stored IP is a mismatch: the client registers again and sets it.
            let last_ip = peer.info.ip.parse::<IpAddr>().map(|ip| ip.to_canonical());
            if last_ip != Ok(addr.ip().to_canonical()) {
                log::warn!(
                    "Change id: ip mismatch for {}: {} vs {:?}",
                    rk.old_id,
                    ip,
                    peer.info.ip
                );
                return Err(UUID_MISMATCH);
            }
            // same limit as handle_register_pk
            if peer.reg_pk.1.elapsed().as_secs() > 6 {
                peer.reg_pk.0 = 0;
            } else if peer.reg_pk.0 > 2 {
                return Err(TOO_FREQUENT);
            }
            peer.reg_pk.0 += 1;
            peer.reg_pk.1 = Instant::now();
        }
        if self.pm.get(&rk.id).await.is_some() {
            return Err(ID_EXISTS);
        }
        match self.pm.change_id(&rk.old_id, &rk.id, peer).await {
            register_pk_response::Result::OK => Ok(register_pk_response::Result::OK),
            err => Err(err),
        }
    }

    /// `rk` was accepted on a WebSocket or TCP connection, which becomes the way to reach the peer.
    async fn register_stream(
        &self,
        rk: &RegisterPk,
        addr: SocketAddr,
        registration: &mut Option<StreamRegistration>,
    ) {
        if let Some(old) = registration.take() {
            old.end().await;
        }
        let Some(peer) = self.pm.get_in_memory(&rk.id).await else {
            return;
        };
        let (tx, rx) = mpsc::channel(STREAM_QUEUE);
        let id = NEXT_STREAM_ID.fetch_add(1, Ordering::Relaxed);
        {
            let mut peer = peer.write().await;
            if peer.uuid != rk.uuid || peer.pk != rk.pk {
                return;
            }
            peer.socket_addr = addr;
            peer.last_reg_time = Instant::now();
            // drops the sender of an older connection, whose task then ends
            peer.stream = Some(PeerStream { id, tx });
        }
        log::info!("{} registered on the connection from {}", rk.id, addr);
        *registration = Some(StreamRegistration {
            peer,
            id,
            rx,
            heartbeat: interval_at(
                tokio::time::Instant::now() + STREAM_HEARTBEAT,
                STREAM_HEARTBEAT,
            ),
        });
    }

    /// `rk` was accepted over UDP: a peer that was registered on a connection is reached over UDP from now on.
    async fn leave_stream(&self, rk: &RegisterPk, addr: SocketAddr) {
        if let Some(peer) = self.pm.get_in_memory(&rk.id).await {
            let mut peer = peer.write().await;
            if peer.stream.is_some() && peer.uuid == rk.uuid && peer.pk == rk.pk {
                peer.stream = None;
                peer.socket_addr = addr;
                peer.last_reg_time = Instant::now();
            }
        }
    }

    /// Never waits: a peer that does not read its connection must not hold up the others.
    fn send_to_peer(&self, msg: RendezvousMessage, addr: SocketAddr, stream: Option<PeerStream>) {
        let Some(stream) = stream else {
            self.tx.send(Data::Msg(msg.into(), addr)).ok();
            return;
        };
        if msg.compute_size() > STREAM_MAX_MSG {
            log::warn!("Message for the peer at {} dropped: too long", addr);
        } else if let Err(err) = stream.tx.try_send(msg) {
            log::warn!("Message for the peer at {} dropped: {}", addr, err);
        }
    }

    #[inline]
    async fn update_addr(
        &mut self,
        id: String,
        socket_addr: SocketAddr,
        socket: &mut FramedSocket,
    ) -> ResultType<()> {
        let (request_pk, ip_change) = if let Some(old) = self.pm.get_in_memory(&id).await {
            let mut old = old.write().await;
            let ip = socket_addr.ip();
            let ip_change = if old.socket_addr.port() != 0 {
                ip != old.socket_addr.ip()
            } else {
                ip.to_string() != old.info.ip
            } && !ip.is_loopback();
            // a RegisterPeer proves nothing: it does not move a peer away from the connection it registered on
            let request_pk = old.pk.is_empty() || ip_change || old.stream.is_some();
            if !request_pk {
                old.socket_addr = socket_addr;
                old.last_reg_time = Instant::now();
            }
            let ip_change = if ip_change && old.reg_pk.0 <= 2 {
                Some(if old.socket_addr.port() == 0 {
                    old.info.ip.clone()
                } else {
                    old.socket_addr.to_string()
                })
            } else {
                None
            };
            (request_pk, ip_change)
        } else {
            (true, None)
        };
        if let Some(old) = ip_change {
            log::info!("IP change of {} from {} to {}", id, old, socket_addr);
        }
        let mut msg_out = RendezvousMessage::new();
        msg_out.set_register_peer_response(RegisterPeerResponse {
            request_pk,
            ..Default::default()
        });
        socket.send(&msg_out, socket_addr).await
    }

    #[inline]
    async fn handle_hole_sent<'a>(
        &mut self,
        phs: PunchHoleSent,
        addr: SocketAddr,
        socket: Option<&'a mut FramedSocket>,
    ) -> ResultType<()> {
        // punch hole sent from B, tell A that B is ready to be connected
        let addr_a = AddrMangle::decode(&phs.socket_addr);
        log::debug!(
            "{} punch hole response to {:?} from {:?}",
            if socket.is_none() { "TCP" } else { "UDP" },
            &addr_a,
            &addr
        );
        let mut msg_out = RendezvousMessage::new();
        let mut p = PunchHoleResponse {
            socket_addr: AddrMangle::encode(addr).into(),
            pk: self.get_pk(&phs.version, phs.id).await,
            relay_server: phs.relay_server.clone(),
            webrtc_sdp_answer: phs.webrtc_sdp_answer,
            ..Default::default()
        };
        if let Ok(t) = phs.nat_type.enum_value() {
            p.set_nat_type(t);
        }
        msg_out.set_punch_hole_response(p);
        if let Some(socket) = socket {
            socket.send(&msg_out, addr_a).await?;
        } else {
            self.send_to_tcp(msg_out, addr_a).await;
        }
        Ok(())
    }

    #[inline]
    async fn handle_local_addr<'a>(
        &mut self,
        la: LocalAddr,
        addr: SocketAddr,
        socket: Option<&'a mut FramedSocket>,
    ) -> ResultType<()> {
        // relay local addrs of B to A
        let addr_a = AddrMangle::decode(&la.socket_addr);
        log::debug!(
            "{} local addrs response to {:?} from {:?}",
            if socket.is_none() { "TCP" } else { "UDP" },
            &addr_a,
            &addr
        );
        let mut msg_out = RendezvousMessage::new();
        let mut p = PunchHoleResponse {
            socket_addr: la.local_addr.clone(),
            pk: self.get_pk(&la.version, la.id).await,
            relay_server: la.relay_server,
            ..Default::default()
        };
        p.set_is_local(true);
        msg_out.set_punch_hole_response(p);
        if let Some(socket) = socket {
            socket.send(&msg_out, addr_a).await?;
        } else {
            self.send_to_tcp(msg_out, addr_a).await;
        }
        Ok(())
    }

    /// For limiting abuse, only allow logged in users to control a peer
    /// if LOGGED_IN_ONLY=Y is set in env or --logged-in-only is passed.
    /// Every request that `hbbs` passes on to a peer has to go through here.
    ///
    /// `addr` is where the request comes from: a valid token makes it the address of a logged in user.
    /// Returns why the request is refused, None if it is allowed.
    async fn check_logged_in(
        token: &str,
        id: &str,
        addr: SocketAddr,
    ) -> ResultType<Option<&'static str>> {
        if std::env::var("LOGGED_IN_ONLY")
            .unwrap_or_default()
            .to_uppercase()
            != "Y"
        {
            return Ok(None);
        }
        if token.is_empty() {
            return Ok(Some(
                "The connection is not allowed. You have not logged in.",
            ));
        }
        let api_server =
            std::env::var("API_SERVER").unwrap_or_else(|_| "http://127.0.0.1:21114".to_string());
        let api_url = api_server + "/api/currentUser";
        // Without an answer the client would wait forever for a punch hole response.
        let client = Client::builder().timeout(Duration::from_secs(5)).build()?;
        let res = match client
            .post(&api_url)
            .bearer_auth(token)
            .json(&json!({ "id": id, "uuid": "uuid" }))
            .send()
            .await
        {
            Ok(res) => res,
            Err(err) => {
                log::error!(
                    "logged-in-only: cannot reach the API server at {}: {}",
                    api_url,
                    err
                );
                return Ok(Some(
                    "The connection is not allowed. The login server is unreachable.",
                ));
            }
        };
        if !res.status().is_success() {
            log::debug!("Error: {}", res.status());
            return Ok(Some("The connection is not allowed. Your session expired."));
        }
        // a client that never registers proves its address here (see `may_see_online`)
        signed_in::record(addr.ip());
        match res.json::<serde_json::Value>().await {
            Ok(response_body) => log::debug!("Username: {}", response_body["name"]),
            Err(err) => log::debug!(
                "logged-in-only: unreadable answer of the API server: {}",
                err
            ),
        }
        Ok(None)
    }

    /// A controller asks a peer to meet it on the relay.
    async fn handle_relay_request(
        &mut self,
        addr: SocketAddr,
        mut rf: RequestRelay,
    ) -> ResultType<()> {
        let mut msg_out = RendezvousMessage::new();
        if let Some(refusal) = Self::check_logged_in(&rf.token, &rf.id, addr).await? {
            log::warn!(
                "Relay request from {} for peer {} refused: {}",
                addr,
                rf.id,
                refusal
            );
            msg_out.set_relay_response(RelayResponse {
                refuse_reason: refusal.to_owned(),
                ..Default::default()
            });
            return self.send_to_tcp_sync(msg_out, addr).await;
        }
        if let Some(peer) = self.pm.get_in_memory(&rf.id).await {
            // after the login check above: the relay trusts whatever is approved here
            self.approve_relay(&rf.uuid);
            rf.socket_addr = AddrMangle::encode(addr).into();
            msg_out.set_request_relay(rf);
            let (peer_addr, stream) = {
                let r = peer.read().await;
                (r.socket_addr, r.stream.clone())
            };
            self.send_to_peer(msg_out, peer_addr, stream);
        }
        Ok(())
    }

    #[inline]
    async fn handle_punch_hole_request(
        &mut self,
        addr: SocketAddr,
        ph: PunchHoleRequest,
        key: &str,
        ws: bool,
    ) -> ResultType<(RendezvousMessage, Option<(SocketAddr, Option<PeerStream>)>)> {
        let mut ph = ph;
        if !key.is_empty() && ph.licence_key != key {
            log::warn!(
                "Authentication failed from {} for peer {} - invalid key",
                addr,
                ph.id
            );
            let mut msg_out = RendezvousMessage::new();
            msg_out.set_punch_hole_response(PunchHoleResponse {
                failure: punch_hole_response::Failure::LICENSE_MISMATCH.into(),
                ..Default::default()
            });
            return Ok((msg_out, None));
        }
        if let Some(refusal) = Self::check_logged_in(&ph.token, &ph.id, addr).await? {
            let mut msg_out = RendezvousMessage::new();
            msg_out.set_punch_hole_response(PunchHoleResponse {
                other_failure: refusal.to_owned(),
                ..Default::default()
            });
            return Ok((msg_out, None));
        }
        let id = ph.id;
        // punch hole request from A, relay to B,
        // check if in same intranet first,
        // fetch local addrs if in same intranet.
        // because punch hole won't work if in the same intranet,
        // all routers will drop such self-connections.
        if let Some(peer) = self.pm.get(&id).await {
            let (elapsed, peer_addr, stream) = {
                let r = peer.read().await;
                (
                    r.last_reg_time.elapsed().as_millis() as i64,
                    r.socket_addr,
                    r.stream.clone(),
                )
            };
            if elapsed >= REG_TIMEOUT {
                let mut msg_out = RendezvousMessage::new();
                msg_out.set_punch_hole_response(PunchHoleResponse {
                    failure: punch_hole_response::Failure::OFFLINE.into(),
                    ..Default::default()
                });
                return Ok((msg_out, None));
            }

            // record punch hole request (from addr -> peer id/peer_addr)
            {
                let from_ip = try_into_v4(addr).ip().to_string();
                let to_ip = try_into_v4(peer_addr).ip().to_string();
                let to_id_clone = id.clone();
                let mut lock = PUNCH_REQS.lock().await;
                let mut dup = false;
                for e in lock.iter().rev().take(30) {
                    // only check recent tail subset for speed
                    if e.from_ip == from_ip && e.to_id == to_id_clone {
                        if e.tm.elapsed().as_secs() < PUNCH_REQ_DEDUPE_SEC {
                            dup = true;
                        }
                        break;
                    }
                }
                if !dup {
                    lock.push(PunchReqEntry {
                        tm: Instant::now(),
                        from_ip,
                        to_ip,
                        to_id: to_id_clone,
                    });
                }
            }

            let mut msg_out = RendezvousMessage::new();
            let peer_is_lan = self.is_lan(peer_addr);
            let is_lan = self.is_lan(addr);
            let mut relay_server = self.get_relay_server(addr.ip(), peer_addr.ip());
            if ALWAYS_USE_RELAY.load(Ordering::SeqCst) || (peer_is_lan ^ is_lan) {
                if peer_is_lan {
                    // https://github.com/rustdesk/rustdesk-server/issues/24
                    relay_server = self.inner.local_ip.clone()
                }
                ph.nat_type = NatType::SYMMETRIC.into(); // will force relay
            }
            let same_intranet: bool = !ws
                && (peer_is_lan && is_lan || {
                    match (peer_addr, addr) {
                        (SocketAddr::V4(a), SocketAddr::V4(b)) => a.ip() == b.ip(),
                        (SocketAddr::V6(a), SocketAddr::V6(b)) => a.ip() == b.ip(),
                        _ => false,
                    }
                });
            let socket_addr = AddrMangle::encode(addr).into();
            if same_intranet {
                log::debug!(
                    "Fetch local addr {:?} {:?} request from {:?}",
                    id,
                    peer_addr,
                    addr
                );
                msg_out.set_fetch_local_addr(FetchLocalAddr {
                    socket_addr,
                    relay_server,
                    ..Default::default()
                });
            } else {
                log::debug!(
                    "Punch hole {:?} {:?} request from {:?}",
                    id,
                    peer_addr,
                    addr
                );
                // WebRTC could connect the two sides directly
                let webrtc_sdp_offer = if ALWAYS_USE_RELAY.load(Ordering::SeqCst) {
                    String::new()
                } else {
                    self.open_webrtc_route(addr, &id, ph.webrtc_sdp_offer).await
                };
                msg_out.set_punch_hole(PunchHole {
                    socket_addr,
                    nat_type: ph.nat_type,
                    relay_server,
                    // the device reads it together with the ICE policy of the offer
                    force_relay: ph.force_relay && !webrtc_sdp_offer.is_empty(),
                    webrtc_sdp_offer,
                    ..Default::default()
                });
            }
            Ok((msg_out, Some((peer_addr, stream))))
        } else {
            let mut msg_out = RendezvousMessage::new();
            msg_out.set_punch_hole_response(PunchHoleResponse {
                failure: punch_hole_response::Failure::ID_NOT_EXIST.into(),
                ..Default::default()
            });
            Ok((msg_out, None))
        }
    }

    /// Whether `addr` may know which devices are online. An `OnlineRequest` has no token, and anybody can write any id
    /// in it: with ONLINE_LOGGED_IN_ONLY=Y or --online-logged-in-only the address has to be one where a user is
    /// logged in. That is where an authenticated request came from lately, or where a device that belongs to a user is
    /// registered now. A device without an owner proves nothing, since anybody can register one.
    async fn may_see_online(&self, addr: SocketAddr) -> bool {
        if !online_logged_in_only() || signed_in::contains(addr.ip()) {
            return true;
        }
        let Some(network) = signed_in::network_of(addr.ip()) else {
            return false;
        };
        let ids = self
            .pm
            .ids_where(|peer| {
                (peer.last_reg_time.elapsed().as_millis() as i64) < REG_TIMEOUT
                    && signed_in::network_of(peer.socket_addr.ip()) == Some(network)
            })
            .await;
        if ids.is_empty() {
            return false;
        }
        match self.pm.db.any_has_owner(&ids).await {
            Ok(has_owner) => has_owner,
            Err(err) => {
                log::error!("online-logged-in-only: cannot read the owners: {}", err);
                false
            }
        }
    }

    #[inline]
    async fn handle_online_request(
        &mut self,
        stream: &mut FramedStream,
        peers: Vec<String>,
        addr: SocketAddr,
    ) -> ResultType<()> {
        let msg_out = self.get_online_response(peers, addr).await;
        stream.send(&msg_out).await?;

        Ok(())
    }

    /// The answer to an `OnlineRequest` from `addr`: one bit per device of `peers`, in the same order, set if it is
    /// online. Port 21115 and the WebSocket port both answer through here, so that both apply `may_see_online`.
    async fn get_online_response(&self, peers: Vec<String>, addr: SocketAddr) -> RendezvousMessage {
        let mut states = BytesMut::zeroed((peers.len() + 7) / 8);
        // the others get the usual answer, with every device offline
        let known = if self.may_see_online(addr).await {
            &peers[..]
        } else {
            log::debug!("Online request from {}: no logged in user there", addr);
            &[]
        };
        for (i, peer_id) in known.iter().enumerate() {
            if let Some(peer) = self.pm.get_in_memory(peer_id).await {
                let elapsed = peer.read().await.last_reg_time.elapsed().as_millis() as i64;
                // bytes index from left to right
                let states_idx = i / 8;
                let bit_idx = 7 - i % 8;
                if elapsed < REG_TIMEOUT {
                    states[states_idx] |= 0x01 << bit_idx;
                }
            }
        }

        let mut msg_out = RendezvousMessage::new();
        msg_out.set_online_response(OnlineResponse {
            states: states.into(),
            ..Default::default()
        });
        msg_out
    }

    #[inline]
    async fn send_to_tcp(&mut self, msg: RendezvousMessage, addr: SocketAddr) {
        let Some(msg) = self.answer_webrtc_controller(msg, addr).await else {
            return;
        };
        let mut tcp = self.tcp_punch.lock().await.remove(&try_into_v4(addr));
        tokio::spawn(async move {
            Self::send_to_sink(&mut tcp, msg).await;
        });
    }

    /// Keeps the connection of a controller for the answer. Two proxies may use the same port for one client: the WebRTC
    /// session of an older connection with this address ends here, or it would take the answers of this one.
    async fn keep_controller(&self, addr: SocketAddr, sink: Sink) {
        let addr = try_into_v4(addr);
        self.webrtc.lock().await.remove(&addr);
        self.tcp_punch.lock().await.insert(addr, sink);
    }

    /// Keeps the connection of a controller for the ICE candidates of the device, and returns the offer to forward:
    /// empty if there is none or if it is not usable, and then the punch goes on without WebRTC.
    async fn open_webrtc_route(&self, addr: SocketAddr, peer_id: &str, offer: String) -> String {
        if offer.is_empty() {
            return offer;
        }
        let Some(key) = offer_session_key(&offer) else {
            log::warn!("Unusable WebRTC offer from {} for {}", addr, peer_id);
            return String::new();
        };
        let addr = try_into_v4(addr);
        let sink = self.tcp_punch.lock().await.remove(&addr);
        let mut routes = self.webrtc.lock().await;
        if sink.is_some() {
            let route = WebRtcRoute {
                session: Session::new(peer_id, key),
                sink: Arc::new(Mutex::new(sink)),
                answered: false,
            };
            routes.insert(addr, route);
        } else if let Some(route) = routes.get_mut(&addr) {
            route.session.renew(peer_id, key);
        } else {
            return String::new();
        }
        offer
    }

    /// Sends the answer of the device, or a failure, to a controller that made an offer: only the first one, as for
    /// the others, whose sink is gone once used. Returns the message if `addr` is not such a controller.
    async fn answer_webrtc_controller(
        &self,
        msg: RendezvousMessage,
        addr: SocketAddr,
    ) -> Option<RendezvousMessage> {
        let sink = {
            let mut routes = self.webrtc.lock().await;
            let Some(route) = routes.get_mut(&try_into_v4(addr)) else {
                return Some(msg);
            };
            if std::mem::replace(&mut route.answered, true) {
                return None;
            }
            route.sink.clone()
        };
        Self::send_to_sink(&mut *sink.lock().await, msg).await;
        None
    }

    /// Forwards a candidate to the other side of its session. The device names the controller in `socket_addr`, the
    /// controller sends none.
    async fn handle_ice_candidate(&self, ice: IceCandidate, addr: SocketAddr) {
        let from_controller = ice.socket_addr.is_empty();
        let controller = if from_controller {
            addr
        } else {
            AddrMangle::decode(&ice.socket_addr)
        };
        let (peer_id, sink) = {
            let mut routes = self.webrtc.lock().await;
            let Some(route) = routes.get_mut(&try_into_v4(controller)) else {
                log::debug!("Dropped an ICE candidate from {}: no session", addr);
                return;
            };
            if !route.session.admit(&ice, from_controller) {
                log::debug!("Dropped an ICE candidate from {}: not admitted", addr);
                return;
            }
            (route.session.peer_id.clone(), route.sink.clone())
        };
        let mut msg_out = RendezvousMessage::new();
        msg_out.set_ice_candidate(IceCandidate {
            session_key: ice.session_key,
            candidate: ice.candidate,
            ..Default::default()
        });
        if !from_controller {
            Self::send_to_sink(&mut *sink.lock().await, msg_out).await;
        } else if let Some(peer) = self.pm.get_in_memory(&peer_id).await {
            let (peer_addr, stream) = {
                let r = peer.read().await;
                (r.socket_addr, r.stream.clone())
            };
            self.send_to_peer(msg_out, peer_addr, stream);
        }
    }

    #[inline]
    async fn send_to_sink(sink: &mut Option<Sink>, msg: RendezvousMessage) {
        if let Some(sink) = sink.as_mut() {
            if let Ok(mut bytes) = msg.write_to_bytes() {
                if let Some(enc) = &mut sink.key.lock().await.as_mut() {
                    bytes = enc.enc(&bytes);
                }
                match &mut sink.tx {
                    SinkType::TcpStream(s) => {
                        allow_err!(s.send(Bytes::from(bytes)).await);
                    }
                    SinkType::Ws(ws) => {
                        allow_err!(ws.send(tungstenite::Message::Binary(bytes)).await);
                    }
                }
            }
        }
    }

    #[inline]
    async fn send_to_tcp_sync(
        &mut self,
        msg: RendezvousMessage,
        addr: SocketAddr,
    ) -> ResultType<()> {
        let Some(msg) = self.answer_webrtc_controller(msg, addr).await else {
            return Ok(());
        };
        let mut sink = self.tcp_punch.lock().await.remove(&try_into_v4(addr));
        Self::send_to_sink(&mut sink, msg).await;
        Ok(())
    }

    #[inline]
    async fn handle_tcp_punch_hole_request(
        &mut self,
        addr: SocketAddr,
        ph: PunchHoleRequest,
        key: &str,
        ws: bool,
    ) -> ResultType<()> {
        let id = ph.id.clone();
        let (msg, to_addr) = self.handle_punch_hole_request(addr, ph, key, ws).await?;
        if let Some((peer_addr, stream)) = to_addr {
            // before the device can answer with a session of its own
            if let Some(approver) = &self.approver {
                approver.request_forwarded(addr, id);
            }
            self.send_to_peer(msg, peer_addr, stream);
        } else {
            self.send_to_tcp_sync(msg, addr).await?;
        }
        Ok(())
    }

    #[inline]
    async fn handle_udp_punch_hole_request(
        &mut self,
        addr: SocketAddr,
        ph: PunchHoleRequest,
        key: &str,
    ) -> ResultType<()> {
        let (msg, to_addr) = self.handle_punch_hole_request(addr, ph, key, false).await?;
        let (addr, stream) = to_addr.unwrap_or((addr, None));
        self.send_to_peer(msg, addr, stream);
        Ok(())
    }

    async fn check_ip_blocker(&self, ip: &str, id: &str) -> bool {
        let mut lock = IP_BLOCKER.lock().await;
        let now = Instant::now();
        if let Some(old) = lock.get_mut(ip) {
            let counter = &mut old.0;
            if counter.1.elapsed().as_secs() > IP_BLOCK_DUR {
                counter.0 = 0;
            } else if counter.0 > 30 {
                return false;
            }
            counter.0 += 1;
            counter.1 = now;

            let counter = &mut old.1;
            let is_new = counter.0.get(id).is_none();
            if counter.1.elapsed().as_secs() > DAY_SECONDS {
                counter.0.clear();
            } else if counter.0.len() > 300 {
                return !is_new;
            }
            if is_new {
                counter.0.insert(id.to_owned());
            }
            counter.1 = now;
        } else {
            lock.insert(ip.to_owned(), ((0, now), (Default::default(), now)));
        }
        true
    }

    fn parse_relay_servers(&mut self, relay_servers: &str) {
        let rs = get_servers(relay_servers, "relay-servers");
        self.relay_servers0 = Arc::new(rs);
        self.relay_servers = self.relay_servers0.clone();
    }

    fn get_relay_server(&self, _pa: IpAddr, _pb: IpAddr) -> String {
        if self.relay_servers.is_empty() {
            return "".to_owned();
        } else if self.relay_servers.len() == 1 {
            return self.relay_servers[0].clone();
        }
        let i = ROTATION_RELAY_SERVER.fetch_add(1, Ordering::SeqCst) % self.relay_servers.len();
        self.relay_servers[i].clone()
    }

    /// Tells the relays to accept the session `uuid`, which is about to be passed on to a client. They come from the
    /// configuration only, never from a message.
    fn approve_relay(&self, uuid: &str) {
        let Some(approver) = &self.approver else {
            return;
        };
        let mut relays: Vec<String> = self
            .relay_servers0
            .iter()
            // given to the clients in place of the relay when the device is in the LAN of --mask
            .chain(Some(&self.inner.local_ip).filter(|ip| !ip.is_empty()))
            .map(|x| {
                if x.contains(':') {
                    x.clone()
                } else {
                    format!("{}:{}", x, config::RELAY_PORT)
                }
            })
            .collect();
        if self.relay_servers0.is_empty() {
            relays.push(self.default_relay.clone());
        }
        relays.sort();
        relays.dedup();
        approver.approve(uuid, relays);
    }

    async fn check_cmd(&self, cmd: &str) -> String {
        use std::fmt::Write as _;

        let mut res = "".to_owned();
        let mut fds = cmd.trim().split(' ');
        match fds.next() {
            Some("h") => {
                res = format!(
                    "{}\n{}\n{}\n{}\n{}\n{}\n{}\n",
                    "relay-servers(rs) <separated by ,>",
                    "reload-geo(rg)",
                    "ip-blocker(ib) [<ip>|<number>] [-]",
                    "ip-changes(ic) [<id>|<number>] [-]",
                    "punch-requests(pr) [<number>] [-]",
                    "always-use-relay(aur)",
                    "test-geo(tg) <ip1> <ip2>"
                )
            }
            Some("relay-servers" | "rs") => {
                if let Some(rs) = fds.next() {
                    self.tx.send(Data::RelayServers0(rs.to_owned())).ok();
                } else {
                    for ip in self.relay_servers.iter() {
                        let _ = writeln!(res, "{ip}");
                    }
                }
            }
            Some("ip-blocker" | "ib") => {
                let mut lock = IP_BLOCKER.lock().await;
                lock.retain(|&_, (a, b)| {
                    a.1.elapsed().as_secs() <= IP_BLOCK_DUR
                        || b.1.elapsed().as_secs() <= DAY_SECONDS
                });
                res = format!("{}\n", lock.len());
                let ip = fds.next();
                let mut start = ip.map(|x| x.parse::<i32>().unwrap_or(-1)).unwrap_or(-1);
                if start < 0 {
                    if let Some(ip) = ip {
                        if let Some((a, b)) = lock.get(ip) {
                            let _ = writeln!(
                                res,
                                "{}/{}s {}/{}s",
                                a.0,
                                a.1.elapsed().as_secs(),
                                b.0.len(),
                                b.1.elapsed().as_secs()
                            );
                        }
                        if fds.next() == Some("-") {
                            lock.remove(ip);
                        }
                    } else {
                        start = 0;
                    }
                }
                if start >= 0 {
                    let mut it = lock.iter();
                    for i in 0..(start + 10) {
                        let x = it.next();
                        if x.is_none() {
                            break;
                        }
                        if i < start {
                            continue;
                        }
                        if let Some((ip, (a, b))) = x {
                            let _ = writeln!(
                                res,
                                "{}: {}/{}s {}/{}s",
                                ip,
                                a.0,
                                a.1.elapsed().as_secs(),
                                b.0.len(),
                                b.1.elapsed().as_secs()
                            );
                        }
                    }
                }
            }
            Some("ip-changes" | "ic") => {
                let mut lock = IP_CHANGES.lock().await;
                lock.retain(|&_, v| v.0.elapsed().as_secs() < IP_CHANGE_DUR_X2 && v.1.len() > 1);
                res = format!("{}\n", lock.len());
                let id = fds.next();
                let mut start = id.map(|x| x.parse::<i32>().unwrap_or(-1)).unwrap_or(-1);
                if !(0..=10_000_000).contains(&start) {
                    if let Some(id) = id {
                        if let Some((tm, ips)) = lock.get(id) {
                            let _ = writeln!(res, "{}s {:?}", tm.elapsed().as_secs(), ips);
                        }
                        if fds.next() == Some("-") {
                            lock.remove(id);
                        }
                    } else {
                        start = 0;
                    }
                }
                if start >= 0 {
                    let mut it = lock.iter();
                    for i in 0..(start + 10) {
                        let x = it.next();
                        if x.is_none() {
                            break;
                        }
                        if i < start {
                            continue;
                        }
                        if let Some((id, (tm, ips))) = x {
                            let _ = writeln!(res, "{}: {}s {:?}", id, tm.elapsed().as_secs(), ips,);
                        }
                    }
                }
            }
            Some("punch-requests" | "pr") => {
                use std::fmt::Write as _;
                let mut lock = PUNCH_REQS.lock().await;
                let arg = fds.next();
                if let Some("-") = arg {
                    lock.clear();
                } else {
                    let mut start = arg.and_then(|x| x.parse::<usize>().ok()).unwrap_or(0);
                    let mut page_size = fds
                        .next()
                        .and_then(|x| x.parse::<usize>().ok())
                        .unwrap_or(10);
                    if page_size == 0 {
                        page_size = 10;
                    }
                    for (_, e) in lock.iter().enumerate().skip(start).take(page_size) {
                        let age = e.tm.elapsed();
                        let event_system = std::time::SystemTime::now() - age;
                        let event_iso = chrono::DateTime::<chrono::Utc>::from(event_system)
                            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                        let _ = writeln!(
                            res,
                            "{} {} -> {}@{}",
                            event_iso, e.from_ip, e.to_id, e.to_ip
                        );
                    }
                }
            }
            Some("always-use-relay" | "aur") => {
                if let Some(rs) = fds.next() {
                    if rs.to_uppercase() == "Y" {
                        ALWAYS_USE_RELAY.store(true, Ordering::SeqCst);
                    } else {
                        ALWAYS_USE_RELAY.store(false, Ordering::SeqCst);
                    }
                    self.tx.send(Data::RelayServers0(rs.to_owned())).ok();
                } else {
                    let _ = writeln!(
                        res,
                        "ALWAYS_USE_RELAY: {:?}",
                        ALWAYS_USE_RELAY.load(Ordering::SeqCst)
                    );
                }
            }
            Some("test-geo" | "tg") => {
                if let Some(rs) = fds.next() {
                    if let Ok(a) = rs.parse::<IpAddr>() {
                        if let Some(rs) = fds.next() {
                            if let Ok(b) = rs.parse::<IpAddr>() {
                                res = format!("{:?}", self.get_relay_server(a, b));
                            }
                        } else {
                            res = format!("{:?}", self.get_relay_server(a, a));
                        }
                    }
                }
            }
            _ => {}
        }
        res
    }

    async fn handle_listener2(&self, stream: TcpStream, addr: SocketAddr) {
        let mut rs = self.clone();
        let ip = try_into_v4(addr).ip();
        if ip.is_loopback() {
            tokio::spawn(async move {
                let mut stream = stream;
                let mut buffer = [0; 1024];
                if let Ok(Ok(n)) = timeout(1000, stream.read(&mut buffer[..])).await {
                    if let Ok(data) = std::str::from_utf8(&buffer[..n]) {
                        let res = rs.check_cmd(data).await;
                        stream.write(res.as_bytes()).await.ok();
                    }
                }
            });
            return;
        }
        let stream = FramedStream::from(stream, addr);
        tokio::spawn(async move {
            let mut stream = stream;
            if let Some(Ok(bytes)) = stream.next_timeout(30_000).await {
                if let Ok(msg_in) = RendezvousMessage::parse_from_bytes(&bytes) {
                    match msg_in.union {
                        Some(rendezvous_message::Union::TestNatRequest(_)) => {
                            let mut msg_out = RendezvousMessage::new();
                            msg_out.set_test_nat_response(TestNatResponse {
                                port: addr.port() as _,
                                ..Default::default()
                            });
                            stream.send(&msg_out).await.ok();
                        }
                        Some(rendezvous_message::Union::OnlineRequest(or)) => {
                            allow_err!(rs.handle_online_request(&mut stream, or.peers, addr).await);
                        }
                        _ => {}
                    }
                }
            }
        });
    }

    async fn handle_listener(&self, stream: TcpStream, addr: SocketAddr, key: &str, ws: bool) {
        log::debug!("Tcp connection from {:?}, ws: {}", addr, ws);
        let mut rs = self.clone();
        let key = key.to_owned();
        tokio::spawn(async move {
            allow_err!(rs.handle_listener_inner(stream, addr, &key, ws).await);
        });
    }

    /// The next message of a connection, None to close it. Writes what is due to the peer registered on it meanwhile.
    async fn next_message<T>(
        next: impl std::future::Future<Output = Option<T>>,
        registration: &mut Option<StreamRegistration>,
        sink: &mut Option<Sink>,
    ) -> Option<T> {
        let deadline = tokio::time::Instant::now() + STREAM_READ_TIMEOUT;
        tokio::pin!(next);
        loop {
            let push = tokio::select! {
                res = timeout_at(deadline, &mut next) => return res.ok().flatten(),
                push = StreamRegistration::next_push(registration) => push?,
            };
            tokio::time::timeout(STREAM_WRITE_TIMEOUT, Self::push_to_sink(sink, push))
                .await
                .ok()?;
        }
    }

    async fn push_to_sink(sink: &mut Option<Sink>, push: Push) {
        match (push, sink.as_mut().map(|sink| &mut sink.tx)) {
            (Push::Msg(msg), _) => Self::send_to_sink(sink, msg).await,
            // never encrypted: the client looks for a frame without content
            (Push::Heartbeat, Some(SinkType::TcpStream(s))) => {
                allow_err!(s.send(Bytes::new()).await)
            }
            (Push::Heartbeat, Some(SinkType::Ws(ws))) => {
                allow_err!(ws.send(tungstenite::Message::Binary(Vec::new())).await)
            }
            (Push::Heartbeat, None) => {}
        }
    }

    #[inline]
    async fn handle_listener_inner(
        &mut self,
        stream: TcpStream,
        mut addr: SocketAddr,
        key: &str,
        ws: bool,
    ) -> ResultType<()> {
        let mut sink;
        let mut registration = None;
        if ws {
            use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
            let callback = |req: &Request, response: Response| {
                addr = crate::client_addr::client_addr(addr, req.headers());
                Ok(response)
            };
            let ws_stream = tokio_tungstenite::accept_hdr_async(stream, callback).await?;
            let (a, mut b) = ws_stream.split();
            sink = Some(Sink {
                tx: SinkType::Ws(a),
                key: Arc::new(Mutex::new(None)),
            });
            while let Some(Ok(msg)) =
                Self::next_message(b.next(), &mut registration, &mut sink).await
            {
                if let tungstenite::Message::Binary(bytes) = msg {
                    if !self
                        .handle_tcp(&bytes, &mut sink, addr, key, ws, &mut registration)
                        .await
                    {
                        break;
                    }
                }
            }
        } else {
            let (a, mut b) = Framed::new(stream, BytesCodec::new()).split();
            let enc = Arc::new(Mutex::new(None));
            sink = Some(Sink {
                tx: SinkType::TcpStream(a),
                key: enc.clone(),
            });
            // Avoid key exchange if answering on nat helper port
            if !key.is_empty() {
                self.key_exchange_phase1(addr, &mut sink).await;
            }
            while let Some(Ok(mut bytes)) =
                Self::next_message(b.next(), &mut registration, &mut sink).await
            {
                let mut enc_lock = enc.lock().await;
                if enc_lock.is_some() {
                    if enc_lock.as_mut().unwrap().dec(&mut bytes).is_err() {
                        log::warn!("Decryption error from {}", addr);
                        break;
                    }
                }
                drop(enc_lock);
                if !self
                    .handle_tcp(&bytes, &mut sink, addr, key, ws, &mut registration)
                    .await
                {
                    break;
                }
            }
        }
        if let Some(registration) = registration {
            registration.end().await;
        }
        if sink.is_none() {
            self.tcp_punch.lock().await.remove(&try_into_v4(addr));
            self.webrtc.lock().await.remove(&try_into_v4(addr));
        }
        log::debug!("Tcp connection from {:?} closed", addr);
        Ok(())
    }

    #[inline]
    async fn get_pk(&mut self, version: &str, id: String) -> Bytes {
        if version.is_empty() || self.inner.sk.is_none() {
            Bytes::new()
        } else {
            match self.pm.get(&id).await {
                Some(peer) => {
                    let pk = peer.read().await.pk.clone();
                    sign::sign(
                        &IdPk {
                            id,
                            pk,
                            ..Default::default()
                        }
                        .write_to_bytes()
                        .unwrap_or_default(),
                        self.inner.sk.as_ref().unwrap(),
                    )
                    .into()
                }
                _ => Bytes::new(),
            }
        }
    }

    #[inline]
    fn get_server_sk(key: &str) -> (String, Option<sign::SecretKey>) {
        let mut out_sk = None;
        let mut key = key.to_owned();
        if let Ok(sk) = base64::decode(&key) {
            if sk.len() == sign::SECRETKEYBYTES {
                log::info!("The key is a crypto private key");
                key = base64::encode(&sk[(sign::SECRETKEYBYTES / 2)..]);
                let mut tmp = [0u8; sign::SECRETKEYBYTES];
                tmp[..].copy_from_slice(&sk);
                out_sk = Some(sign::SecretKey(tmp));
            }
        }

        if key.is_empty() || key == "-" || key == "_" {
            let (pk, sk) = crate::common::gen_sk(0);
            out_sk = sk;
            if !key.is_empty() {
                key = pk;
            }
        }

        if !key.is_empty() {
            log::info!("Key: {}", key);
        }
        (key, out_sk)
    }

    /// The private key of `-k <public key>`, if the data directory holds it.
    fn sk_of(key: &str) -> Option<sign::SecretKey> {
        if !std::path::Path::new("id_ed25519").exists() {
            return None;
        }
        let (pk, sk) = crate::common::gen_sk(0);
        sk.filter(|_| pk == key)
    }

    #[inline]
    fn is_lan(&self, addr: SocketAddr) -> bool {
        if let Some(network) = &self.inner.mask {
            match addr {
                SocketAddr::V4(v4_socket_addr) => {
                    return network.contains(*v4_socket_addr.ip());
                }

                SocketAddr::V6(v6_socket_addr) => {
                    if let Some(v4_addr) = v6_socket_addr.ip().to_ipv4() {
                        return network.contains(v4_addr);
                    }
                }
            }
        }
        false
    }

    async fn key_exchange_phase1(&mut self, addr: SocketAddr, sink: &mut Option<Sink>) {
        let mut msg_out = RendezvousMessage::new();
        log::debug!("KeyExchange phase 1: send our pk for this tcp connection in a message signed with our server key");
        let sk = &self.inner.sk;
        match sk {
            Some(sk) => {
                let our_pk_b = kx_server_pk(&self.inner.secure_tcp_pk_b);
                let sm = sign::sign(&our_pk_b, &sk);
                let mut params = KX_PARAMS_DOMAIN.to_vec();
                params.extend(
                    KxParams {
                        pk: our_pk_b.to_vec().into(),
                        version: KX_VERSION_LATEST,
                        ..Default::default()
                    }
                    .write_to_bytes()
                    .unwrap_or_default(),
                );

                msg_out.set_key_exchange(KeyExchange {
                    keys: vec![Bytes::from(sm)],
                    version: KX_VERSION_LATEST,
                    signed_params: Bytes::from(sign::sign(&params, &sk)),
                    ..Default::default()
                });
                log::trace!(
                    "KeyExchange {:?} -> bytes: {:?}",
                    addr,
                    hex::encode(Bytes::from(msg_out.write_to_bytes().unwrap()))
                );
                Self::send_to_sink(sink, msg_out).await;
            }
            None => {}
        }
    }
}

async fn check_relay_servers(rs0: Arc<RelayServers>, tx: Sender) {
    let mut futs = Vec::new();
    let rs = Arc::new(Mutex::new(Vec::new()));
    for x in rs0.iter() {
        let mut host = x.to_owned();
        if !host.contains(':') {
            host = format!("{}:{}", host, config::RELAY_PORT);
        }
        let rs = rs.clone();
        let x = x.clone();
        futs.push(tokio::spawn(async move {
            if FramedStream::new(&host, None, CHECK_RELAY_TIMEOUT)
                .await
                .is_ok()
            {
                rs.lock().await.push(x);
            }
        }));
    }
    join_all(futs).await;
    log::debug!("check_relay_servers");
    let rs = std::mem::take(&mut *rs.lock().await);
    if !rs.is_empty() {
        tx.send(Data::RelayServers(rs)).ok();
    }
}

// temp solution to solve udp socket failure
async fn test_hbbs(addr: SocketAddr) -> ResultType<()> {
    let mut addr = addr;
    if addr.ip().is_unspecified() {
        addr.set_ip(if addr.is_ipv4() {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        } else {
            IpAddr::V6(Ipv6Addr::LOCALHOST)
        });
    }

    let mut socket = FramedSocket::new(config::Config::get_any_listen_addr(addr.is_ipv4())).await?;
    let mut msg_out = RendezvousMessage::new();
    msg_out.set_register_peer(RegisterPeer {
        id: "(:test_hbbs:)".to_owned(),
        ..Default::default()
    });
    let mut last_time_recv = Instant::now();

    let mut timer = interval(Duration::from_secs(1));
    loop {
        tokio::select! {
          _ = timer.tick() => {
              if last_time_recv.elapsed().as_secs() > 12 {
                  bail!("Timeout of test_hbbs");
              }
              socket.send(&msg_out, addr).await?;
          }
          Some(Ok((bytes, _))) = socket.next() => {
              if let Ok(msg_in) = RendezvousMessage::parse_from_bytes(&bytes) {
                 log::trace!("Recv {:?} of test_hbbs", msg_in);
                 last_time_recv = Instant::now();
              }
          }
        }
    }
}

async fn create_udp_listener(port: i32, rmem: usize) -> ResultType<FramedSocket> {
    let addr = SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), port as _);
    if let Ok(s) = FramedSocket::new_reuse(&addr, true, rmem).await {
        log::debug!("listen on udp {:?}", s.local_addr());
        return Ok(s);
    }
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port as _);
    let s = FramedSocket::new_reuse(&addr, true, rmem).await?;
    log::debug!("listen on udp {:?}", s.local_addr());
    Ok(s)
}

#[inline]
async fn create_tcp_listener(port: i32) -> ResultType<TcpListener> {
    let s = listen_any(port as _).await?;
    log::debug!("listen on tcp {:?}", s.local_addr());
    Ok(s)
}

/// The ephemeral public key as advertised to clients: bit 255 is ignored by X25519, so setting it
/// costs nothing to legacy clients, while version 1 clients take it as "signed parameters required",
/// which stops a man in the middle from stripping them.
fn kx_server_pk(pk: &box_::PublicKey) -> [u8; 32] {
    let mut pk = pk.0;
    pk[31] |= 0x80;
    pk
}

fn get_symetric_key_from_msg(
    our_sk_b: [u8; 32],
    their_pk_b: [u8; 32],
    sealed_value: &[u8; 48],
) -> Option<[u8; 32]> {
    let their_pk_b = box_::PublicKey(their_pk_b);
    let nonce = box_::Nonce([0u8; box_::NONCEBYTES]);
    let sk = box_::SecretKey(our_sk_b);
    let key = box_::open(sealed_value, &nonce, &their_pk_b, &sk).ok()?;
    <[u8; 32]>::try_from(&key[..]).ok()
}

#[cfg(test)]
mod key_exchange_tests {
    use super::*;

    /// Same construction as the client's `create_symmetric_key_msg` (rustdesk `src/common.rs`).
    fn client_seal(server_pk: [u8; 32]) -> ([u8; 32], Vec<u8>, secretbox::Key) {
        let their_pk_b = box_::PublicKey(server_pk);
        let (our_pk_b, our_sk_b) = box_::gen_keypair();
        let key = secretbox::gen_key();
        let nonce = box_::Nonce([0u8; box_::NONCEBYTES]);
        let sealed = box_::seal(&key.0, &nonce, &their_pk_b, &our_sk_b);
        (our_pk_b.0, sealed, key)
    }

    #[test]
    fn server_recovers_the_key_sealed_by_the_client() {
        let (server_pk, server_sk) = box_::gen_keypair();
        let (client_pk, sealed, key) = client_seal(server_pk.0);
        let sealed: [u8; 48] = sealed.try_into().unwrap();
        assert_eq!(
            get_symetric_key_from_msg(server_sk.0, client_pk, &sealed),
            Some(key.0)
        );
    }

    #[test]
    fn corrupted_box_is_rejected_without_panicking() {
        let (server_pk, server_sk) = box_::gen_keypair();
        let (client_pk, sealed, _) = client_seal(server_pk.0);
        let mut sealed: [u8; 48] = sealed.try_into().unwrap();
        sealed[0] ^= 0xff;
        assert_eq!(
            get_symetric_key_from_msg(server_sk.0, client_pk, &sealed),
            None
        );
    }

    #[test]
    fn box_from_another_peer_key_is_rejected() {
        let (server_pk, server_sk) = box_::gen_keypair();
        let (_, sealed, _) = client_seal(server_pk.0);
        let (other_pk, _) = box_::gen_keypair();
        let sealed: [u8; 48] = sealed.try_into().unwrap();
        assert_eq!(
            get_symetric_key_from_msg(server_sk.0, other_pk.0, &sealed),
            None
        );
    }

    #[test]
    fn phase1_message_is_signed_by_the_server_key() {
        let (server_sign_pk, server_sign_sk) = sign::gen_keypair();
        let (kx_pk, _) = box_::gen_keypair();
        let signed = sign::sign(&kx_pk.0, &server_sign_sk);
        // what the client does: verify with the server's public key, recover the X25519 key
        assert_eq!(
            sign::verify(&signed, &server_sign_pk).unwrap(),
            kx_pk.0.to_vec()
        );
        let (wrong_pk, _) = sign::gen_keypair();
        assert!(sign::verify(&signed, &wrong_pk).is_err());
    }

    #[test]
    fn flagged_server_key_still_opens_what_the_client_sealed_to_it() {
        let (server_pk, server_sk) = box_::gen_keypair();
        let flagged = kx_server_pk(&server_pk);
        assert_ne!(flagged, server_pk.0);
        assert_eq!(flagged[31] & 0x80, 0x80);
        // the client seals to the advertised (flagged) key; bit 255 does not take part in X25519
        let (client_pk, sealed, key) = client_seal(flagged);
        let sealed: [u8; 48] = sealed.try_into().unwrap();
        assert_eq!(
            get_symetric_key_from_msg(server_sk.0, client_pk, &sealed),
            Some(key.0)
        );
    }

    #[test]
    fn version_1_streams_interoperate_between_client_and_server() {
        let (server_pk, _) = box_::gen_keypair();
        let server_pk = kx_server_pk(&server_pk);
        let (client_pk, _, key) = client_seal(server_pk);
        let transcript = || KxTranscript {
            initiator_pk: &client_pk,
            responder_pk: &server_pk,
            advertised: KX_VERSION_LATEST,
            picked: 1,
        };
        let mut client = Encrypt::new_split(key.clone(), true, &transcript()).unwrap();
        let mut server = Encrypt::new_split(key, false, &transcript()).unwrap();

        let mut up = hbb_common::bytes::BytesMut::from(&client.enc(b"hello server")[..]);
        server.dec(&mut up).unwrap();
        assert_eq!(&up[..], b"hello server");
        let mut down = hbb_common::bytes::BytesMut::from(&server.enc(b"hello client")[..]);
        client.dec(&mut down).unwrap();
        assert_eq!(&down[..], b"hello client");
    }

    #[test]
    fn version_1_and_version_0_keys_are_not_interchangeable() {
        let (server_pk, _) = box_::gen_keypair();
        let (client_pk, _, key) = client_seal(server_pk.0);
        let mut v0 = Encrypt::new(key.clone());
        let mut v1 = Encrypt::new_split(
            key,
            false,
            &KxTranscript {
                initiator_pk: &client_pk,
                responder_pk: &server_pk.0,
                advertised: KX_VERSION_LATEST,
                picked: 1,
            },
        )
        .unwrap();
        let mut msg = hbb_common::bytes::BytesMut::from(&v0.enc(b"x")[..]);
        assert!(v1.dec(&mut msg).is_err());
    }
}
