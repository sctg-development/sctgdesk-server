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

**一個完整的自架遠端桌面伺服器：RustDesk 伺服器，加上 REST API、網頁主控台、網頁用戶端及
適用於 Linux、OpenWrt、Windows 和 macOS 的套件，開源上游版本未提供。**

SCTGDesk 是一款自架設的遠端桌面伺服器，擁有自身客戶端，源自[RustDesk](https://github.com/rustdesk/rustdesk).它是自由軟體，屬於**AGPL-3.0**.

> **SCTGDesk 是一個獨立專案。它與 RustDesk 專案並無關聯、背書或贊助
> 或 Purslane Ltd。**「RustDesk」是該專案的名稱;此處僅用來說明此軟體是什麼
> 衍生自並相容於。

這個儲存庫就是整個專案：伺服器、API 伺服器、網頁主控台以及用戶端覆蓋層。它取代
前任資料庫`sctgdesk-api-server`以及`sctgdesk`這些資料已被封存。

> **使用 SCTGDesk？告訴我們。**這張圖片已經被拉出超過十萬次，但我們聽到的你們很少。
> 一顆星星，一條線[討論](https://github.com/sctg-development/sctgdesk-server/discussions)或為[ADOPTERS.md](ADOPTERS.md)花點時間告訴我們這份工作很有用。
> 如果你的團隊依賴它，請閱讀[支援 SCTGDesk](#support-sctgdesk).

## 你得到的是什麼

*   RustDesk 伺服器：`hbbs`（ID 與會合伺服器）以及`hbbr`（中繼），加`rustdesk-utils`（金鑰對，
    連線檢查）。與官方 RustDesk 用戶端相容。
*   伺服器端的**加密的 TCP 與 WebSocket 連線**（金鑰交換版本 0 與 1），其中
    開源上游伺服器無法實作。這就是讓**網頁用戶端**工作。
*   A**REST API**嵌入於`hbbs`，與用戶端相容：登入（密碼，OpenID Connect / OAuth2：
    GitHub、Dex 或任何標準 OAuth2 提供者）、能在重新啟動後存活的工作階段、個人與共享通訊錄（每使用者及
    每組、唯讀/讀寫/管理員）、使用者與群組、軟體更新端點。
*   A**網頁主控台**管理所有這些，以及互動式 API 文件。
*   A**連接歷史**每個連線都有備註（完成了什麼），可搜尋並匯出成 CSV，由 RustDesk 用戶端填寫。
*   拒絕未驗證控制項的選項（`--logged-in-only`).
*   A**客戶**(`client/`）：上游 RustDesk 加上一個小型覆蓋層，在建置時以您的名稱、伺服器及
    key;以及**網頁用戶端**.

## 一台伺服器，所有平台

同一台伺服器可運行於資料中心機器、Windows 伺服器、Mac、Raspberry Pi 或路由器上，且皆來自同一平台
發佈時，並依各平台預期的格式：

|平台 |架構 |如何取得 |
|---|---|---|
|**Linux**|AMD64、Arm64、ArmV7（Armhf）|`deb`以及`rpm`套件，**已簽署的 apt 與 DNF 儲存庫**， 靜態二進位檔，Docker 映像檔（amd64， arm64） |
|**OpenWrt**25.12+ |x86\_64、aarch64、armv7，**MIPS 大端序**（ath79） 以及**MIPS 小端序**（ramips）|**已簽署`apk`儲存庫**，其中`procd`服務與 UCI 設定 |
|**Windows**|AMD64，arm64 |郵遞區號，**Winget**， 以及**原生 Windows 服務**(`sc.exe`) |
|**macOS**|Intel，Apple Silicon |郵區 |

每個 Linux 和 OpenWrt 的二進位檔都是**靜態**（musl）：沒有函式庫可安裝，任何發行版都用同一個檔案。

相容性是第一位：伺服器必須持續與官方 RustDesk 用戶端及我們上游的變更相容
檔案會保持較小，以便合併新的上游版本。

## 安裝

選一個。不管你選什麼，你都需要一個**金鑰對**以及下方的港口。

### Linux 套件（deb、rpm）及套件儲存庫

每個版本都有`sctgdesk-server-hbbs`,`sctgdesk-server-hbbr`以及`sctgdesk-server-utils`對於**amd64**,**arm64**以及**armv7**（32-bit ARM，`armhf`），如`.deb`以及`.rpm`，由靜態 musl 二進位檔建構（無函式庫依賴）。他們
取代前者`rustdesk-server-*`包裹。

**來自已簽署的資料庫**（系統更新）：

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

**或是從某個版本的檔案中：**

```bash
sudo apt install ./sctgdesk-server-hbbs_*_amd64.deb ./sctgdesk-server-hbbr_*_amd64.deb ./sctgdesk-server-utils_*_amd64.deb
# or: sudo dnf install ./sctgdesk-server-*.rpm
```

在空資料目錄上首次安裝時，會以隨機金鑰對啟動兩個服務;選項會放入`/etc/default/sctgdesk-hbbs`以及`-hbbr`（參見[部署指南](docs/deployment.md)，這也解釋了
從前者遷移`rustdesk-server-*`套件：**不要清除它們**).升級會重新啟動服務
正在執行的。資料已輸入`/var/lib/rustdesk-server`，登入`/var/log/rustdesk-server`;這些單元以 root 執行。

儲存庫與簽章金鑰的描述如下[套件儲存庫](docs/repositories.md).

### OpenWrt

適用於 OpenWrt 25.12 及更新版本 （`apk`），在 x86\_64、ARM（aarch64、armv7）及 MIPS（`mips_24kc`對於 ath79，`mipsel_24kc`對於
RAMIPS）路由器：

```sh
wget -O /etc/apk/keys/sctgdesk.rsa.pub https://sctg-development.github.io/sctgdesk-server/apk/sctgdesk.rsa.pub
. /etc/openwrt_release        # DISTRIB_ARCH: the architecture of the packages of your router, for example mips_24kc
echo "https://sctg-development.github.io/sctgdesk-server/apk/$DISTRIB_ARCH/APKINDEX.tar.gz" > /etc/apk/repositories.d/sctgdesk.list
apk update && apk add sctgdesk-server-hbbs sctgdesk-server-hbbr
```

每個計畫都是`procd`以 UCI 配置的服務（`/etc/config/sctgdesk-hbbs`).`hbbs`在 MIPS 上約有 13 MB（已建置）
其他架構則為 33 MB：除非快閃記憶體有空間，否則請將其及其資料放在 USB 磁碟或
extroot;`hbbr`是 3 MB。該`mips_24kc`組裝在兩台真實的 ath79 路由器（QCA9558 與 QCA956X）上進行測試;另一台
架構僅在 QEMU 或其他硬體上運行。較舊的 OpenWrt 版本與其他版本
架構可以使用版本的靜態二進位檔。詳細資訊：[套件儲存庫](docs/repositories.md).

### 二進位檔（Linux、Windows、macOS）

該[發行作品](https://github.com/sctg-development/sctgdesk-server/releases)頁面也包含壓縮檔，具備`hbbs`,`hbbr`以及`rustdesk-utils`適用於 Windows（amd64、arm64）及 macOS（Intel、Apple Silicon），搭配`SHA256SUMS-*`檔案。
解壓縮後，從資料應該存放的目錄執行（參見[首次演出](#first-run)).

關於**Windows**它們可以安裝於以下方式`winget install SCTG.SCTGDeskServer --scope machine`並以服務形式運行
(`hbbs.exe --windows-service`，以 創建`sc.exe`）： 參見[在 Windows 上](docs/windows.md).

Windows 可執行檔以程式碼簽名，且免費，由以下方式[SignPath.io](https://signpath.io)持有來自
該[SignPath 基金會](https://signpath.org).參見[程式碼簽署](#code-signing).

### Docker

圖片發佈於[Docker 樞紐](https://hub.docker.com/r/sctg/sctgdesk-server/)如`sctg/sctgdesk-server`.
另存為`docker-compose.yml`，取代`sctgdesk.example.com`附上您的伺服器地址：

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

對於 SELinux，請附加`:z`到卷，或使用`--security-opt label=disable`.沒有`--net=host`直接點對點
連線無法正常運作（所有設備都經過繼電器）。舵手圖已在內`deploy/helm`（待重構）以及
範例顯示於`kubernetes/`.

### 移植版本

|埠 |協定 |使用者 |目的 |
|---|---|---|---|
|21114 |TCP |`hbbs`|REST API、網頁控制台、API 文件（`--api-port`) |
|21115 |TCP |`hbbs`|NAT 類型測試 |
|21116 |TCP +**UDP**|`hbbs`|ID / 會合 |
|21117 |TCP |`hbbr`|中繼 |
|21118 |TCP |`hbbs`|WebSocket（網頁用戶端）|
|21119 |TCP |`hbbr`|WebSocket（網頁用戶端）|

請在防火牆上開啟它們。API 和 WebSocket 連接埠應該位於網際網路上的 TLS 反向代理後方：請參閱
該[部署指南](docs/deployment.md).

## 首次演出

`hbbs`以及`hbbr`將他們的資料（金鑰對、SQLite 資料庫）保存在**現行目錄**.

```bash
mkdir -p /var/lib/sctgdesk && cd /var/lib/sctgdesk
hbbr &
hbbs -r relay.example.com &
```

首次起跑`hbbs`創造`id_ed25519`（秘密） 以及`id_ed25519.pub`（**公鑰**，你將它交給
您的客戶）。若要自行建立金鑰配對，或檢查其中一組：

```bash
rustdesk-utils genkeypair
rustdesk-utils validatekeypair <public key> <secret key>
```

若要拒絕沒有金鑰的用戶端，請以以下方式啟動兩台伺服器`-k <key>`（或`KEY=<key>`).檢查一下
伺服器在所有連接埠上回應如下：`rustdesk-utils doctor <server>`.

**預設管理員。**網頁主控台位於`http://<server>:21114/`以及 API 文件`http://<server>:21114/api/doc/`.一個新的資料庫包含使用者`admin`使用密碼`Hello,world!`，即
公眾：**首次登入時更改**.

## 配置

`hbbs`以及`hbbr`在命令列上取得選項（`hbbs --help`）以及來自環境變數，或`.env`檔案。

|變數 |二進位 |說明 |
|--- |--- |--- |
|ALWAYS_USE_RELAY |hbbs |如果設定為**「Y」**禁止直接連線 |
|DB_URL |hbbs |SQLite 資料庫路徑（預設）`./db_v2.sqlite3`) |
|LOGGED_IN_ONLY |hbbs |如果設定為**「Y」**只有已登入的使用者才能控制對等端（與`--logged-in-only`) |
|ONLINE_LOGGED_IN_ONLY |hbbs |如果設定為**「Y」**只有已登入使用者的地址會被告知哪些裝置正在線上（與`--online-logged-in-only`);預設關閉，請參閱[部署指南](docs/deployment.md#only-logged-in-users-see-who-is-online)|
|ALLOW_REMOTE_BACKUP |hbbs |如果設定為**「Y」**，管理員可以下載備份（資料庫、金鑰對、設定），並搭配`GET /api/backup`或從主控台（與`--allow-remote-backup`);預設關閉，請參閱[部署指南](docs/deployment.md#download-a-backup)|
|RELAY_APPROVAL |hbbs， hbbr |如果設定為**「Y」**在這兩件事上，`hbbr`僅轉傳`hbbs`轉發（與`--relay-approval`);預設關閉，請參閱[部署指南](docs/deployment.md#relay-only-the-sessions-of-hbbs)|
|REQUIRE_KX_V1 |hbbs |如果設定為**「Y」**拒絕使用舊版（版本 0）TCP 金鑰交換的用戶端（與`--require-kx-v1`) |
|DOWNGRADE_START_CHECK |HBBR |降級檢查前的延遲（秒數） |
|DOWNGRADE_THRESHOLD |HBBR |降級檢查門檻（bit/ms） |
|KEY |hbbs/hbbr |如果設定為 ，則強制使用特定鍵，若設定為**"\_"**強制使用任意金鑰 |
|LIMIT_SPEED |hbbr |速限（以 Mb/s） |
|OAUTH2\_CONFIG_FILE |hbbs |OAuth2 / OpenID Connect 提供者檔案的路徑（`oauth2.toml`) |
|OAUTH2\_CREATE_USER |hbbs |如果設定為**"1"**首次登入時使用提供者建立使用者 |
|埠 |HBBS/HBBR |聆聽埠（HBBS 為 21116 - HBBR 為 21117）|
|HEALTH_PORT |HBBR |如果設定，HBBR 會回應`GET /livez`以及`GET /readyz`（HTTP）在此埠上;預設關閉 |
|中繼 |hbbs |執行 hbbr 的機器的 IP 位址/DNS 名稱（以逗號分隔）|
|LOG_FORMAT |HBBS， HBBR |**“json”**：每條日誌行一個 JSON 物件 （`time`,`level`,`target`,`file`,`line`,`msg`);預設：文字 |
|RUST_LOG |全部 |設定除錯等級（錯誤|警告|資訊|除錯|追蹤）|
|ROCKET_SECRET_KEY |hbbs |用於簽署 API 伺服器 Cookie 的金鑰（base64,64 位元組）。預設值：於首次啟動時產生`secret_key.txt`資料庫旁 |
|TRUSTED_PROXIES |hbbs， hbbr |反向代理的地址或網路（以逗號分隔），其`X-Real-IP`以及`X-Forwarded-For`相信是 WebSocket 埠口的配置;預設值：無，詳見[部署指南](docs/deployment.md#the-address-of-the-clients-behind-a-proxy)|
|S3CONFIG_FILE |hbbs |軟體更新檔案路徑（`s3config.toml`) |
|SINGLE_BANDWIDTH |hbbr |單一連線的最大頻寬（單位：Mb/s）|
|TOTAL_BANDWIDTH |hbbr |最大總頻寬（單位：Mb/s） |

### 只有已登入的使用者才能控制

`--logged-in-only`（或`LOGGED_IN_ONLY=Y`）`hbbs`詢問 API 伺服器用戶端的權杖是否為有效
在連線兩個節點之前，會話。任何人仍然可以註冊自己的裝置，但沒有人能控制裝置
未登入。未登入的用戶端會看到「此連線不被允許。您尚未登入。」;一
其會話結束時顯示「您的會話已過期」。

### 使用 GitHub、Dex 或其他 OAuth2 提供者登入

複製`oauth2.toml`並填寫您使用的提供者（每個提供者都需要在該提供者註冊的應用程式，該應用程式的提供者
回呼是您的 API 伺服器）。可登入的提供者類型包括`Github`,`Dex`以及通用名`Oauth2`（任何
標準 OAuth2 / OpenID Connect 提供者：你提供其位址）。網頁主控台會將檔案與真實檔案進行核對
在儲存之前先設定提供者。然後設定`OAUTH2_CONFIG_FILE=oauth2.toml`， 以及`OAUTH2_CREATE_USER=1`要建立
使用者在首次登入時。請參閱[部署指南](docs/deployment.md#login-with-openid-connect-and-oauth2).

> **1.1.16-sctg.14 之後的重大變更：**提供者帳戶現在已透過驗證電子郵件與主控台帳戶連結
> 地址而非姓名。[升級前請先檢查您的帳戶](docs/deployment.md#upgrading-from-1116-sctg14-or-earlier-breaking-change).

### 客戶端更新

客戶端可以在你的 API 伺服器上尋找新版本，而不是 GitHub：答案是`POST /api/software/version/latest`（對現有 RustDesk 用戶端的檢查） 以及`GET /api/software/releases/latest`.
最新版本及下載連結皆可閱讀於`s3config.toml`（相容 S3 儲存），參見[REST API](docs/api.md#software-update-endpoints).

## 客戶

*   **官方 RustDesk 用戶端**與這台伺服器合作：把你的伺服器和公鑰給他們。
*   **SCTGDesk 用戶端**是上游的 RustDesk 加上我們的覆蓋層（名稱、圖示、預設伺服器和金鑰）。你自己建置它
    關於您自己的伺服器，請參閱[自訂建置](docs/custom-builds.md#the-client).該**網頁用戶端**由
    同樣的疊加層。

## 支援 SCTGDesk

SCTGDesk 是免費的，而且一直都是免費的。它也由一個非常小的團隊在空閒時間維護，而且很容易
忘了有人在背後`docker pull`.

**這份工作到底是什麼。**在每次上游 RustDesk 版本發布後，並保持伺服器相容性
官方用戶端;加密的 TCP/WebSocket 金鑰交換，以及上游未提供的網頁用戶端;
為五個平台（包括 MIPS 路由器，也就是真正的硬體）建置、簽署與測試套件;
發佈 apt、dnf 和 apk 儲存庫;解答問題;以及安全性修正。

**如果 SCTGDesk 能幫你節省時間，或是執行你業務所依賴的服務，請考慮支持它：**

*   **公司與團隊**：如果你為員工、客戶或產品經營 SCTGDesk，贊助就是
    這是確保專案在兩年後仍能維持維護的最直接方式。這也讓我們能優先排序
    提供您所要求的功能與修正。
*   **個人與家庭實驗室**：即使是微小的每月金額，也足以告訴我們這項工作值得繼續。

<!-- Adjust to match the tiers configured on https://github.com/sponsors/sctg-development -->

| |你能得到什麼 |
|---|---|
|**任何金額**|我們的謝意，以及你的名字（如果你願意的話）也在裡面[SPONSORS.md](SPONSORS.md)|
|**支持者**|您在這份 README 中填寫您的姓名或標誌 |
|**商業**|本說明文件及文件網站上的標誌與連結，並優先關注您的問題 |

**[成為 GitHub 贊助商](https://github.com/sponsors/sctg-development)**

**沒錢？你還是可以幫忙。**

*   為資料庫加星點：別人就是怎麼找到這個專案的。
*   告訴我們你如何使用它[討論](https://github.com/sctg-development/sctgdesk-server/discussions)或[ADOPTERS.md](ADOPTERS.md)（公司名稱為選填）。
*   回報日誌錯誤、測試預發布版本、改進文件或翻譯。
*   將 SCTGDesk 打包為我們尚未涵蓋的發行。

### 贊助商

<!-- Add sponsors here, with their agreement. -->

感謝所有支持本計畫的人，特別是[@KardelSniper](https://github.com/KardelSniper)，我們的第一位贊助商。

## 自己動手組裝

你需要一個 Rust 工具鏈，網頁控制台需要 Node.js 20。

```bash
git clone --recurse-submodules https://github.com/sctg-development/sctgdesk-server
cd sctgdesk-server
export DATABASE_URL=sqlite://$(pwd)/db_v2.sqlite3     # the sqlx macros check queries at compile time
cargo build --release --locked                         # hbbs, hbbr, rustdesk-utils in target/release
```

Set`SCTGDESK_SKIP_WEB_BUILD=1`無需Node.js即可建構（此時主控台只是佔位符）。該[開發者手冊](https://sctg-development.github.io/sctgdesk-server/)涵蓋建置、測試、客製化伺服器及
客戶端建置、封裝、發佈及與上游同步。

## 截圖

### 網頁主控台

<img width="1085" alt="login" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/fe72a374-8a98-4606-8632-3d919f9317c9">

<img width="1285" alt="dashboard" src="https://github.com/sctg-development/sctgdesk-api-server/assets/165936401/0bb148d6-8723-491f-88c5-b98331d64f61">

<img width="1085" alt="devices" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/6ae55861-f65c-4950-a068-f22eef3ad81a">

<img width="1084" alt="users" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/8d225841-43f5-44f4-8d41-5b6ca3324096">

<img width="1087" alt="groups" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/d84ce3d3-1d19-4765-883f-001f313a4a1e">

<img width="1089" alt="address books" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/db13010b-077a-4e14-943b-9d8de3266f82">

<img width="730" alt="rules" src="https://github.com/sctg-development/sctgdesk-api-server/assets/165936401/3a990deb-d8bb-4725-a47d-435ec3667fee">

<img width="621" alt="add rules" src="https://github.com/sctg-development/sctgdesk-api-server/assets/165936401/355f3903-2b54-4b08-abd0-e33c84a260ed">

<img width="2880" height="3120" alt="image" src="https://github.com/user-attachments/assets/664c8872-f007-467d-ae23-149f7e566091" />

### API 文件

<img width="1502" alt="apidoc" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/88fe7910-fe62-43e5-a16c-70dc1201e040">

### 在用戶端

<img width="913" alt="client 1" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/1b253577-dce2-4163-9a49-ba4b3da37812">

<img width="923" alt="client 2" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/c49b3aba-b13f-4b15-a69c-d492a90e774a">

<img width="927" alt="client 3" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/f447f5fa-bc77-4bc6-858a-c6cadf9b7f6c">

## 安全性

*   內嵌 API 伺服器無法防止濫用：在前面放置 TLS 反向代理（HAProxy、NGINX、Caddy 等）即可
    以及 WebSocket 埠的[部署指南](docs/deployment.md#tls-reverse-proxy).
*   變更預設的管理員密碼，保留`id_ed25519`秘密並備份：改變它會讓每個客戶都拒絕
    你的伺服器。
*   依照描述回報漏洞[SECURITY.md](SECURITY.md).

## 程式碼簽署

針對各版本的 Windows 執行檔提供免費的程式碼簽章功能[SignPath.io](https://signpath.io)，其中
來自[SignPath 基金會](https://signpath.org).感謝 SignPath 支持開源
具備此服務的專案：簽署的程式會顯示其發行者，並允許 Windows（SmartScreen）及防毒軟體
檢查它在建置後沒有被修改。

*   這些檔案是由 GitHub Actions 工作流程從此儲存庫的原始碼建立的 （`.github/workflows/`），然後
    從同一執行傳送至 SignPath：SignPath 會檢查這些資料是否來自此儲存庫。
*   macOS 程式會以維護者的 Apple 開發者 ID 簽署並公證。
*   在執行下載的二進位檔前，請檢查每次發行時發佈的 SHA-256 總和。

## 授權與原始碼

SCTGDesk 以[GNU Affero 通用公共授權 v3](LICENSE).每個版本的原始碼
位於該版本的標籤中。如果您修改此軟體並允許他人使用，並透過
Network，授權條款第 13 節要求你提供他們修改版本的相應原始碼。

## 貢獻

[開發者手冊](https://sctg-development.github.io/sctgdesk-server/)·[CONTRIBUTING.md](CONTRIBUTING.md)·[CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)·[SECURITY.md](SECURITY.md).對於一般的自我託管問題，該[RustDesk 文件](https://rustdesk.com/docs/en/self-host/)同樣適用。

如果你喜歡這部作品，不妨給它一顆星，或[贊助 IT](https://github.com/sponsors/sctg-development).
