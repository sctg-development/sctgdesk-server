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

[![Docker Pulls](https://img.shields.io/docker/pulls/sctg/sctgdesk-server)](https://hub.docker.com/r/sctg/sctgdesk-server)
[![GitHub stars](https://img.shields.io/github/stars/sctg-development/sctgdesk-server?style=flat)](https://github.com/sctg-development/sctgdesk-server/stargazers)
[![CI](https://github.com/sctg-development/sctgdesk-server/actions/workflows/ci.yml/badge.svg)](https://github.com/sctg-development/sctgdesk-server/actions/workflows/ci.yml)
[![Sponsor](https://img.shields.io/badge/sponsor-sctg--development-ea4aaa?logo=githubsponsors)](https://github.com/sponsors/sctg-development)

**一个完整的自托管远程桌面服务器：RustDesk服务器，加上REST API、网页控制台、网页客户端和
适用于 Linux、OpenWrt、Windows 和 macOS 的开源上游版本未提供的软件包。**

SCTGDesk 是一个自托管的远程桌面服务器，拥有自身客户端，源自于[RustDesk](https://github.com/rustdesk/rustdesk).它是自由软件，属于**AGPL-3.0**.

> **SCTGDesk 是一个独立项目。它与 RustDesk 项目没有任何关联、认可或赞助
> 或 Purslane Ltd。**“RustDesk”是该项目的名称;这里仅用它来说明这款软件是什么
> 由 衍生并兼容于 。

这个仓库包含整个项目：服务器、API 服务器、Web 控制台和客户端覆盖层。它替换了
前仓库`sctgdesk-api-server`以及`sctgdesk`，这些都已归档。

> **使用 SCTGDesk？告诉我们。**这张图片已经被拉出超过10万次，但我们很少听到你们的声音。
> 一颗星星，一条线[讨论](https://github.com/sctg-development/sctgdesk-server/discussions)或为[ADOPTERS.md](ADOPTERS.md)花了一分钟告诉我们这项工作很有用。
> 如果你的团队依赖它，请阅读[支持 SCTGDesk](#support-sctgdesk).

## 你得到的是什么

*   RustDesk服务器：`hbbs`（ID 和会合服务器）以及`hbbr`（中继），加`rustdesk-utils`（密钥对，
    连接性检查）。兼容官方 RustDesk 客户端。
*   服务器端的**加密的 TCP 和 WebSocket 连接**（密钥交换版本 0 和 1），其中
    开源上游服务器不实现。这就是使**Web 客户端**工作。
*   A**REST API**嵌入于`hbbs`，兼容客户端：登录（密码，OpenID Connect / OAuth2：
    GitHub、Dex 或任何标准 OAuth2 提供者）、经得起重启而存活的会话、个人和共享地址簿（每个用户和
    按组，只读/只读/管理员）、用户和组、软件更新端点。
*   A**网页控制台**用来管理所有这些，以及交互式API文档。
*   A**连接历史**每个连接都有备注（完成了什么），可搜索并导出为 CSV 格式，由 RustDesk 客户端填写。
*   拒绝未认证控制的选项（`--logged-in-only`).
*   A**客户**(`client/`）：上游 RustDesk 加上一个小型覆盖层，在构建时以您的名称、服务器和
    密钥;以及**Web 客户端**.

## 一台服务器，所有平台

同一台服务器运行在数据中心机器、Windows 服务器、Mac、树莓派或路由器上，都是出于同一平台
发布时，每个平台都期望的格式如下：

|平台 |架构 |如何获取 |
|---|---|---|
|**Linux**|AMD64、Arm64、ArmV7（ARMHF）|`deb`以及`rpm`包裹，**签名的 apt 和 dnf 仓库**， 静态二进制文件，Docker 镜像（amd64， arm64） |
|**OpenWrt**25.12+ |x86\_64，aarch64，armv7，**MIPS 大端序**（ath79） 以及**MIPS 小端序**（ramips）|**签名`apk`存储库**，其中`procd`服务与 UCI 配置 |
|**窗户**|AMD64，arm64 |邮编，**温格特**，以及**原生 Windows 服务**(`sc.exe`) |
|**macOS**|英特尔，苹果硅芯片 |邮编 |

每一个 Linux 和 OpenWrt 的二进制文件都是**静态**（musl）：没有需要安装的库，任何发行版都用同一个文件。

兼容性是第一位：服务器必须继续与官方 RustDesk 客户端以及我们对上游的更改协同工作
文件保持较小，以便合并新的上游版本。

## 安装

选一个。无论你选什么，都需要一个**密钥对**以及下方的港口。

### Linux 软件包（deb、rpm）及软件包仓库

每个版本都有`sctgdesk-server-hbbs`,`sctgdesk-server-hbbr`以及`sctgdesk-server-utils`对于**amd64**,**arm64**以及**armv7**（32位 ARM，`armhf`），如`.deb`以及`.rpm`，由静态 musl 二进制文件构建（无库依赖）。他们
取代前者`rustdesk-server-*`包裹。

**来自已签名的存储库**（系统更新）：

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

**或者从某个版本的文件中：**

```bash
sudo apt install ./sctgdesk-server-hbbs_*_amd64.deb ./sctgdesk-server-hbbr_*_amd64.deb ./sctgdesk-server-utils_*_amd64.deb
# or: sudo dnf install ./sctgdesk-server-*.rpm
```

在空数据目录上首次安装时，会以随机密钥对启动这两个服务;选项会进入`/etc/default/sctgdesk-hbbs`以及`-hbbr`（参见[部署指南](docs/deployment.md)，这也解释了
从前者迁移`rustdesk-server-*`套餐：**不要清除它们**).升级会重新启动服务
正在运行的。数据已输入`/var/lib/rustdesk-server`，在`/var/log/rustdesk-server`;这些单元以根目录运行。

存储库和签名键的描述如下[软件包存储库](docs/repositories.md).

### OpenWrt

适用于 OpenWrt 25.12 及更高版本（`apk`），在x86\_64、ARM（aarch64、armv7）和MIPS（`mips_24kc`对于 ath79，`mipsel_24kc`对于
RAMIPS）路由器：

```sh
wget -O /etc/apk/keys/sctgdesk.rsa.pub https://sctg-development.github.io/sctgdesk-server/apk/sctgdesk.rsa.pub
. /etc/openwrt_release        # DISTRIB_ARCH: the architecture of the packages of your router, for example mips_24kc
echo "https://sctg-development.github.io/sctgdesk-server/apk/$DISTRIB_ARCH/APKINDEX.tar.gz" > /etc/apk/repositories.d/sctgdesk.list
apk update && apk add sctgdesk-server-hbbs sctgdesk-server-hbbr
```

每个项目都是`procd`使用 UCI 配置的服务 （`/etc/config/sctgdesk-hbbs`).`hbbs`MIPS 上大约有 13 MB（构建）
其他架构则为33 MB：除非闪存有空间，否则将其及其数据放在USB磁盘或
extroot;`hbbr`是 3 MB。该`mips_24kc`构建在两台真实的 ath79 路由器（QCA9558 和 QCA956X）上进行了测试;另一台
这些架构仅在 QEMU 或其他硬件上运行。较早的 OpenWrt 版本及其他
架构可以使用某个版本的静态二进制文件。详情：[软件包存储库](docs/repositories.md).

### 二进制文件（Linux、Windows、macOS）

该[发行](https://github.com/sctg-development/sctgdesk-server/releases)页面还包含压缩包`hbbs`,`hbbr`以及`rustdesk-utils`适用于 Windows（amd64、arm64）和 macOS（Intel、Apple Silicon），配有`SHA256SUMS-*`文件。
解压后，从数据应存放的目录运行它们（参见[首次运行](#first-run)).

On**窗户**它们可以通过以下方式安装`winget install SCTG.SCTGDeskServer --scope machine`并作为服务运行
(`hbbs.exe --windows-service`，创建于`sc.exe`）：参见[在 Windows 上](docs/windows.md).

Windows 可执行文件通过代码签名，且免费，由以下方式进行[SignPath.io](https://signpath.io)凭证书
该[SignPath 基金会](https://signpath.org).参见[代码签名](#code-signing).

### Docker

图片发布于[Docker hub](https://hub.docker.com/r/sctg/sctgdesk-server/)作为`sctg/sctgdesk-server`.
另存为`docker-compose.yml`替换`sctgdesk.example.com`附上您的服务器地址：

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

对于 SELinux，请附加`:z`到卷中，或使用`--security-opt label=disable`.没有`--net=host`直接点对点
连接无法正常工作（所有设备都经过继电器）。舵手图已在内`deploy/helm`（待重构）以及
示例在`kubernetes/`.

### 移植版本

|端口 |协议 |使用 |目的 |
|---|---|---|---|
|21114 |TCP |`hbbs`|REST API、Web 控制台、API 文档（`--api-port`) |
|21115 |TCP |`hbbs`|NAT类型测试 |
|21116 |TCP +**UDP**|`hbbs`|ID / 会合 |
|21117 |TCP |`hbbr`|中继 |
|21118 |TCP |`hbbs`|WebSocket（网页客户端）|
|21119 |TCP |`hbbr`|WebSocket（网页客户端）|

在防火墙上打开它们。API 和 WebSocket 端口应位于互联网上的 TLS 反向代理后面：参见
该[部署指南](docs/deployment.md).

## 首次运行

`hbbs`以及`hbbr`将他们的数据（密钥对、SQLite 数据库）保存在**当前目录**.

```bash
mkdir -p /var/lib/sctgdesk && cd /var/lib/sctgdesk
hbbr &
hbbs -r relay.example.com &
```

首次起跑`hbbs`创造`id_ed25519`（秘密） 以及`id_ed25519.pub`（**公钥**，你会给
你的客户）。要自己制作密钥对，或检查其中一个：

```bash
rustdesk-utils genkeypair
rustdesk-utils validatekeypair <public key> <secret key>
```

要拒绝没有密钥的客户端，请以以下方式启动两台服务器`-k <key>`（或`KEY=<key>`).检查一下
服务器在所有端口上响应如下：`rustdesk-utils doctor <server>`.

**默认管理员。**网页控制台位于`http://<server>:21114/`以及 API 文档`http://<server>:21114/api/doc/`.一个新数据库中包含用户`admin`带密码`Hello,world!`，即
公众：**首次登录时更改**.

## 配置

`hbbs`以及`hbbr`在命令行中选择选项（`hbbs --help`）以及来自环境变量，或`.env`档案。

|变量 |二进制 |描述 |
|--- |--- |--- |
|ALWAYS_USE_RELAY |hbbs |如果设置为**“Y”**禁止直接对等连接 |
|DB_URL |hbbs |SQLite 数据库路径（默认）`./db_v2.sqlite3`) |
|LOGGED_IN_ONLY |HBBS |如果设置为**“Y”**只有已登录的用户才能控制对等端（与`--logged-in-only`) |
|ONLINE_LOGGED_IN_ONLY |hbbs |如果设置为**“Y”**只有登录用户的地址会被告知哪些设备在线（与`--online-logged-in-only`);默认关闭，参见[部署指南](docs/deployment.md#only-logged-in-users-see-who-is-online)|
|ALLOW_REMOTE_BACKUP |hbbs |如果设置为**“Y”**管理员可以下载备份（数据库、密钥对、配置）和`GET /api/backup`或者从控制台（同理）`--allow-remote-backup`);默认关闭，参见[部署指南](docs/deployment.md#download-a-backup)|
|RELAY_APPROVAL |hbbs， hbbr |如果设置为**“Y”**在这两项中，`hbbr`仅转发以下会话`hbbs`转发（与`--relay-approval`);默认关闭，参见[部署指南](docs/deployment.md#relay-only-the-sessions-of-hbbs)|
|REQUIRE_KX_V1 |HBBS |如果设置为**“Y”**拒绝使用旧版（版本0）TCP密钥交换的客户端（与`--require-kx-v1`) |
|DOWNGRADE_START_CHECK |hbbr |降级检查前的延迟（秒） |
|DOWNGRADE_THRESHOLD |HBBR |降级检查阈值（bit/ms） |
|密钥 |hbbs/hbbr |如果设置为，则强制使用特定键，如果设置为**"\_"**强制使用任意密钥 |
|LIMIT_SPEED |hbbr |限速（单位：Mb/s） |
|OAUTH2\_CONFIG_FILE |hbbs |OAuth2 / OpenID Connect 提供者文件的路径（`oauth2.toml`) |
|OAUTH2\_CREATE_USER |hbbs |如果设置为**"1"**使用提供程序首次登录时创建用户 |
|端口 |HBBS/HBBR |监听端口（HBBS为21116 - HBBR为21117）|
|HEALTH_PORT |hbbr |如果设置，hbbr 会响应`GET /livez`以及`GET /readyz`（HTTP）在此端口;默认关闭 |
|中继 |hbbs |运行 hbbr 的机器的 IP 地址/DNS 名称（用逗号分隔）|
|LOG_FORMAT |HBBS，HBBR |**“json”**：每条日志行一个 JSON 对象（`time`,`level`,`target`,`file`,`line`,`msg`);默认：文本 |
|RUST_LOG |全部 |设置调试级别（错误|警告|信息|调试|跟踪）|
|ROCKET_SECRET_KEY |hbbs |用于签署 API 服务器 cookie（base64,64 字节）的密钥。默认：在首次启动时生成`secret_key.txt`数据库旁 |
|TRUSTED_PROXIES |hbbs， hbbr |反向代理的地址或网络（用逗号分隔），其`X-Real-IP`以及`X-Forwarded-For`相信是 WebSocket 端口上的;默认：无，参见[部署指南](docs/deployment.md#the-address-of-the-clients-behind-a-proxy)|
|S3CONFIG_FILE |hbbs |软件更新文件路径（`s3config.toml`) |
|SINGLE_BANDWIDTH |hbbr |单次连接的最大带宽（单位：Mb/s） |
|TOTAL_BANDWIDTH |hbbr |最大总带宽（单位：Mb/s） |

### 只有登录用户才能控制

`--logged-in-only`（或`LOGGED_IN_ONLY=Y`）`hbbs`询问 API 服务器客户端的令牌是否为有效
会话，然后才连接两个对等端。任何人仍然可以注册自己的设备，但没人能控制设备
无需登录。未登录的客户端会看到“连接不被允许。您尚未登录。”;一
会话结束时显示“您的会话已过期”。

### 使用 GitHub、Dex 或其他 OAuth2 提供程序登录

复制`oauth2.toml`并填写您使用的提供者（每个都需要在提供者处注册一个应用程序，其
回调是您的 API 服务器）。可以登录的提供者类型包括`Github`,`Dex`以及通用药`Oauth2`（任意
标准OAuth2 / OpenID Connect提供者：你提供其地址）。网页控制台会将文件与真实文件进行核对
在保存之前先设置提供者。然后设置`OAUTH2_CONFIG_FILE=oauth2.toml`，以及`OAUTH2_CREATE_USER=1`创建
用户首次登录。参见[部署指南](docs/deployment.md#login-with-openid-connect-and-oauth2).

> **1.1.16-sctg.14 之后的重大变更：**提供者账户现在通过经过验证的电子邮件与控制台账户关联
> 地址而不是姓名。[升级前请检查您的账户](docs/deployment.md#upgrading-from-1116-sctg14-or-earlier-breaking-change).

### 客户端更新

客户端可以在你的 API 服务器上查找新版本，而不是在 GitHub 上：答案是`POST /api/software/version/latest`（当前 RustDesk 客户端的检查）以及`GET /api/software/releases/latest`.
最新版本及下载链接均可阅读`s3config.toml`（兼容 S3 的存储），参见[REST API](docs/api.md#software-update-endpoints).

## 客户

*   **官方 RustDesk 客户端**使用这台服务器：把你的服务器和公钥交给他们。
*   **SCTGDesk 客户端**是上游的 RustDesk 加上我们的覆盖层（名称、图标、默认服务器和密钥）。你构建它
    关于您自己的服务器，请参见[自定义构建](docs/custom-builds.md#the-client).该**Web 客户端**由
    同样的叠加层。

## 支持 SCTGDesk

SCTGDesk 是免费的，并且一直免费。它也由一个非常小的团队在空闲时间维护，而且很容易
忘了有人在背后`docker pull`.

**这项工作到底是什么。**在每次上游 RustDesk 发布后，并保持服务器兼容
官方客户端;加密的 TCP/WebSocket 密钥交换以及上游不提供的 Web 客户端;
为五个平台构建、签名和测试软件包（包括MIPS路由器，即真正的硬件）;
发布 apt、dnf 和 apk 仓库;解答问题;以及安全修复。

**如果 SCTGDesk 能帮你节省时间，或者运行你业务所依赖的服务，请考虑支持它：**

*   **公司与团队**：如果你为员工、客户或产品运营SCTGDesk，赞助就是
    这是确保项目在两年内仍然得以维护的最直接方式。这也让我们能够优先排序
    你想要的功能和修复。
*   **个人与家庭实验室**：即使是微小的月度金额，也说明这项工作值得继续。

<!-- Adjust to match the tiers configured on https://github.com/sponsors/sctg-development -->

| |你能获得什么 |
|---|---|
|**任何金额**|我们的感谢，以及你的名字（如果你愿意的话）也在里面[SPONSORS.md](SPONSORS.md)|
|**支持者**|您在此 README 中的姓名或标志 |
|**商业**|本 README 和文档网站上的标志和链接，以及对你问题的优先关注 |

**[在 GitHub 上成为赞助商](https://github.com/sponsors/sctg-development)**

**没钱？你还能帮忙。**

*   给仓库加星标：别人是怎么找到这个项目的。
*   告诉我们你是如何用它的[讨论](https://github.com/sctg-development/sctgdesk-server/discussions)或[ADOPTERS.md](ADOPTERS.md)（公司名称为可选）。
*   报告日志中的错误，测试预发布版本，改进文档或翻译。
*   为尚未涵盖的发行包打包 SCTGDesk。

### 赞助商

<!-- Add sponsors here, with their agreement. -->

感谢所有支持本项目的人，尤其是[@KardelSniper](https://github.com/KardelSniper)，我们的第一位赞助商。

## 自己动手建造

你需要一个 Rust 工具链，网页控制台需要 Node.js 20。

```bash
git clone --recurse-submodules https://github.com/sctg-development/sctgdesk-server
cd sctgdesk-server
export DATABASE_URL=sqlite://$(pwd)/db_v2.sqlite3     # the sqlx macros check queries at compile time
cargo build --release --locked                         # hbbs, hbbr, rustdesk-utils in target/release
```

布景`SCTGDESK_SKIP_WEB_BUILD=1`无需Node.js即可构建（此时控制台只是占位符）。该[开发者手册](https://sctg-development.github.io/sctgdesk-server/)涵盖构建、测试、定制服务器及
客户端构建、打包、发布以及与上游的同步。

## 截图

### Web控制台

<img width="1085" alt="login" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/fe72a374-8a98-4606-8632-3d919f9317c9">

<img width="1285" alt="dashboard" src="https://github.com/sctg-development/sctgdesk-api-server/assets/165936401/0bb148d6-8723-491f-88c5-b98331d64f61">

<img width="1085" alt="devices" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/6ae55861-f65c-4950-a068-f22eef3ad81a">

<img width="1084" alt="users" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/8d225841-43f5-44f4-8d41-5b6ca3324096">

<img width="1087" alt="groups" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/d84ce3d3-1d19-4765-883f-001f313a4a1e">

<img width="1089" alt="address books" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/db13010b-077a-4e14-943b-9d8de3266f82">

<img width="730" alt="rules" src="https://github.com/sctg-development/sctgdesk-api-server/assets/165936401/3a990deb-d8bb-4725-a47d-435ec3667fee">

<img width="621" alt="add rules" src="https://github.com/sctg-development/sctgdesk-api-server/assets/165936401/355f3903-2b54-4b08-abd0-e33c84a260ed">

<img width="2880" height="3120" alt="image" src="https://github.com/user-attachments/assets/664c8872-f007-467d-ae23-149f7e566091" />

### API 文档

<img width="1502" alt="apidoc" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/88fe7910-fe62-43e5-a16c-70dc1201e040">

### 在客户端中

<img width="913" alt="client 1" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/1b253577-dce2-4163-9a49-ba4b3da37812">

<img width="923" alt="client 2" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/c49b3aba-b13f-4b15-a69c-d492a90e774a">

<img width="927" alt="client 3" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/f447f5fa-bc77-4bc6-858a-c6cadf9b7f6c">

## 安全性

*   嵌入式 API 服务器没有受到防止滥用保护：在前面放置一个 TLS 反向代理（HAProxy、NGINX、Caddy 等）
    以及 WebSocket 端口的[部署指南](docs/deployment.md#tls-reverse-proxy).
*   更改默认管理员密码，保留`id_ed25519`秘密并备份：改变它会让每个客户都拒绝
    你的服务器。
*   报告中描述的漏洞[SECURITY.md](SECURITY.md).

## 代码签名

为各版本的 Windows 可执行文件提供免费代码签名[SignPath.io](https://signpath.io)，其中
来自[SignPath 基金会](https://signpath.org).感谢 SignPath 对开源的支持
使用该服务的项目：签署程序显示其发布者，并允许Windows（SmartScreen）和杀毒软件
检查它在构建后没有被修改。

*   这些文件由 GitHub Actions 工作流从该仓库源构建（`.github/workflows/`），然后
    从同一运行发送到 SignPath：SignPath 检查这些文件是否来自此存储库。
*   macOS 程序会以维护者的 Apple 开发者 ID 签名并公证。
*   在运行下载的二进制文件前，请检查每次发布时发布的 SHA-256 总数。

## 许可证与源代码

SCTGDesk 通过[GNU Affero 通用公共许可证 v3](LICENSE).每个版本的源代码
位于该版本的标签中。如果你修改此软件并允许其他人使用，则
网络，许可条款第13条要求你向他们提供修改版本的相应源代码。

## 贡献

[开发者手册](https://sctg-development.github.io/sctgdesk-server/)·[CONTRIBUTING.md](CONTRIBUTING.md)·[CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)·[SECURITY.md](SECURITY.md).对于一般的自托管问题，[RustDesk 文档](https://rustdesk.com/docs/en/self-host/)同样适用。

如果你喜欢这部作品，考虑给它一颗星，或者[赞助](https://github.com/sponsors/sctg-development).
