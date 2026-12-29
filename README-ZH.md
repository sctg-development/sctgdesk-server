<p align="center">
  <a href="#install">Install</a> •
  <a href="#first-run">First run</a> •
  <a href="#configuration">Configuration</a> •
  <a href="#clients">Clients</a> •
  <a href="#build-it-yourself">Build</a> •
  <a href="#support-sctgdesk">Sponsor</a> •
  <a href="https://sctg-development.github.io/sctgdesk-server/">Manual</a><br>
  [<a href="README-FR.md">French</a>] | [<a href="README-DE.md">Deutsch</a>] | [<a href="README-NL.md">Nederlands</a>] | [<a href="README-TW.md">繁體中文</a>] | [<a href="README-ZH.md">简体中文</a>] | [<a href="README-RU.md">Русский</a>]<br>
</p>

# SCTGDesk

[![Docker Pulls](https://img.shields.io/docker/pulls/sctg/sctgdesk-server)](https://hub.docker.com/r/sctg/sctgdesk-server)，由静态 musl 二进制文件构建（无库依赖）。他们
取代前者[![GitHub stars](https://img.shields.io/github/stars/sctg-development/sctgdesk-server?style=flat)](https://github.com/sctg-development/sctgdesk-server/stargazers)包裹。[![CI](https://github.com/sctg-development/sctgdesk-server/actions/workflows/ci.yml/badge.svg)](https://github.com/sctg-development/sctgdesk-server/actions/workflows/ci.yml)来自已签名的存储库[![Sponsor](https://img.shields.io/badge/sponsor-sctg--development-ea4aaa?logo=githubsponsors)](https://github.com/sponsors/sctg-development)

**（系统更新）：**

或者从某个版本的文件中：[在空数据目录上首次安装时，会以随机密钥对启动这两个服务;选项会进入](https://github.com/rustdesk/rustdesk)以及**（参见**部署指南

> **，这也解释了
> 从前者迁移**套餐：

不要清除它们`sctgdesk-api-server`).升级会重新启动服务
正在运行的。数据已输入`sctgdesk`，在

> **;这些单元以根目录运行。**存储库和签名键的描述如下[软件包存储库](https://github.com/sctg-development/sctgdesk-server/discussions).[OpenWrt](ADOPTERS.md)适用于 OpenWrt 25.12 及更高版本（[），在x86\_64、ARM（aarch64、armv7）和MIPS（](#support-sctgdesk)对于 ath79，

## 对于&#xA;RAMIPS）路由器：

*   每个项目都是`hbbs`使用 UCI 配置的服务 （`hbbr`).`rustdesk-utils`MIPS 上大约有 13 MB（构建）
    其他架构则为33 MB：除非闪存有空间，否则将其及其数据放在USB磁盘或
    extroot;
*   是 3 MB。该**构建在两台真实的 ath79 路由器（QCA9558 和 QCA956X）上进行了测试;另一台
    这些架构仅在 QEMU 或其他硬件上运行。较早的 OpenWrt 版本及其他
    架构可以使用某个版本的静态二进制文件。详情：**软件包存储库**.**二进制文件（Linux、Windows、macOS）
*   该**发行**页面还包含压缩包`hbbs`,
*   以及**适用于 Windows（amd64、arm64）和 macOS（Intel、Apple Silicon），配有**文件。
    解压后，从数据应存放的目录运行它们（参见
*   首次运行**).**On
*   窗户`--logged-in-only`它们可以通过以下方式安装
*   并作为服务运行
    (**，创建于**）：参见`client/`在 Windows 上**.**Windows 可执行文件通过代码签名，且免费，由以下方式进行

## SignPath.io

凭证书
该

SignPath 基金会**.参见**代码签名`deb`.`rpm`Docker**图片发布于**Docker hub**作为**.
另存为**替换**附上您的服务器地址：**对于 SELinux，请附加**到卷中，或使用**.没有`apk`直接点对点
连接无法正常工作（所有设备都经过继电器）。舵手图已在内**（待重构）以及
示例在`procd`.**移植版本**|端口 |协议 |使用 |目的 |
|---|---|---|---|
|21114 |TCP |**|REST API、Web 控制台、API 文档（**) |
|21115 |TCP |**|NAT类型测试 |
|21116 |TCP +**UDP`sc.exe`|**|ID / 会合 |
|21117 |TCP |**|中继 |
|21118 |TCP |

|WebSocket（网页客户端）|
|21119 |TCP |**|WebSocket（网页客户端）|**在防火墙上打开它们。API 和 WebSocket 端口应位于互联网上的 TLS 反向代理后面：参见
该

部署指南

## .

首次运行**以及**将他们的数据（密钥对、SQLite 数据库）保存在

### 当前目录

.`sctgdesk-server-hbbs`首次起跑`sctgdesk-server-hbbr`创造`sctgdesk-server-utils`（秘密） 以及**（**公钥**，你会给
你的客户）。要自己制作密钥对，或检查其中一个：**要拒绝没有密钥的客户端，请以以下方式启动两台服务器**（或**).检查一下
服务器在所有端口上响应如下：`armhf`.`.deb`默认管理员。`.rpm`网页控制台位于`rustdesk-server-*` packages.

**|本 README 和文档网站上的标志和链接，以及对你问题的优先关注 |**在 GitHub 上成为赞助商

```bash
# Debian, Ubuntu
sudo mkdir -p /etc/apt/keyrings
sudo curl -fsSL https://sctg-development.github.io/sctgdesk-server/apt/sctgdesk.gpg -o /etc/apt/keyrings/sctgdesk.gpg
echo "deb [signed-by=/etc/apt/keyrings/sctgdesk.gpg] https://sctg-development.github.io/sctgdesk-server/apt stable main" |
  sudo tee /etc/apt/sources.list.d/sctgdesk.list
sudo apt update && sudo apt install sctgdesk-server-hbbs sctgdesk-server-hbbr

# Fedora, RHEL and clones: see docs/repositories.md for the .repo file, then
sudo dnf install sctgdesk-server-hbbs sctgdesk-server-hbbr
```

**没钱？你还能帮忙。**

```bash
sudo apt install ./sctgdesk-server-hbbs_*_amd64.deb ./sctgdesk-server-hbbr_*_amd64.deb ./sctgdesk-server-utils_*_amd64.deb
# or: sudo dnf install ./sctgdesk-server-*.rpm
```

给仓库加星标：别人是怎么找到这个项目的。`/etc/default/sctgdesk-hbbs`告诉我们你是如何用它的`-hbbr`讨论[或](docs/deployment.md)ADOPTERS.md`rustdesk-server-*`（公司名称为可选）。**报告日志中的错误，测试预发布版本，改进文档或翻译。**为尚未涵盖的发行包打包 SCTGDesk。`/var/lib/rustdesk-server`赞助商`/var/log/rustdesk-server`感谢所有支持本项目的人，尤其是

@KardelSniper[，我们的第一位赞助商。](docs/repositories.md)自己动手建造

### 你需要一个 Rust 工具链，网页控制台需要 Node.js 20。

布景`apk`无需Node.js即可构建（此时控制台只是占位符）。该`mips_24kc`开发者手册`mipsel_24kc`涵盖构建、测试、定制服务器及
客户端构建、打包、发布以及与上游的同步。

```sh
wget -O /etc/apk/keys/sctgdesk.rsa.pub https://sctg-development.github.io/sctgdesk-server/apk/sctgdesk.rsa.pub
. /etc/openwrt_release        # DISTRIB_ARCH: the architecture of the packages of your router, for example mips_24kc
echo "https://sctg-development.github.io/sctgdesk-server/apk/$DISTRIB_ARCH/APKINDEX.tar.gz" > /etc/apk/repositories.d/sctgdesk.list
apk update && apk add sctgdesk-server-hbbs sctgdesk-server-hbbr
```

截图`procd`Web控制台`/etc/config/sctgdesk-hbbs`API 文档`hbbs`在客户端中`hbbr`安全性`mips_24kc`嵌入式 API 服务器没有受到防止滥用保护：在前面放置一个 TLS 反向代理（HAProxy、NGINX、Caddy 等）
以及 WebSocket 端口的[部署指南](docs/repositories.md).

### 更改默认管理员密码，保留

秘密并备份：改变它会让每个客户都拒绝
你的服务器。[报告中描述的漏洞](https://github.com/sctg-development/sctgdesk-server/releases)SECURITY.md`hbbs`.`hbbr`代码签名`rustdesk-utils`为各版本的 Windows 可执行文件提供免费代码签名`SHA256SUMS-*`SignPath.io[，其中
来自](#first-run)SignPath 基金会

.感谢 SignPath 对开源的支持
使用该服务的项目：签署程序显示其发布者，并允许Windows（SmartScreen）和杀毒软件
检查它在构建后没有被修改。**这些文件由 GitHub Actions 工作流从该仓库源构建（**），然后
从同一运行发送到 SignPath：SignPath 检查这些文件是否来自此存储库。`winget install SCTG.SCTGDeskServer --scope machine`macOS 程序会以维护者的 Apple 开发者 ID 签名并公证。`hbbs.exe --windows-service`在运行下载的二进制文件前，请检查每次发布时发布的 SHA-256 总数。`sc.exe`许可证与源代码[SCTGDesk 通过](docs/windows.md)GNU Affero 通用公共许可证 v3

.每个版本的源代码
位于该版本的标签中。如果你修改此软件并允许其他人使用，则
网络，许可条款第13条要求你向他们提供修改版本的相应源代码。[贡献](https://signpath.io)开发者手册[·](https://signpath.org)CONTRIBUTING.md[·](#code-signing)CODE_OF_CONDUCT.md

### ·

SECURITY.md[.对于一般的自托管问题，](https://hub.docker.com/r/sctg/sctgdesk-server/)RustDesk 文档`sctg/sctgdesk-server`同样适用。`docker-compose.yml`如果你喜欢这部作品，考虑给它一颗星，或者`sctgdesk.example.com`赞助

```yaml
networks:
  sctgdesk-net:
    external: false

services:
  hbbs:
    container_name: hbbs
    ports:
      - 21114:21114
      - 21115:21115
      - 21116:21116
      - 21116:21116/udp
      - 21118:21118
    image: sctg/sctgdesk-server:latest
    command: hbbs -r sctgdesk.example.com:21117
    volumes:
      - ./data:/usr/local/share/sctgdesk
    networks:
      - sctgdesk-net
    depends_on:
      - hbbr
    restart: unless-stopped

  hbbr:
    container_name: hbbr
    ports:
      - 21117:21117
      - 21119:21119
    image: sctg/sctgdesk-server:latest
    command: hbbr
    volumes:
      - ./data:/usr/local/share/sctgdesk
    networks:
      - sctgdesk-net
    restart: unless-stopped
```

```bash
mkdir -p data && docker compose up -d
```

.`:z` to the volume, or use `--security-opt label=disable`. Without `--net=host` direct peer-to-peer
connections cannot work (everything goes through the relay). A Helm chart is in `deploy/helm` (to be refactored) and
an example manifest in `kubernetes/`.

### Ports

| Port | Protocol | Used by | Purpose |
|---|---|---|---|
| 21114 | TCP | `hbbs` | REST API, web console, API documentation (`--api-port`) |
| 21115 | TCP | `hbbs` | NAT type test |
| 21116 | TCP + **UDP** | `hbbs` | ID / rendezvous |
| 21117 | TCP | `hbbr` | relay |
| 21118 | TCP | `hbbs` | WebSocket (web client) |
| 21119 | TCP | `hbbr` | WebSocket (web client) |

Open them on your firewall. The API and WebSocket ports should be behind a TLS reverse proxy on the Internet: see
the [deployment guide](docs/deployment.md).

## First run

`hbbs` and `hbbr` keep their data (key pair, SQLite database) in the **current directory**.

```bash
mkdir -p /var/lib/sctgdesk && cd /var/lib/sctgdesk
hbbr &
hbbs -r relay.example.com &
```

On the first start `hbbs` creates `id_ed25519` (secret) and `id_ed25519.pub` (the **public key**, which you give to
your clients). To make a key pair yourself, or to check one:

```bash
rustdesk-utils genkeypair
rustdesk-utils validatekeypair <public key> <secret key>
```

To refuse clients that do not have the key, start both servers with `-k <key>` (or `KEY=<key>`). Check that a
server answers on all its ports with `rustdesk-utils doctor <server>`.

**Default admin.** The web console is at `http://<server>:21114/` and the API documentation at
`http://<server>:21114/api/doc/`. A new database has the user `admin` with the password `Hello,world!`, which is
public: **change it at the first login**.

## Configuration

`hbbs` and `hbbr` take options on the command line (`hbbs --help`) and from environment variables, or an `.env`
file.

| variable | binary | description |
| --- | --- | --- |
| ALWAYS_USE_RELAY | hbbs | if set to **"Y"** disallows direct peer connection |
| DB_URL | hbbs | path of the SQLite database (default `./db_v2.sqlite3`) |
| LOGGED_IN_ONLY | hbbs | if set to **"Y"** only logged-in users can control a peer (same as `--logged-in-only`) |
| ALLOW_REMOTE_BACKUP | hbbs | if set to **"Y"**, an administrator can download a backup (database, key pair, configuration) with `GET /api/backup` or from the console (same as `--allow-remote-backup`); off by default, see [the deployment guide](docs/deployment.md#download-a-backup) |
| REQUIRE_KX_V1 | hbbs | if set to **"Y"** refuses clients that use the legacy (version 0) TCP key exchange (same as `--require-kx-v1`) |
| DOWNGRADE_START_CHECK | hbbr | delay (in seconds) before downgrade check |
| DOWNGRADE_THRESHOLD | hbbr | threshold of downgrade check (bit/ms) |
| KEY | hbbs/hbbr | if set force the use of a specific key, if set to **"\_"** force the use of any key |
| LIMIT_SPEED | hbbr | speed limit (in Mb/s) |
| OAUTH2\_CONFIG_FILE | hbbs | path of the OAuth2 / OpenID Connect providers file (`oauth2.toml`) |
| OAUTH2\_CREATE_USER | hbbs | if set to **"1"** create a user at the first login with a provider |
| PORT | hbbs/hbbr | listening port (21116 for hbbs - 21117 for hbbr) |
| HEALTH_PORT | hbbr | if set, hbbr answers `GET /livez` and `GET /readyz` (HTTP) on this port; off by default |
| RELAY | hbbs | IP address/DNS name of the machines running hbbr (separated by comma) |
| LOG_FORMAT | hbbs, hbbr | **"json"**: one JSON object per log line (`time`, `level`, `target`, `file`, `line`, `msg`); default: text |
| RUST_LOG | all | set debug level (error|warn|info|debug|trace) |
| ROCKET_SECRET_KEY | hbbs | key that signs the cookies of the API server (base64, 64 bytes). Default: generated at the first start in `secret_key.txt` next to the database |
| TRUSTED_PROXIES | hbbs, hbbr | addresses or networks (separated by comma) of the reverse proxies whose `X-Real-IP` and `X-Forwarded-For` are believed on the WebSocket ports; default: none, see [the deployment guide](docs/deployment.md#the-address-of-the-clients-behind-a-proxy) |
| S3CONFIG_FILE | hbbs | path of the software-update file (`s3config.toml`) |
| SINGLE_BANDWIDTH | hbbr | max bandwidth for a single connection (in Mb/s) |
| TOTAL_BANDWIDTH | hbbr | max total bandwidth (in Mb/s) |

### Only logged-in users can control

`--logged-in-only` (or `LOGGED_IN_ONLY=Y`) makes `hbbs` ask the API server whether the token of the client is a live
session before it connects two peers. Anyone can still register their device, but nobody can control a device
without logging in. A client that is not logged in sees "The connection is not allowed. You have not logged in."; one
whose session ended sees "Your session expired."

### Login with GitHub, Dex or another OAuth2 provider

Copy `oauth2.toml` and fill in the providers you use (each needs an application registered with the provider, whose
callback is your API server). The provider types that can sign in are `Github`, `Dex` and the generic `Oauth2` (any
standard OAuth2 / OpenID Connect provider: you give its addresses). The web console checks a file against the real
provider before you save it. Then set `OAUTH2_CONFIG_FILE=oauth2.toml`, and `OAUTH2_CREATE_USER=1` to create the
user at the first login. See the [deployment guide](docs/deployment.md#login-with-openid-connect-and-oauth2).

> **Breaking change after 1.1.16-sctg.14:** provider accounts are now linked to console accounts by verified e-mail
> address instead of name. [Check your accounts before upgrading](docs/deployment.md#upgrading-from-1116-sctg14-or-earlier-breaking-change).

### Updates of the client

The clients can look for new versions on your API server instead of GitHub: it answers
`POST /api/software/version/latest` (the check of current RustDesk clients) and `GET /api/software/releases/latest`.
The latest version and the download links are read from `s3config.toml` (S3-compatible storage), see
[the REST API](docs/api.md#software-update-endpoints).

## Clients

*   **Official RustDesk clients** work with this server: give them your server and your public key.
*   **The SCTGDesk client** is upstream RustDesk plus our overlay (name, icons, default servers and key). You build it
    for your own servers, see [custom builds](docs/custom-builds.md#the-client). The **web client** is built from
    the same overlay.

## Support SCTGDesk

SCTGDesk is free and stays free. It is also maintained by a very small team, in its spare time, and it is easy to
forget that someone is behind a `docker pull`.

**What the work actually is.** Following every upstream RustDesk release and keeping the server compatible with
official clients; the encrypted TCP/WebSocket key exchange and the web client that upstream does not provide;
building, signing and testing packages for five platforms (including MIPS routers, which means real hardware);
publishing the apt, dnf and apk repositories; answering issues; and security fixes.

**If SCTGDesk saves you time or runs something your business depends on, please consider supporting it:**

*   **Companies and teams**: if you run SCTGDesk for your staff, your customers or your products, sponsorship is the
    most direct way to make sure the project is still maintained in two years. It also lets us prioritise the
    features and fixes you ask for.
*   **Individuals and home labs**: even a small monthly amount tells us the work is worth continuing.

<!-- Adjust to match the tiers configured on https://github.com/sponsors/sctg-development -->

| | What you get |
|---|---|
| **Any amount** | Our thanks, and your name (if you wish) in [SPONSORS.md](SPONSORS.md) |
| **Supporter** | Your name or logo in this README |
| **Business** | Logo and link in this README and on the documentation site, and priority attention to your issues |

**[Become a sponsor on GitHub](https://github.com/sponsors/sctg-development)**

**No money? You can still help.**

*   Star the repository: it is how other people find the project.
*   Tell us how you use it in [Discussions](https://github.com/sctg-development/sctgdesk-server/discussions) or
    [ADOPTERS.md](ADOPTERS.md) (company names are optional).
*   Report a bug with the logs, test a pre-release, improve the documentation or a translation.
*   Package SCTGDesk for a distribution we do not cover yet.

### Sponsors

<!-- Add sponsors here, with their agreement. -->

Thank you to everyone who supports the project, and in particular to
[@KardelSniper](https://github.com/KardelSniper), our first sponsor.

## Build it yourself

You need a Rust toolchain and, for the web console, Node.js 20.

```bash
git clone --recurse-submodules https://github.com/sctg-development/sctgdesk-server
cd sctgdesk-server
export DATABASE_URL=sqlite://$(pwd)/db_v2.sqlite3     # the sqlx macros check queries at compile time
cargo build --release --locked                         # hbbs, hbbr, rustdesk-utils in target/release
```

Set `SCTGDESK_SKIP_WEB_BUILD=1` to build without Node.js (the console is then a placeholder). The
[developer manual](https://sctg-development.github.io/sctgdesk-server/) covers building, testing, custom server and
client builds, packaging, releases and syncing with upstream.

## Screenshots

### Webconsole

<img width="1085" alt="login" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/fe72a374-8a98-4606-8632-3d919f9317c9">

<img width="1285" alt="dashboard" src="https://github.com/sctg-development/sctgdesk-api-server/assets/165936401/0bb148d6-8723-491f-88c5-b98331d64f61">

<img width="1085" alt="devices" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/6ae55861-f65c-4950-a068-f22eef3ad81a">

<img width="1084" alt="users" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/8d225841-43f5-44f4-8d41-5b6ca3324096">

<img width="1087" alt="groups" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/d84ce3d3-1d19-4765-883f-001f313a4a1e">

<img width="1089" alt="address books" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/db13010b-077a-4e14-943b-9d8de3266f82">

<img width="730" alt="rules" src="https://github.com/sctg-development/sctgdesk-api-server/assets/165936401/3a990deb-d8bb-4725-a47d-435ec3667fee">

<img width="621" alt="add rules" src="https://github.com/sctg-development/sctgdesk-api-server/assets/165936401/355f3903-2b54-4b08-abd0-e33c84a260ed">

<img width="2880" height="3120" alt="image" src="https://github.com/user-attachments/assets/664c8872-f007-467d-ae23-149f7e566091" />

### Api documentation

<img width="1502" alt="apidoc" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/88fe7910-fe62-43e5-a16c-70dc1201e040">

### In the client

<img width="913" alt="client 1" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/1b253577-dce2-4163-9a49-ba4b3da37812">

<img width="923" alt="client 2" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/c49b3aba-b13f-4b15-a69c-d492a90e774a">

<img width="927" alt="client 3" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/f447f5fa-bc77-4bc6-858a-c6cadf9b7f6c">

## Security

*   The embedded API server is not protected against abuse: put a TLS reverse proxy (HAProxy, NGINX, Caddy...) in front
    of it, and of the WebSocket ports. A HAProxy example is in the [deployment guide](docs/deployment.md#tls-reverse-proxy).
*   Change the default admin password, keep `id_ed25519` secret and back it up: changing it makes every client reject
    your server.
*   Report vulnerabilities as described in [SECURITY.md](SECURITY.md).

## Code signing

Free code signing for the Windows executables of the releases is provided by [SignPath.io](https://signpath.io), with a
certificate from the [SignPath Foundation](https://signpath.org). Thank you to SignPath for supporting open source
projects with this service: a signed program shows its publisher and lets Windows (SmartScreen) and antivirus software
check that it was not modified after the build.

*   The files are built from the source of this repository by the GitHub Actions workflows (`.github/workflows/`), then
    sent to SignPath from the same run: SignPath checks that they come from this repository.
*   The macOS programs are signed and notarized with the Apple Developer ID of the maintainers.
*   Check the SHA-256 sums published with each release before running a downloaded binary.

## License and source code

SCTGDesk is distributed under the [GNU Affero General Public License v3](LICENSE). The source code of every release
is in this repository, at the tag of that release. If you modify this software and let other people use it over a
network, section 13 of the license requires you to offer them the corresponding source code of your modified version.

## Contributing

[Developer manual](https://sctg-development.github.io/sctgdesk-server/) · [CONTRIBUTING.md](CONTRIBUTING.md) ·
[CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) · [SECURITY.md](SECURITY.md). For general self-hosting questions, the
[RustDesk documentation](https://rustdesk.com/docs/en/self-host/) also applies.

If you like this work, consider giving it a star, or
[sponsoring it](https://github.com/sponsors/sctg-development).
