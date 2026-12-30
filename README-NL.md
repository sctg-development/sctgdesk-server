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

**Een complete zelfgehoste remote-desktopserver: de RustDesk-server, plus de REST API, webconsole, webclient en
pakketten voor Linux, OpenWrt, Windows en macOS die de open-source upstream niet wordt geleverd.**

SCTGDesk is een zelfgehoste remote-desktopserver, met eigen clients, afgeleid van[RustDesk](https://github.com/rustdesk/rustdesk). Het is vrije software onder de**AGPL-3.0**.

> **SCTGDesk is een onafhankelijk project. Het is niet gelieerd aan, niet gesponsord door of gesponsord door het RustDesk-project
> of Purslane Ltd.**"RustDesk" is de naam van dat project; het wordt hier alleen gebruikt om aan te geven wat deze software is
> afgeleid van en compatibel met.

Deze repository is het hele project: de server, de API-server, de webconsole en de client-overlay. Het vervangt
De voormalige repositories`sctgdesk-api-server`en`sctgdesk`, die zijn gearchiveerd.

> **Gebruik je SCTGDesk? Vertel het ons.**Het beeld is al meer dan 100.000 keer geraadpleegd, maar we horen van heel weinig van jullie. 
> Een ster, een lijn in[Discussies](https://github.com/sctg-development/sctgdesk-server/discussions)of een vermelding in[ADOPTERS.md](ADOPTERS.md)Neemt een minuut en vertelt ons dat het werk nuttig is. 
> Als jouw team ervan afhankelijk is, lees dit dan[Ondersteuning van SCTGDesk](#support-sctgdesk).

## Wat je krijgt

*   De RustDesk-server:`hbbs`(ID en rendez-vousserver) en`hbbr`(relay), plus`rustdesk-utils`(sleutelparen, 
    connectiviteitscontrole). Compatibel met de officiële RustDesk-clients.
*   De serverzijde van de**versleutelde TCP- en WebSocket-verbinding**(sleuteluitwisselingsversies 0 en 1), waarvan de
    open-source upstream server wordt niet geïmplementeerd. Dit is wat de**webclient**Werken.
*   A**REST API**ingebed in`hbbs`, compatibel met de clients: login (wachtwoord, OpenID Connect / OAuth2: 
    GitHub, Dex of een standaard OAuth2-provider), sessies die een herstart overleven, persoonlijke en gedeelde adresboeken (per gebruiker en
    per groep, alleen-lezen / lezen-schrijven / beheerder), gebruikers en groepen, software-update-eindpunten.
*   A**webconsole**om dat allemaal te beheren, en interactieve API-documentatie.
*   A**Verbindingsgeschiedenis**met een aantekening bij elke verbinding (wat er is gedaan), doorzoekbaar en exporteerbaar naar CSV, ingevuld door de RustDesk-clients.
*   Een optie om niet-geauthenticeerde controle te weigeren (`--logged-in-only`).
*   A**cliënt**(`client/`): upstream RustDesk plus een kleine overlay, bij bouwtijd voorzien van jouw naam, servers en
    key; en een**webclient**.

## Eén server, elk platform

Dezelfde server draait op een datacenter, een Windows-server, een Mac, een Raspberry Pi of een router, vanaf dezelfde
Release, met de formaten die elk platform verwacht:

| Platform | Architecturen | Hoe je het krijgt |
|---|---|---|
|**Linux**| amd64, arm64, armv7 (armhf) |`deb`en`rpm`pakketten,**ondertekende apt- en dnf-repositories**, statische binairs, Docker-afbeelding (amd64, arm64) |
|**OpenWrt**25,12+ | x86\_64, aarch64, armv7,**MIPS big endian**(ath79) en**MIPS kleine endian**(ramips) |**ondertekend`apk`repository**, met een`procd`service en UCI-configuratie |
|**Windows**| amd64, arm64 | zip,**Winget**, en**native Windows-services**(`sc.exe`) |
|**macOS**| Intel, Apple Silicon | zip |

Elke Linux- en OpenWrt-binary is**statisch**(musl): geen bibliotheek om te installeren, hetzelfde bestand op welke distributie dan ook.

Compatibiliteit komt voorop: de server moet blijven werken met officiële RustDesk-clients en onze wijzigingen voor upstream
bestanden worden klein gehouden zodat nieuwe upstream-releases kunnen worden samengevoegd.

## Installeren

Kies er één. Wat je ook kiest, je hebt een**Sleutelpaar**en de poorten daaronder.

### Linux-pakketten (deb, rpm) en pakketrepositories

Elke release heeft`sctgdesk-server-hbbs`,`sctgdesk-server-hbbr`en`sctgdesk-server-utils`voor**amd64**,**arm64**en**armv7**(32-bit ARM,`armhf`), als`.deb`en`.rpm`, built from static musl binaries (no library dependency). They
replace the former `rustdesk-server-*`en de API-documentatie op

**. Een nieuwe database heeft de gebruiker**met het wachtwoord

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

**, wat is
Publiek:**

```bash
sudo apt install ./sctgdesk-server-hbbs_*_amd64.deb ./sctgdesk-server-hbbr_*_amd64.deb ./sctgdesk-server-utils_*_amd64.deb
# or: sudo dnf install ./sctgdesk-server-*.rpm
```

wijzig het bij de eerste aanmelding`/etc/default/sctgdesk-hbbs`.`-hbbr`Configuratie[en](docs/deployment.md)Opties kiezen op de opdrachtregel (`rustdesk-server-*`) en vanuit omgevingsvariabelen, of een**Bestand.**| variabele | binair | beschrijving |
| --- | --- | --- |
| ALWAYS_USE_RELAY | hbbs | indien ingesteld op`/var/lib/rustdesk-server`"Y"`/var/log/rustdesk-server`Directe peerverbinding wordt niet toegestaan |
| DB_URL | hbbs | pad van de SQLite-database (standaard

) |
| LOGGED_IN_ONLY | HBBS | indien ingesteld op["Y"](docs/repositories.md)alleen ingelogde gebruikers kunnen een peer bedienen (hetzelfde als

### ) |&#xA;| ONLINE_LOGGED_IN_ONLY | HBBS | als ingesteld op

"Y"`apk`alleen de adressen van ingelogde gebruikers krijgen te horen welke apparaten online zijn (hetzelfde als`mips_24kc`); standaard uit, zie`mipsel_24kc`De Implementatiegids

```sh
wget -O /etc/apk/keys/sctgdesk.rsa.pub https://sctg-development.github.io/sctgdesk-server/apk/sctgdesk.rsa.pub
. /etc/openwrt_release        # DISTRIB_ARCH: the architecture of the packages of your router, for example mips_24kc
echo "https://sctg-development.github.io/sctgdesk-server/apk/$DISTRIB_ARCH/APKINDEX.tar.gz" > /etc/apk/repositories.d/sctgdesk.list
apk update && apk add sctgdesk-server-hbbs sctgdesk-server-hbbr
```

|
| ALLOW_REMOTE_BACKUP | hbbs | indien ingesteld op`procd`"Y"`/etc/config/sctgdesk-hbbs`, een beheerder kan een back-up downloaden (database, sleutelpaar, configuratie) met`hbbs`of vanaf de console (hetzelfde als`hbbr`); standaard uit, zie`mips_24kc`De Implementatiegids[|
| RELAY_APPROVAL | hbbs, hbbr | indien ingesteld op](docs/repositories.md)"Y"

### op beide,

Geeft alleen de sessies door die[doorgestuurd (hetzelfde als](https://github.com/sctg-development/sctgdesk-server/releases)); standaard uit, zie`hbbs`De Implementatiegids`hbbr`|
| REQUIRE_KX_V1 | HBBS | indien ingesteld op`rustdesk-utils`"Y"`SHA256SUMS-*`weigert clients die de legacy (versie 0) TCP-sleuteluitwisseling gebruiken (hetzelfde als[) |
| DOWNGRADE_START_CHECK | HBR | vertraging (in seconden) vóór downgrade-controle |
| DOWNGRADE_THRESHOLD | HBBR | Drempel voor downgrade check (bit/ms) |
| KEY | hbbs/hbbr | als ingesteld dwing je het gebruik van een specifieke sleutel af, als ingesteld op](#first-run)"\_"

het gebruik van willekeurige toets afdwingen |
| LIMIT_SPEED | HBBR | snelheidslimiet (in Mb/s) |
| OAUTH2\_CONFIG_FILE | hbbs | pad van het OAuth2 / OpenID Connect-providerbestand (**) |
| OAUTH2\_CREATE_USER | HBBS | indien ingesteld op**"1"`winget install SCTG.SCTGDeskServer --scope machine`Een gebruiker aanmaken bij de eerste login met een provider |
| PORT | HBBS/HBBR | Luisterpoort (21116 voor HBBS - 21117 voor HBBR) |
| HEALTH_PORT | hbbr | indien ingesteld, antwoordt HBBR`hbbs.exe --windows-service`en`sc.exe`(HTTP) op deze poort; standaard uit |
| RELAY | HBBS | IP-adres/DNS-naam van de machines waarop HBR draait (gescheiden door komma) |
| LOG_FORMAT | HBBS, HBB |["JSON"](docs/windows.md): één JSON-object per loglijn (

,[,](https://signpath.io),[,](https://signpath.org),[); Standaard: tekst |
| RUST_LOG | alles | debugniveau instellen (fout|waarschuwing|info|debug|trace) |
| ROCKET_SECRET_KEY | hbbs | sleutel die de cookies van de API-server ondertekent (base64, 64 bytes). Standaard: gegenereerd bij de eerste start in](#code-signing)naast de database |
| TRUSTED_PROXIES | HBBS, HBBR | adressen of netwerken (gescheiden door komma) van de omgekeerde proxy's waarvan

### en

worden geloofd op de WebSocket-poorten; standaard: geen, zie[De Implementatiegids](https://hub.docker.com/r/sctg/sctgdesk-server/)|
| S3CONFIG_FILE | hbbs | pad van het software-updatebestand (`sctg/sctgdesk-server`) |
| SINGLE_BANDWIDTH | HBBR | maximale bandbreedte voor één enkele verbinding (in Mb/s) |
| TOTAL_BANDWIDTH | HBBR | maximale totale bandbreedte (in Mb/s) |`docker-compose.yml`Alleen ingelogde gebruikers kunnen het bedienen`sctgdesk.example.com`(of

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

) maakt`:z`vraag de API-server of het token van de client een live is
sessie voordat het twee peers verbindt. Iedereen kan zijn apparaat nog steeds registreren, maar niemand kan een apparaat bedienen
zonder in te loggen. Een client die niet is ingelogd ziet "De verbinding is niet toegestaan. U bent niet ingelogd."; één
wiens sessie eindigde toont "Uw sessie is verlopen."`--security-opt label=disable`Log in met GitHub, Dex of een andere OAuth2-provider`--net=host`Kopieer`deploy/helm`en vul de aanbieders in die u gebruikt (elk heeft een aanvraag nodig die geregistreerd is bij de aanbieder, wiens aanbieder
callback is uw API-server). De aanbiedertypes die kunnen inloggen zijn`kubernetes/`,

### en het generieke

(any
standaard OAuth2 / OpenID Connect-provider: u geeft de adressen op). De webconsole controleert een bestand tegen het echte
provider voordat je het opslaat. Stel dan in`hbbs`, en`--api-port`om de
gebruiker bij de eerste inlog. Zie de`hbbs`Implementatiegids**.**Wijziging doorbreken na 1.1.16-sctg.14:`hbbs`provideraccounts worden nu gekoppeld aan console-accounts via geverifieerde e-mail
adres in plaats van naam.`hbbr`Controleer uw accounts voordat u upgrade`hbbs`.`hbbr`Updates van de client

De clients kunnen op uw API-server naar nieuwe versies zoeken in plaats van op GitHub: dat antwoordt[(de controle van huidige RustDesk-clients) en](docs/deployment.md). 
De nieuwste versie en de downloadlinks worden voorgelezen vanaf

## (S3-compatibele opslag), zie

`hbbs`de REST API`hbbr`.**Klanten**Officiële RustDesk-clients

```bash
mkdir -p /var/lib/sctgdesk && cd /var/lib/sctgdesk
hbbr &
hbbs -r relay.example.com &
```

Werk samen met deze server: geef ze je server en je publieke sleutel.`hbbs`De SCTGDesk-client`id_ed25519`is upstream RustDesk plus onze overlay (naam, iconen, standaardservers en sleutel). Jij bouwt het
Voor uw eigen servers, zie`id_ed25519.pub`aangepaste builds**. De**webclient

```bash
rustdesk-utils genkeypair
rustdesk-utils validatekeypair <public key> <secret key>
```

is gebouwd uit
Dezelfde overlay.`-k <key>`Ondersteuning van SCTGDesk`KEY=<key>`SCTGDesk is gratis en blijft gratis. Het wordt ook onderhouden door een heel klein team in zijn vrije tijd, en het is eenvoudig om
vergeet dat er iemand achter een`rustdesk-utils doctor <server>`.

**Wat het werk eigenlijk is.**Elke upstream RustDesk-release volgen en de server compatibel houden met
officiële clients; de versleutelde TCP/WebSocket-sleuteluitwisseling en de webclient die upstream niet biedt; 
het bouwen, ondertekenen en testen van pakketten voor vijf platforms (inclusief MIPS-routers, wat echte hardware betekent); 
het publiceren van de apt-, dnf- en apk-repositories; het oplossen van problemen; en beveiligingsoplossingen.`http://<server>:21114/`Als SCTGDesk je tijd bespaart of iets runt waarop je bedrijf afhankelijk is, overweeg dan om het te ondersteunen:`http://<server>:21114/api/doc/`. A new database has the user `admin` with the password `Hello,world!`, which is
public: **change it at the first login**.

## Configuration

`hbbs` and `hbbr` take options on the command line (`hbbs --help`) and from environment variables, or an `.env`
file.

| variable | binary | description |
| --- | --- | --- |
| ALWAYS_USE_RELAY | hbbs | if set to **"Y"** disallows direct peer connection |
| DB_URL | hbbs | path of the SQLite database (default `./db_v2.sqlite3`) |
| LOGGED_IN_ONLY | hbbs | if set to **"Y"** only logged-in users can control a peer (same as `--logged-in-only`) |
| ONLINE_LOGGED_IN_ONLY | hbbs | if set to **"Y"** only the addresses of logged-in users are told which devices are online (same as `--online-logged-in-only`); off by default, see [the deployment guide](docs/deployment.md#only-logged-in-users-see-who-is-online) |
| ALLOW_REMOTE_BACKUP | hbbs | if set to **"Y"**, an administrator can download a backup (database, key pair, configuration) with `GET /api/backup` or from the console (same as `--allow-remote-backup`); off by default, see [the deployment guide](docs/deployment.md#download-a-backup) |
| RELAY_APPROVAL | hbbs, hbbr | if set to **"Y"** on both, `hbbr` only relays the sessions that `hbbs` forwarded (same as `--relay-approval`); off by default, see [the deployment guide](docs/deployment.md#relay-only-the-sessions-of-hbbs) |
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
