# Deploying a server

This guide takes a server from nothing to a production setup: install, key, ports, TLS, login, updates, backup and
rollback. The [README](https://github.com/sctg-development/sctgdesk-server#readme) has the short version.

## What runs where

| Binary | Role | Ports |
|---|---|---|
| `hbbs` | ID / rendezvous server, with the REST API and the web console | 21116 TCP+UDP, 21115, 21118 (WebSocket), 21114 (API) |
| `hbbr` | relay | 21117, 21119 (WebSocket) |

One `hbbs` and one `hbbr` are enough for a team. `hbbs` is told where the relay is with `-r <host[:port]>` (or
`RELAY`). Both keep their files in the **working directory**: the key pair `id_ed25519` / `id_ed25519.pub`, and for
`hbbs` the SQLite database `db_v2.sqlite3` (or the file of `DB_URL`).

## Install

### Packages (Linux, amd64 and arm64)

```sh
sudo apt install ./sctgdesk-server-hbbs_*.deb ./sctgdesk-server-hbbr_*.deb ./sctgdesk-server-utils_*.deb
# Fedora, RHEL: sudo dnf install ./sctgdesk-server-*.rpm
```

The packages contain static musl binaries (`/usr/bin/hbbs`, `hbbr`, `rustdesk-utils`) and the systemd units
`rustdesk-hbbs.service` and `rustdesk-hbbr.service`. They replace the former `rustdesk-server-*` packages, and use the
same directories: `/var/lib/rustdesk-server` (data, mode 700) and `/var/log/rustdesk-server` (logs).

- **A first install on an empty data directory works at once**: the services are enabled and started with the
  defaults, and `hbbs` creates a random key pair (`id_ed25519`, see [the key pair](#the-key-pair)). `hbbr` is started
  with `-k _`, which makes it use the same key.
- **An install that finds data starts nothing** (a migration from `rustdesk-server-*`, or a reinstall): the options of
  the old unit are not carried over, and a default `hbbs` takes the API port 21114, which a reverse proxy may hold.
  Set the options, then `systemctl enable --now rustdesk-hbbs rustdesk-hbbr`.
- An upgrade restarts the services that run; a removal stops and disables them and keeps the data.
- **Before every install, upgrade or migration the packages copy the data directory** to
  `/var/backups/sctgdesk-server/<date>/` (mode 700, the 3 latest are kept; the database with SQLite's backup).

#### Migrating from the former `rustdesk-server-*` packages

Installing `sctgdesk-server-*` removes the former packages. **Do not purge them** (`dpkg -P`, `apt purge`): their
`postrm` deletes the whole `/var/lib/rustdesk-server`, the database and the key pair included. If you do, restore from
`/var/backups/sctgdesk-server/`. A removal without purge leaves the data and the old units' drop-ins in place, and
`apt` keeps a `rc` entry for them, which is harmless.

### Options

The units read `/etc/default/sctgdesk-hbbs` and `/etc/default/sctgdesk-hbbr` (mode 600, kept by the package when you
edit them). `HBBS_ARGS` and `HBBR_ARGS` replace the arguments of the program; the other lines are environment
variables:

```sh
# /etc/default/sctgdesk-hbbs
HBBS_ARGS=-r relay.example.com -k <your-key> --logged-in-only --api-port=21113
OAUTH2_CREATE_USER=1
```

then `sudo systemctl restart rustdesk-hbbs`. The key is in this file, not in the unit, so keep it at mode 600: the
units and their drop-ins in `/etc/systemd/system` are readable by every user of the machine. For more than options
(a dedicated user, other limits) use `sudo systemctl edit rustdesk-hbbs`, which survives upgrades. The units run as
root, like the former packages; to run as a dedicated user, create it, give it the two directories and set `User=`
and `Group=`. The configuration files named in `Environment=` (`oauth2.toml`, `s3config.toml`) are relative to
`WorkingDirectory=/var/lib/rustdesk-server/`.

#### Pitfalls of `/etc/default/sctgdesk-hbbr`

- **`PORT` is the port of `hbbs`, not of `hbbr`.** `hbbr` listens on `PORT + 1` (the default `PORT` is 21116, so
  `hbbr` is on 21117 and its WebSocket port is 21119). Setting `PORT=21117` for `hbbr` makes it listen on 21118. To
  pick the exact port of the relay, use `HBBR_ARGS=-p 21117` instead (add `-k _` if you want to keep the key check).
- **`HBBR_ARGS` wins over `KEY`.** The unit sets `HBBR_ARGS=-k _` by default, which means "use the key pair
  `id_ed25519` of the working directory", so a `KEY=` line is ignored until you replace `HBBR_ARGS` (for instance
  `HBBR_ARGS=-k <your-key>`, or comment `KEY` out and keep the default).
- **What to put in the file.** Leave the tuning variables (`LIMIT_SPEED`, `TOTAL_BANDWIDTH`, `SINGLE_BANDWIDTH`,
  `DOWNGRADE_*`) unset unless you need another value: their defaults are logged at start. Set only what differs from
  the defaults: the key (once), `HEALTH_PORT` if you probe the relay, and `RUST_LOG`/`LOG_FORMAT`. The start-up log of
  `hbbr` shows the values it really uses.

### Archives (Windows, macOS, Linux)

Download the zip of your platform from the release, check it against `SHA256SUMS-*`, unpack it in the directory that
will hold the data and run `hbbr` and `hbbs -r <relay>` from there. On Windows, the programs run as services
themselves (`--windows-service`, created with `sc.exe`): see [On Windows](windows.md); open the ports in the Windows firewall. The Windows
binaries are signed by [SignPath.io](https://signpath.io), the macOS ones are signed and notarized: Gatekeeper checks
the notarization online the first time a downloaded program runs.

### Docker and Kubernetes

See the README for `docker compose`. The image keeps its data in `/usr/local/share/sctgdesk`: mount a volume there or
the key pair is lost with the container. `kubernetes/example.yaml` and `deploy/helm/sctgdesk` are starting points,
not tested recipes.

## The key pair

Clients encrypt their traffic to the key of `hbbs`. On the first start, `hbbs` creates `id_ed25519` and
`id_ed25519.pub` if they are missing; the content of the `.pub` file is the key you give to clients. To prepare a
pair yourself:

```sh
rustdesk-utils genkeypair
rustdesk-utils validatekeypair <public key> <secret key>
```

Write the two lines in `id_ed25519.pub` and `id_ed25519` (mode 600) in the data directory of **both** `hbbs` and
`hbbr`, or pass `-k <public key>` to both. **Back up `id_ed25519`**: if it changes, every client has to be configured
again. Never publish it, nor put it in a repository or an image.

## Ports and firewall

Open 21114-21119 (TCP) and 21116 (UDP) towards the Internet, or only 21115-21117 and 21116/UDP if you serve the
console and the web client through a reverse proxy on 443 (next section). Direct peer-to-peer connections need UDP;
`ALWAYS_USE_RELAY=Y` disables them if you prefer every session to go through your relay.

Check from another machine: `rustdesk-utils doctor <your server>`.

## Relay only the sessions of `hbbs`

By default `hbbr` joins any two connections that show the public key and the same session number, whether `hbbs` knows
the session or not. With `RELAY_APPROVAL=Y` (or `--relay-approval`) on **both** servers, `hbbs` approves a session when
it forwards it between a controller and a device, and `hbbr` refuses the others. The clients need no change.

- **Set it on `hbbs` first**, then on `hbbr`: a relay that expects approvals and gets none refuses every session. An
  `hbbr` without the option ignores them.
- Both servers need **the same key pair**: start `hbbr` with `-k _` or `-k <public key>`; `hbbs` needs the private half,
  in its data directory. `-k <private key>` works on both too. A server without a usable key does not start.
- `hbbs` sends the approvals to every relay of `-r` / `RELAY`, on its TCP port (21117), or to its own machine without
  that option. A relay that is only set in the clients gets none and refuses them. In containers, set `RELAY` to a name
  that `hbbs` can reach too.
- The clocks of the two servers may differ by up to 2 minutes.
- What an approval is worth depends on whom `hbbs` serves. Without `--logged-in-only`, anybody with the public key can
  ask for a session with a registered device. Use the two options together **to keep strangers off your relay**: `hbbs`
  then approves nothing for a client that is not logged in.
- To check it, connect to a device through the relay, then look in the log of `hbbr`: it says `RELAY_APPROVAL=Y` at the
  start, and "not approved by hbbs" for each session it refuses.

## TLS reverse proxy

The embedded API server speaks plain HTTP and has no protection against abuse. Browsers need **TLS** for the web
console and for the web client's WebSockets. Put a reverse proxy in front: it terminates TLS and forwards to
`hbbs` (API, 21114 or the `--api-port` you chose), 21118 (rendezvous WebSocket) and 21119 (relay WebSocket).

The web client (built by [custom builds](custom-builds.md#the-web-client)) talks to `wss://<rendezvous>:21120`
and `wss://<rendezvous>:21121`, so the proxy listens there. This HAProxy configuration is the one used in production,
as an example; adapt names, certificates and addresses:

```haproxy
global
    log /dev/log    local0
    chroot /var/lib/haproxy
    stats socket /run/haproxy/admin.sock mode 660 level admin expose-fd listeners
    user haproxy
    group haproxy
    daemon

defaults
    log global
    retries 2
    timeout connect 3000ms
    timeout server 5000ms
    timeout client 5000ms

frontend hbbs_wss
    bind 0.0.0.0:21120 ssl crt /etc/haproxy/hbb.pem
    default_backend hbbs_wss_backend

frontend hbbs_api_443
    mode http
    option forwardfor
    bind 0.0.0.0:443 ssl crt /etc/haproxy/api.pem
    http-request set-header X-Forwarded-Proto https
    filter compression
    compression algo gzip
    compression type text/css text/html text/javascript application/javascript text/plain text/xml application/json
    compression offload
    default_backend hbbs_api_backend

frontend hbbr_wss
    bind 0.0.0.0:21121 ssl crt /etc/haproxy/hbb.pem
    default_backend hbbr_wss_backend

backend hbbs_api_backend
    mode http
    server srv_main 127.0.0.1:21113     # hbbs --api-port=21113

backend hbbs_wss_backend
    server srv_main 127.0.0.1:21118

backend hbbr_wss_backend
    server srv_main 127.0.0.1:21119
```

### The address of the clients behind a proxy

On the WebSocket ports (21118, 21119) every connection comes from the proxy. To know the real address of the clients,
`hbbs` and `hbbr` read `X-Real-IP` and `X-Forwarded-For`, but only from the proxies listed in `TRUSTED_PROXIES`:

```
TRUSTED_PROXIES=127.0.0.1,10.0.0.0/8
```

The default is to trust nobody, and the address is then the one of the proxy. `hbbs` uses the address as one of the proofs
that a device is itself, so list a proxy **only if it sets one of these headers itself and removes or completes the one a
client sent**. The HAProxy example above does not: its WebSocket frontends forward the bytes without reading them. When
the two headers disagree, neither is believed.

Devices that use WebSocket ("Use WebSocket" in the client) register through the proxy too. With an untrusted proxy they
all have its address, and `hbbs` accepts about 30 registrations a minute and 300 different devices a day from one address:
with more than a few such devices, `TRUSTED_PROXIES` is needed. The proxy must also keep an idle WebSocket open for more
than 15 s, the time between two heartbeats.

Up to 1.1.16-sctg.17 these headers were believed from any client. If your proxy sets them, add `TRUSTED_PROXIES` when you
upgrade; otherwise `hbbs` says once in its log that it ignores them.

### Notes

Here `hbbs` is started with `--api-port=21113` so that the proxy can own 21114 and 443; the API is then not reachable
without TLS from outside, as long as the firewall does not open 21113. The timeouts above are short: raise
`timeout client` and `timeout server` if WebSocket sessions are cut. `hbbs` does not log the WebSocket rendezvous
requests, so look at the proxy's log when a web client cannot connect.

OIDC login builds its callback from the host the client used (`<host>/api/oidc/callback`), so the proxy has to pass
the `Host` header and `X-Forwarded-Proto` unchanged.

## Only logged-in users can control

`--logged-in-only` (`LOGGED_IN_ONLY=Y`) makes `hbbs` call `POST /api/currentUser` of its own API with the token the
client sends in its connection request or relay request. Without a token the client gets "The connection is not allowed. You have not
logged in."; with a token the API refuses, "Your session expired."; and "login server is unreachable" if the API does
not answer. The API must therefore be reachable by `hbbs` on the `--api-port` it was given.

The web client asks `GET /api/webclient` when it opens. With this option it shows only its login until the user signs
in, without the id field and the server settings. This is a matter of display: `hbbs` is what refuses the connection.
A web client built before this, or one in front of an older server, shows its usual page.

Sessions are stored in the database (a hash of the token, 90 days): restarting `hbbs` does not log anybody out.
Disabling or deleting a user ends its sessions at once, and a change of role applies to its next request.

### Only logged-in users see who is online

The clients ask on port 21115 which of the devices they list are online. That question carries no token, so by default
`hbbs` answers it to anybody who knows an id. With `--online-logged-in-only` (`ONLINE_LOGGED_IN_ONLY=Y`) it only
answers an address where a user is logged in, and tells everybody else that all the devices are offline. Use it
together with `--logged-in-only`: without that one, the answer to a connection request still tells whether a device is
online.

An address counts when:

- a device registered from it belongs to a user, that is, somebody logged in on it; or
- a request with a valid token came from it in the last 24 hours, to the API or, with `--logged-in-only`, to connect.

An IPv6 address stands for its /64 network. What to expect:

- Everybody behind the same public address (a company, a mobile operator) gets the answer that a logged-in user of
  that address gets. The server cannot tell them apart.
- **Behind a reverse proxy**, the API has to receive the address of the client in `X-Real-IP` (nginx:
  `proxy_set_header X-Real-IP $remote_addr;`, HAProxy: `http-request set-header X-Real-IP %[src]`). With a CDN in
  front, the proxy first has to restore the address of the client (nginx: `real_ip_header` and `set_real_ip_from`).
  Without it only the first rule and connection requests count.
- The web client and the clients with "Use WebSocket" ask through the proxy: list it in `TRUSTED_PROXIES` (see
  [above](#the-address-of-the-clients-behind-a-proxy)). Without it they have the address of the proxy. If that is the
  loopback, they see every device offline; if it is another address, all of them share it, and one logged-in user opens
  the answer to everybody.
- A logout does not close the answer at once: the address counts until the 24 hours are over, and a device keeps its
  owner. The devices of a disabled or deleted user stop counting immediately.
- `hbbs` has to see the addresses of the clients too. If a container network or a TCP proxy replaces them all with
  one address, everybody shares it and the option protects nothing.
- A device that registers is not affected by a restart of `hbbs`. A client that does not register, such as an iPhone,
  can show every device offline after a restart, on a new network, or if it reaches the API over IPv6 and `hbbs` over
  IPv4, until its next request with a token (opening the app, or a connection). Connections still work.
- With an API database other than that of `hbbs` (`DB_URL`), only the second rule counts.

## Users, groups and the console

Open `http://<server>:21114/` (or your TLS address), log in as `admin` with the default password `Hello,world!` and
**change it at once**: it is public. The console manages users, groups, devices and address books (read-only,
read-write or admin rules per user or group). The default `admin` is only created in a database without users: once
deleted it does not come back, and the last active administrator cannot be deleted, disabled or demoted. The API reference is at `/api/doc/` and in
[REST API](api.md).

### When a device changes its id

"Change ID" in the client renames the device on the server: it keeps its key, its owner and its groups. The request holds
no signature, so `hbbs` accepts it only with the uuid of the device and from the address the device last registered from.
A device that has just changed network has to register again first, and one that reaches `hbbs` over IPv4 for one and IPv6
for the other is refused.

The address books and the history of the connections keep the former id: edit the entries by hand. The former id is free
again, so another device can take it, and an entry that was not edited would then lead to that device.

## Login with OpenID Connect and OAuth2

Providers are listed in a TOML file (`oauth2.toml` is a commented example) named by `OAUTH2_CONFIG_FILE`:

```toml
[[provider]]
provider = "Github"                       # Github, Gitlab, Google, Facebook, or Custom for any OIDC server (Dex...)
authorization_url = "https://github.com/login/oauth/authorize"
token_exchange_url = "https://github.com/login/oauth/access_token"
app_id = "<client id>"
app_secret = "<client secret>"
scope = "read:user user:email"            # user:email is needed to read your verified addresses
op_auth_string = "oidc/github"            # what the client shows and sends
op = "github"
```

Register an application with the provider; its **redirect (callback) URL** is
`https://<your API host>/api/oidc/callback`. The file holds secrets: keep it out of
repositories and readable by the service user only. The native client and the web client both use this flow (the
client opens the provider's page, then polls `/api/oidc/auth-query`).

### How a sign-in finds its account

A provider account and a console account are linked by **verified e-mail address**, not by name.

1. The server takes the addresses the provider marks as verified. GitHub gives all of them, primary first (scope
   `user:email`; without it only the public address of the profile). OpenID Connect providers give the `email` claim,
   only when `email_verified` is `true`.
2. They are tried in this order, ignoring case. The first one used by a console account signs in that account. If
   two accounts use the same address with a different case, the sign-in is refused.
3. When no account matches, one is created for the primary address. It is named after the provider name, or after
   the address when that name is taken. With `OAUTH2_CREATE_USER=1` it is active, otherwise it stays disabled until
   an administrator enables it.

A refused sign-in is explained in the log of `hbbs`.

### Upgrading from 1.1.16-sctg.14 or earlier: breaking change

Up to `1.1.16-sctg.14` accounts were linked **by name**. **Check the e-mail address of every account that signs in
with a provider before you upgrade**, otherwise its owner gets a new, separate account (without the address book,
rights and group of the old one).

- Set, on each account (*Users* page of the console), an address that is verified at the provider. The default
  `admin` account has `admin@example.org`: change it if you sign in to it with a provider.
- Accounts created by a GitHub sign-in without a public address carry `tobefilled@world.com`: replace it.
- If you own several verified addresses, any of them works, but when they belong to different accounts the primary
  one wins.
- GitHub: add `user:email` to `scope`. People are asked to authorize the application again.
- A provider that does not send `email_verified` can no longer be used to sign in.

If a new account was created by mistake, delete it, fix the address of the old one and sign in again.

## Software updates of your clients

The client can ask your server for new versions. `hbbs` reads `S3CONFIG_FILE` (`s3config.toml`: S3-compatible
bucket, keys, and the object keys of the installers, with `{version}` as a placeholder) and answers the update check
and the download links. Details and the format are in [REST API](api.md#software-update-endpoints). **The file holds
the credentials of your bucket**: give it a read-only key, never commit the real one, and note that the copy in this
repository is an example only. Until `AccessKey` and `SecretKey` are replaced, `hbbs` gives no download link and says why
in its log.

Up to 1.1.16-sctg.17 the example held a real secret key, public since 2024 and now revoked. `hbbs` refuses it, with a
warning at each start: put your own key in the file, or ignore the warning if you do not distribute a client.

### Health probes

- `hbbs`: `GET /livez` (the process answers) and `GET /readyz` (200 when the database answers, 503 otherwise) on the API
  port (21114), without authentication.
- `hbbr`: set `HEALTH_PORT` to a free port; `GET /livez` and `GET /readyz` (200 when the relay port accepts a TCP
  connection) are then answered there. Off by default.

In Kubernetes: `livenessProbe` on `/livez`, `readinessProbe` on `/readyz`. The Helm chart sets them with
`--set probes.enabled=true` (off by default: they exist in the images of this repository, not in the upstream image the
chart still defaults to). Keep `HEALTH_PORT` and the API port off the
internet.

## Backup, upgrade, rollback

Back up `id_ed25519`, `id_ed25519.pub`, `secret_key.txt`, `oauth2.toml`, `s3config.toml` and the database (the packages also copy them to `/var/backups/sctgdesk-server/` at each install, but that is on the same disk). Use SQLite's own backup, which
is safe while `hbbs` runs:

```sh
sqlite3 /var/lib/rustdesk-server/db_v2.sqlite3 ".backup '/root/backup/db_v2.sqlite3'"
cp -p /usr/bin/hbbs /usr/bin/hbbr /root/backup/
```

### Download a backup

With `--allow-remote-backup` (or `ALLOW_REMOTE_BACKUP=Y`, in `/etc/default/sctgdesk-hbbs` for the packages) `hbbs`
lets an **administrator** download a backup, from the console (page **Backup**) or with the API:

```sh
TOKEN=$(curl -s https://api.example.com/api/login -H 'Content-Type: application/json' \
  -d '{"username":"admin","password":"...","id":"","uuid":""}' | jq -r .access_token)
curl -fo backup.tar.gz -H "Authorization: Bearer $TOKEN" https://api.example.com/api/backup
```

The archive holds a consistent copy of the database (taken while `hbbs` runs, no `-wal` file to add), `oauth2.toml`,
`s3config.toml`, `id_ed25519`, `id_ed25519.pub`, `secret_key.txt` (the files that exist) and a `MANIFEST.txt`. To
restore, stop `hbbs` and `hbbr`, unpack the files in the data directory (mode 600, and no old `db_v2.sqlite3-wal`
or `-shm` next to the database) and start them.

- It is **off by default**: without the flag the endpoint answers 404, even to an administrator. A plain user, or
  no token, gets 401.
- **The archive holds the private key and the secrets of the server**: an administrator who downloads it can
  impersonate the server. Only enable it if you trust every administrator, serve the API over TLS (a reverse proxy),
  and keep the archives encrypted. Each download is logged at warning level with the name of the administrator.
- The files are those of the working directory of `hbbs` (`OAUTH2_CONFIG_FILE` and `S3CONFIG_FILE` are followed).
  With `ROCKET_SECRET_KEY` set there is no `secret_key.txt`. It does not include `hbbr`'s own files.

Upgrade with the packages, or replace the binaries and restart:

```sh
install -m755 hbbs-new /usr/bin/hbbs && systemctl restart rustdesk-hbbs
```

The schema changes of the database are migrations applied by `hbbs` at start; a new table stays in place if you go
back, so **rolling back the binary is enough** unless a release note says otherwise:

```sh
install -m755 /root/backup/hbbs /usr/bin/hbbs && systemctl restart rustdesk-hbbs
```

After an upgrade: `hbbs --version`, the console loads, an official client connects, and with `--logged-in-only` a
logged-in client connects and a logged-out one is refused. The [key exchange check](testing.md) lists what to try
with a released official client.

## Troubleshooting

| Symptom | Look at |
|---|---|
| clients say "key mismatch" or never connect | the key in the client is not the content of `id_ed25519.pub`; `hbbs` and `hbbr` use different keys or `-k` values |
| only the relayed connection works | UDP 21116 is not open, or `ALWAYS_USE_RELAY=Y` |
| `hbbr` logs "not approved by hbbs" | `RELAY_APPROVAL` is set on `hbbr` only, or the approval did not arrive: see the log of `hbbs`, and that of `hbbr` for a refused one (another key, clocks) |
| "You have not logged in." | the client has no token: it must log in (a web client needs the account of the API server of its own build) |
| "Your session expired." | the token is unknown to the API server: log in again; check that `--api-port` matches the API |
| "Change ID" answers "Not available" or "Unknown error" | "Not available": the new id is taken. "Unknown error": `hbbs` did not recognise the device, see [When a device changes its id](#when-a-device-changes-its-id) |
| web client cannot connect | the proxy's log; certificates; 21120 and 21121 open; the `Host` header |
| nothing in `hbbs`'s log | set `RUST_LOG=debug`; the WebSocket rendezvous requests are not logged by `hbbs` |
