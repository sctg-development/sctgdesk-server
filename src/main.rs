// https://tools.ietf.org/rfc/rfc5128.txt
// https://blog.csdn.net/bytxl/article/details/44344855

use flexi_logger::*;
use hbb_common::{bail, config::RENDEZVOUS_PORT, ResultType};
use hbbs::{common::*, *};
use rocket::{
    config::LogLevel,
    data::{Limits, ToByteUnit},
};

use std::thread;
mod json_log;
use sctgdesk_api_server::build_rocket;

const RMEM: usize = 0;
const API_PORT: i32 = 21114;

/// The Rocket `secret_key` (signs the private cookies): `ROCKET_SECRET_KEY` when set,
/// else `secret_key.txt` next to the database, created with a random key on first start.
/// It used to be one constant in the source, the same on every deployment.
fn get_or_create_secret_key() -> String {
    use base64::prelude::{Engine as _, BASE64_STANDARD};
    use hbb_common::rand::RngCore;
    if let Ok(key) = std::env::var("ROCKET_SECRET_KEY") {
        if !key.is_empty() {
            return key;
        }
    }
    let path = "secret_key.txt";
    if let Ok(key) = std::fs::read_to_string(path) {
        let key = key.trim().to_string();
        if !key.is_empty() {
            return key;
        }
    }
    let mut bytes = [0u8; 64];
    hbb_common::rand::thread_rng().fill_bytes(&mut bytes);
    let key = BASE64_STANDARD.encode(bytes);
    match std::fs::write(path, &key) {
        Ok(()) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
            }
        }
        Err(e) => {
            hbb_common::log::error!("cannot persist {path}: {e}; the key changes at every start")
        }
    }
    key
}

fn get_rocket_log_level() -> LogLevel {
    let log_level_env = std::env::var("RUST_LOG").unwrap_or_else(|_| "info".to_string());
    match log_level_env.as_str() {
        "off" => return LogLevel::Off,
        "error" => return LogLevel::Critical,
        "warn" => return LogLevel::Normal,
        "info" => return LogLevel::Normal,
        "debug" => return LogLevel::Debug,
        "trace" => return LogLevel::Debug,
        _ => return LogLevel::Off,
    }
}
#[rocket::main]
async fn start_rocket() -> ResultType<()> {
    let port = get_arg_or("api-port", API_PORT.to_string()).parse::<i32>()?;
    // --logged-in-only validates tokens against this server; follow --api-port, a reverse proxy
    // in front of the API usually speaks TLS and cannot be reached in clear text.
    if std::env::var("API_SERVER").map_or(true, |v| v.is_empty()) {
        std::env::set_var("API_SERVER", format!("http://127.0.0.1:{port}"));
    }
    let figment = rocket::Config::figment()
        .merge(("address", "0.0.0.0"))
        .merge(("port", port))
        .merge(("log_level", get_rocket_log_level()))
        .merge(("secret_key", get_or_create_secret_key()))
        .merge((
            "ident",
            format!("SCTGDeskServer/{}", env!("CARGO_PKG_VERSION")),
        ))
        .merge(("limits", Limits::new().limit("json", 2.mebibytes())));
    let _rocket = build_rocket(figment).await.ignite().await?.launch().await;
    Ok(())
}

fn log_format(
    write: &mut dyn std::io::Write,
    now: &mut DeferredNow,
    record: &Record,
) -> Result<(), std::io::Error> {
    let file = record.file().unwrap_or("unknown");
    let line = record.line().unwrap_or(0);
    let file = file.rsplitn(2, '/').next().unwrap_or(file); // Obtenez seulement le nom du fichier, pas le chemin complet
    let timestamp = now.now().to_string();
    write!(
        write,
        "{} [{}] {}:{} - {}",
        timestamp,
        record.level(),
        file,
        line,
        json_log::message(record)
    )
}

/// As a Windows service (`hbbs --windows-service`, see docs/windows.md) the program talks to the service manager and
/// runs `run_server` as its body; otherwise it is the usual console program.
fn main() -> ResultType<()> {
    enter_data_dir()?;
    if hbbs::windows_service::requested() {
        return hbbs::windows_service::run("hbbs", run_server);
    }
    run_server()
}

fn run_server() -> ResultType<()> {
    let logger = Logger::try_with_env_or_str("info")?;
    // a service has no console: its log goes to files (rotated) in the data directory
    let logger = match hbbs::windows_service::log_dir() {
        Some(dir) => logger
            .log_to_file(
                FileSpec::default()
                    .directory(dir)
                    .basename("hbbs")
                    .suppress_timestamp(),
            )
            .rotate(
                Criterion::Size(10_000_000),
                Naming::Numbers,
                Cleanup::KeepLogFiles(5),
            )
            .append(),
        None => logger.log_to_stdout(),
    };
    let _logger = logger
        .format(json_log::format_or(log_format))
        .write_mode(WriteMode::Async)
        .start()?;
    let args = format!(
        "-c --config=[FILE] +takes_value 'Sets a custom config file'
        -a, --api-port=[NUMBER(default={API_PORT})] 'Sets the listening port of API server'
        -p, --port=[NUMBER(default={RENDEZVOUS_PORT})] 'Sets the listening port'
        -s, --serial=[NUMBER(default=0)] 'Sets configure update serial number'
        -R, --rendezvous-servers=[HOSTS] 'Sets rendezvous servers, separated by comma'
        -u, --software-url=[URL] 'Sets download url of RustDesk software of newest version'
        -r, --relay-servers=[HOST] 'Sets the default relay servers, separated by comma'
        -M, --rmem=[NUMBER(default={RMEM})] 'Sets UDP recv buffer size, set system rmem_max first, e.g., sudo sysctl -w net.core.rmem_max=52428800. vi /etc/sysctl.conf, net.core.rmem_max=52428800, sudo sysctl –p'
        , --mask=[MASK] 'Determine if the connection comes from LAN, e.g. 192.168.0.0/16'
        -k, --key=[KEY] 'Only allow the client with the same key'
        , --logged-in-only 'Only allow logged in user to control'
        , --online-logged-in-only 'Only tell which devices are online to the addresses of logged in users; can also be set with ONLINE_LOGGED_IN_ONLY=Y'
        , --relay-approval 'Tells the relays which sessions to accept: start hbbr with it too; can also be set with RELAY_APPROVAL=Y'
        , --allow-remote-backup 'Lets an administrator download a backup (database, key pair and configuration) with GET /api/backup; can also be set with ALLOW_REMOTE_BACKUP=Y'
        , --windows-service 'Runs hbbs as a Windows service (put it in the binPath of sc.exe create, not for a console)'
        , --require-kx-v1 'Refuse TCP key exchange version 0 (clients older than the signed key exchange); can also be set with REQUIRE_KX_V1=Y'",
    );
    init_args(&args, "hbbs", "RustDesk ID/Rendezvous Server");
    let port = get_arg_or("port", RENDEZVOUS_PORT.to_string()).parse::<i32>()?;
    if port < 3 {
        bail!("Invalid port");
    }
    let rmem = get_arg("rmem").parse::<usize>().unwrap_or(RMEM);
    let serial: i32 = get_arg("serial").parse().unwrap_or(0);

    std::env::set_var("MAIN_PKG_VERSION", env!("CARGO_PKG_VERSION"));
    let handle = thread::spawn(|| {
        let rt = rocket::tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let _ = sctgdesk_api_server::ApiState::new_with_db("db_v2.sqlite3").await;
        });
    });
    handle.join().unwrap();
    let rocket_thread = thread::spawn(|| {
        let _ = start_rocket();
    });

    RendezvousServer::start(port, serial, &get_arg_or("key", "-".to_owned()), rmem)?;
    let _ = rocket_thread.join();
    Ok(())
}
