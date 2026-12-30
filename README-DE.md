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

**Ein vollständiger selbstgehosteter Remote-Desktop-Server: der RustDesk-Server plus die REST-API, Webkonsole, Webclient und
Pakete für Linux, OpenWrt, Windows und macOS, die vom Open-Source-Upstream nicht ausgeliefert werden.**

SCTGDesk ist ein selbstgehosteter Remote-Desktop-Server mit eigenen Clients, abgeleitet von[RustDesk](https://github.com/rustdesk/rustdesk). Es handelt sich um freie Software unter der**AGPL-3.0**.

> **SCTGDesk ist ein unabhängiges Projekt. Es ist weder mit dem RustDesk-Projekt verbunden, davon unterstützt noch gefördert
> oder Purslane Ltd.**"RustDesk" ist der Name dieses Projekts; er wird hier nur verwendet, um auszudrücken, was diese Software ist
> abgeleitet von und kompatibel mit.

Dieses Repository ist das gesamte Projekt: der Server, der API-Server, die Webkonsole und das Client-Overlay. Es ersetzt
Die ehemaligen Repositories`sctgdesk-api-server`und`sctgdesk`, die archiviert sind.

> **Mit SCTGDesk? Erzähl uns.**Das Bild wurde mehr als 100.000 Mal abgezogen, aber von nur wenigen von Ihnen hören wir. 
> Ein Stern, eine Linie in[Diskussionen](https://github.com/sctg-development/sctgdesk-server/discussions)oder ein Eintrag in[ADOPTERS.md](ADOPTERS.md)Es dauert einen Moment und sagt uns, dass die Arbeit nützlich ist. 
> Wenn Ihr Team darauf angewiesen ist, lesen Sie bitte[SCTGDesk unterstützen](#support-sctgdesk).

## Was du bekommst

*   Der RustDesk-Server:`hbbs`(ID und Rendezvous-Server) und`hbbr`(Staffel), plus`rustdesk-utils`(Schlüsselpaare, 
    Konnektivitätsprüfung). Kompatibel mit den offiziellen RustDesk-Clients.
*   Die Serverseite der**verschlüsselte TCP- und WebSocket-Verbindung**(Schlüsselaustauschversionen 0 und 1), die die
    Open-Source-Upstream-Server wird nicht implementiert. Das ist es, was die**Webclient**Arbeit.
*   A**REST API**eingebettet in`hbbs`, kompatibel mit den Clients: Login (Passwort, OpenID Connect / OAuth2: 
    GitHub, Dex oder jeder Standard-OAuth2-Anbieter), Sitzungen, die einen Neustart überstehen, persönliche und geteilte Adressbücher (pro Benutzer und
    pro Gruppe, nur Lese-/Schreib- / Admin-Optionen), Benutzer und Gruppen, Software-Update-Endpunkte.
*   A**Webkonsole**um all das zu verwalten, sowie interaktive API-Dokumentation.
*   A**Verbindungshistorie**mit einer Anmerkung zu jeder Verbindung (was gemacht wurde), durchsuchbar und exportierbar in CSV, ausgefüllt von den RustDesk-Clients.
*   Eine Option, eine nicht authentifizierte Kontrolle abzulehnen (`--logged-in-only`).
*   A**Client**(`client/`): Upstream RustDesk plus ein kleines Overlay, das zum Build-Zeitpunkt mit Ihrem Namen, Servern und
    Schlüssel; und eine**Webclient**.

## Ein Server, jede Plattform

Derselbe Server läuft auf einem Rechenzentrum, einem Windows-Server, einem Mac, einem Raspberry Pi oder einem Router vom selben Gerät aus
Veröffentlichung, mit den Formaten, die jede Plattform erwartet:

| Plattform | Architekturen | Wie man es bekommt |
|---|---|---|
|**Linux**| amd64, arm64, armv7 (ARMHF) |`deb`und`rpm`Pakete,**Signierte APT- und DNF-Repositories**, statische Binärdate, Docker-Abbild (amd64, arm64) |
|**OpenWrt**25,12+ | x86\_64, aarch64, armv7,**MIPS Big Endian**(ath79) und**MIPS Little Endian**(Ramips) |**unterzeichnet`apk`Repository**, mit einem`procd`Service und UCI-Konfiguration |
|**Windows**| amd64, arm64 | zip,**Winget**, und**native Windows-Dienste**(`sc.exe`) |
|**macOS**| Intel, Apple Silicon | zip |

Jede Linux- und OpenWrt-Binärdatei ist**statisch**(MUSL): Keine Bibliothek zu installieren, dieselbe Datei auf jeder Distribution.

Kompatibilität steht an erster Stelle: Der Server muss weiterhin mit offiziellen RustDesk-Clients und unseren Änderungen im Upstream funktionieren
Dateien werden klein gehalten, damit neue Upstream-Releases zusammengeführt werden können.

## Installieren

Such dir einen aus. Was auch immer du wählst, du brauchst einen**Schlüsselpaar**und die Ports darunter.

### Linux-Pakete (deb, rpm) und Paket-Repositories

Jede Veröffentlichung hat`sctgdesk-server-hbbs`,`sctgdesk-server-hbbr`und`sctgdesk-server-utils`für**amd64**,**arm64**und**armv7**(32-Bit-ARM,`armhf`), als`.deb`und`.rpm`, aufgebaut aus statischen Musl-Binärdateien (keine Bibliotheksabhängigkeit). Sie
ersetzen Sie den erstgenannten`rustdesk-server-*`Pakete.

**Aus den signierten Repositories**(Updates mit dem System):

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

**Oder aus den Dateien einer Veröffentlichung:**

```bash
sudo apt install ./sctgdesk-server-hbbs_*_amd64.deb ./sctgdesk-server-hbbr_*_amd64.deb ./sctgdesk-server-utils_*_amd64.deb
# or: sudo dnf install ./sctgdesk-server-*.rpm
```

Eine erste Installation in einem leeren Datenverzeichnis startet beide Dienste mit einem zufälligen Schlüsselpaar; Optionen gehen in`/etc/default/sctgdesk-hbbs`und`-hbbr`(siehe[Der Bereitstellungsleitfaden](docs/deployment.md), was auch die
Migration aus dem ehemaligen`rustdesk-server-*`Pakete:**Lösche sie nicht**). Ein Upgrade startet die Dienste neu
die laufen. Daten sind drin`/var/lib/rustdesk-server`, anmeldet sich`/var/log/rustdesk-server`; Die Einheiten laufen als Root.

Die Repositories und die Signierschlüssel sind beschrieben in[Paket-Repositories](docs/repositories.md).

### OpenWrt

Für OpenWrt 25.12 und höher (`apk`), auf x86\_64, ARM (aarch64, armv7) und MIPS (`mips_24kc`Für ath79,`mipsel_24kc`für
RAMIPS)-Router:

```sh
wget -O /etc/apk/keys/sctgdesk.rsa.pub https://sctg-development.github.io/sctgdesk-server/apk/sctgdesk.rsa.pub
. /etc/openwrt_release        # DISTRIB_ARCH: the architecture of the packages of your router, for example mips_24kc
echo "https://sctg-development.github.io/sctgdesk-server/apk/$DISTRIB_ARCH/APKINDEX.tar.gz" > /etc/apk/repositories.d/sctgdesk.list
apk update && apk add sctgdesk-server-hbbs sctgdesk-server-hbbr
```

Jedes Programm ist ein`procd`Service, konfiguriert mit UCI (`/etc/config/sctgdesk-hbbs`).`hbbs`ist etwa 13 MB auf MIPS (gebaut)
für die Größe) und 33 MB auf den anderen Architekturen: sofern der Flash keinen Platz hat, legen Sie ihn und seine Daten auf eine USB-Festplatte oder eine
Extroot;`hbbr`ist 3 MB. Die`mips_24kc`Build wurde auf zwei echten ATH79-Routern getestet (QCA9558 und QCA956X); der andere
Architekturen wurden ausschließlich unter QEMU oder auf anderer Hardware ausgetragen. Ältere OpenWrt-Versionen und andere
Architekturen können die statischen Binärdateien einer Version verwenden. Details:[Paket-Repositories](docs/repositories.md).

### Binärdateien (Linux, Windows, macOS)

Die[Veröffentlichungen](https://github.com/sctg-development/sctgdesk-server/releases)Die Seite verfügt außerdem über ZIP-Archive mit`hbbs`,`hbbr`und`rustdesk-utils`für Windows (amd64, arm64) und macOS (Intel, Apple Silicon), mit`SHA256SUMS-*`Dateien. 
Entpacken Sie sie und führen Sie sie dann aus dem Verzeichnis aus, in dem sich die Daten befinden sollten (siehe[Erster Lauf](#first-run)).

On**Windows**Sie können installiert werden mit`winget install SCTG.SCTGDeskServer --scope machine`und als Dienste betrieben werden
(`hbbs.exe --windows-service`, erstellt mit`sc.exe`): siehe[Unter Windows](docs/windows.md).

Die Windows-ausführbaren Dateien werden kostenlos von[SignPath.io](https://signpath.io)mit einem Zertifikat von
Die[SignPath-Stiftung](https://signpath.org). Siehe[Code-Zeichen](#code-signing).

### Docker

Bilder werden veröffentlicht am[Docker-Hub](https://hub.docker.com/r/sctg/sctgdesk-server/)als`sctg/sctgdesk-server`. 
Speichern als`docker-compose.yml`, als Ersatz`sctgdesk.example.com`Mit der Adresse Ihres Servers:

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

Für SELinux fügen Sie hinzu`:z`auf das Volumen oder Verwenden`--security-opt label=disable`. Ohne`--net=host`Direkte Peer-to-Peer
Verbindungen funktionieren nicht (alles läuft durch das Relais). Ein Helmdiagramm ist in`deploy/helm`(zu refaktorisieren) und
ein Beispielmanifest in`kubernetes/`.

### Ports

| Port | Protokoll | Verwendet von | Zweck |
|---|---|---|---|
| 21114 | TCP |`hbbs`| REST API, Webkonsole, API-Dokumentation (`--api-port`) |
| 21115 | TCP |`hbbs`| NAT-Typtest |
| 21116 | TCP +**UDP**|`hbbs`| ID / Rendezvous |
| 21117 | TCP |`hbbr`| Relay |
| 21118 | TCP |`hbbs`| WebSocket (Webclient) |
| 21119 | TCP |`hbbr`| WebSocket (Webclient) |

Öffnen Sie sie in Ihrer Firewall. Die API- und WebSocket-Ports sollten hinter einem TLS-Reverse-Proxy im Internet liegen: siehe
Die[Bereitstellungsleitfaden](docs/deployment.md).

## Erster Lauf

`hbbs`und`hbbr`Bewahren Sie ihre Daten (Schlüsselpaar, SQLite-Datenbank) in der**Aktuelles Verzeichnis**.

```bash
mkdir -p /var/lib/sctgdesk && cd /var/lib/sctgdesk
hbbr &
hbbs -r relay.example.com &
```

Beim ersten Start`hbbs`erstellt`id_ed25519`(geheim) und`id_ed25519.pub`(die**Öffentlicher Schlüssel**, die du gibst
Ihre Kunden). Um selbst ein Schlüsselpaar zu erstellen oder eines zu überprüfen:

```bash
rustdesk-utils genkeypair
rustdesk-utils validatekeypair <public key> <secret key>
```

Um Clients abzulehnen, die den Schlüssel nicht haben, starten Sie beide Server mit`-k <key>`(oder`KEY=<key>`). Überprüfen Sie, dass ein
Der Server antwortet auf allen seinen Ports mit`rustdesk-utils doctor <server>`.

**Standard-Admin.**Die Webkonsole ist bei`http://<server>:21114/`und die API-Dokumentation unter`http://<server>:21114/api/doc/`. Eine neue Datenbank hat den Benutzer`admin`mit dem Passwort`Hello,world!`, was ist
Öffentlichkeit:**Ändern Sie es beim ersten Login**.

## Konfiguration

`hbbs`und`hbbr`Optionen auf der Befehlszeile wählen (`hbbs --help`) und aus Umweltvariablen, oder einem`.env`Akte.

| Variable | Binärsystem | Beschreibung |
| --- | --- | --- |
| ALWAYS_USE_RELAY | HBBS | wenn auf eingestellt**"Y"**Direkte Peer-Verbindung wird nicht erlaubt |
| DB_URL | hbbs | Pfad der SQLite-Datenbank (Standard`./db_v2.sqlite3`) |
| LOGGED_IN_ONLY | HBBS | wenn auf eingestellt**"Y"**nur angemeldete Benutzer können einen Peer steuern (wie auch`--logged-in-only`) |
| ONLINE_LOGGED_IN_ONLY | hbbs | wenn auf gesetzt**"Y"**Nur die Adressen angemeldeter Benutzer werden mitgeteilt, welche Geräte online sind (wie auch`--online-logged-in-only`); standardmäßig ausgeschaltet, siehe[Der Bereitstellungsleitfaden](docs/deployment.md#only-logged-in-users-see-who-is-online)|
| ALLOW_REMOTE_BACKUP | HBBS | wenn eingestellt auf**"Y"**, ein Administrator kann ein Backup herunterladen (Datenbank, Schlüsselpaar, Konfiguration) mit`GET /api/backup`oder von der Konsole aus (gleich wie`--allow-remote-backup`); standardmäßig ausgeschaltet, siehe[Der Bereitstellungsleitfaden](docs/deployment.md#download-a-backup)|
| RELAY_APPROVAL | hbbs, hbbr | wenn auf eingestellt**"Y"**bei beiden,`hbbr`Gibt nur die Sitzungen weiter, die`hbbs`weitergeleitet (gleich wie`--relay-approval`); standardmäßig ausgeschaltet, siehe[Der Bereitstellungsleitfaden](docs/deployment.md#relay-only-the-sessions-of-hbbs)|
| REQUIRE_KX_V1 | hbbs | wenn auf eingestellt**"Y"**lehnt Clients ab, die den alten (Version 0) TCP-Schlüsselaustausch verwenden (wie`--require-kx-v1`) |
| DOWNGRADE_START_CHECK | HBBR | Verzögerung (in Sekunden) vor Downgrade-Überprüfung |
| DOWNGRADE_THRESHOLD | HBBR | Schwellenwert für eine Downgrade-Überprüfung (Bit/ms) |
| SCHLÜSSEL | hbbs/hbbr | wenn gesetzt, erzwingen Sie die Verwendung eines bestimmten Schlüssels, wenn auf gesetzt ist**"\_"**Die Verwendung beliebiger Taste erzwingen |
| LIMIT_SPEED | hbbr | Geschwindigkeitsbegrenzung (in Mb/s) |
| OAUTH2\_CONFIG_FILE | hbbs | Pfad der OAuth2 / OpenID Connect Providerdatei (`oauth2.toml`) |
| OAUTH2\_CREATE_USER | HBBS | wenn auf eingestellt**"1"**Einen Benutzer beim ersten Login mit einem Anbieter erstellen |
| PORT | HBBS/HBBR | Hörport (21116 für HBBS - 21117 für HBBR) |
| HEALTH_PORT | hbbr | Wenn aktiviert, antwortet HBBR`GET /livez`und`GET /readyz`(HTTP) auf diesem Port; standardmäßig deaktiviert |
| RELAY | HBBS | IP-Adresse/DNS-Name der Maschinen, die HBBR ausführen (durch Komma getrennt) |
| LOG_FORMAT | HBBS, HBB |**"json"**: ein JSON-Objekt pro Logzeile (`time`,`level`,`target`,`file`,`line`,`msg`); Standard: Text |
| RUST_LOG | alle | Debug-Level festlegen (Fehler|Warnung|Info|Debug|Trace) |
| ROCKET_SECRET_KEY | hbbs | Schlüssel, der die Cookies des API-Servers signiert (base64, 64 Bytes). Standard: beim ersten Start generiert in`secret_key.txt`neben der Datenbank |
| TRUSTED_PROXIES | HBBS, HBBR | Adressen oder Netzwerke (durch Komma getrennt) der Reverse Proxies, deren Reverse Proxies`X-Real-IP`und`X-Forwarded-For`werden auf den WebSocket-Ports angenommen; Standard: keine, siehe[Der Bereitstellungsleitfaden](docs/deployment.md#the-address-of-the-clients-behind-a-proxy)|
| S3CONFIG_FILE | hbbs | Pfad der Software-Update-Datei (`s3config.toml`) |
| SINGLE_BANDWIDTH | hbbr | maximale Bandbreite für eine einzelne Verbindung (in Mb/s) |
| TOTAL_BANDWIDTH | HBBR | maximale Gesamtbandbreite (in Mb/s) |

### Nur angemeldete Benutzer können die Kontrolle übernehmen

`--logged-in-only`(oder`LOGGED_IN_ONLY=Y`) macht`hbbs`fragen Sie den API-Server, ob das Token des Clients ein Live ist
Sitzung, bevor es zwei Peers verbindet. Jeder kann sein Gerät weiterhin registrieren, aber niemand kann ein Gerät steuern
ohne sich anzumelden. Ein Client, der nicht eingeloggt ist, sieht "Die Verbindung ist nicht erlaubt. Sie haben sich nicht angemeldet."; eins
deren Sitzung beendet ist: "Ihre Sitzung ist abgelaufen."

### Melden Sie sich bei GitHub, Dex oder einem anderen OAuth2-Anbieter an

Kopiert`oauth2.toml`und füllen die von Ihnen verwendeten Anbieter aus (jeder benötigt einen Antrag, der beim Anbieter registriert ist, dessen Anbieter
Callback ist Ihr API-Server). Die Anbietertypen, die sich anmelden können, sind`Github`,`Dex`und das generische`Oauth2`(any
Standard OAuth2 / OpenID Connect Provider: Sie geben dessen Adressen an). Die Webkonsole prüft eine Datei mit der realen
Anbieter, bevor du es speicherst. Dann stell es ein`OAUTH2_CONFIG_FILE=oauth2.toml`, und`OAUTH2_CREATE_USER=1`um die
Benutzer beim ersten Login. Siehe die[Bereitstellungsleitfaden](docs/deployment.md#login-with-openid-connect-and-oauth2).

> **Änderung nach 1.1.16-sctg.14 brechen:**Providerkonten werden nun per verifizierter E-Mail mit Konsolenkonten verknüpft
> Adresse statt Namen.[Überprüfen Sie Ihre Konten vor dem Upgrade](docs/deployment.md#upgrading-from-1116-sctg14-or-earlier-breaking-change).

### Updates des Clients

Die Clients können auf Ihrem API-Server nach neuen Versionen suchen statt auf GitHub: Das antwortet`POST /api/software/version/latest`(die Überprüfung der aktuellen RustDesk-Kunden) und`GET /api/software/releases/latest`. 
Die neueste Version und die Download-Links werden aus`s3config.toml`(S3-kompatibler Speicher), siehe[die REST API](docs/api.md#software-update-endpoints).

## Kunden

*   **Offizielle RustDesk-Kunden**Arbeiten Sie mit diesem Server: Geben Sie ihnen Ihren Server und Ihren öffentlichen Schlüssel.
*   **Der SCTGDesk-Client**ist Upstream-RustDesk plus unser Overlay (Name, Icons, Standardserver und Schlüssel). Du baust es selbst
    Für Ihre eigenen Server siehe[Benutzerdefinierte Builds](docs/custom-builds.md#the-client). Die**Webclient**ist gebaut aus
    Das gleiche Overlay.

## SCTGDesk unterstützen

SCTGDesk ist kostenlos und bleibt kostenlos. Es wird außerdem von einem sehr kleinen Team in seiner Freizeit gepflegt und ist einfach zu
Vergiss, dass jemand hinter einem`docker pull`.

**Was die Arbeit tatsächlich ist.**Folge jeder Upstream-RustDesk-Version und halten den Server kompatibel mit
offizielle Clients; den verschlüsselten TCP/WebSocket-Schlüsselaustausch und den Webclient, den Upstream nicht bereitstellt; 
Pakete für fünf Plattformen zu erstellen, zu signieren und zu testen (einschließlich MIPS-Routern, was echte Hardware bedeutet); 
Veröffentlichung der APT-, DNF- und APK-Repositories; Problemlösungen beantworten; sowie Sicherheitsfixe.

**Wenn SCTGDesk Ihnen Zeit spart oder etwas betreibt, von dem Ihr Unternehmen abhängt, sollten Sie es bitte unterstützen:**

*   **Unternehmen und Teams**: Wenn Sie SCTGDesk für Ihr Personal, Ihre Kunden oder Ihre Produkte betreiben, ist Sponsoring das
    der direkteste Weg, um sicherzustellen, dass das Projekt in zwei Jahren weiterhin instand gehalten wird. Es ermöglicht uns auch, die Prioritäten zu setzen
    Funktionen und Verbesserungen, die Sie anfordern.
*   **Einzelpersonen und Heimlabore**: selbst ein kleiner monatlicher Betrag sagt uns, dass die Arbeit es wert ist, fortgesetzt zu werden.

<!-- Adjust to match the tiers configured on https://github.com/sponsors/sctg-development -->

| | Was du bekommst |
|---|---|
|**Jeder Betrag**| Unser Dank und Ihr Name (wenn Sie wünschen) in[SPONSORS.md](SPONSORS.md)|
|**Unterstützer**| Dein Name oder Logo in diesem README |
|**Geschäft**| Logo und Link in diesem README und auf der Dokumentationsseite sowie vorrangige Aufmerksamkeit für Ihre Probleme |

**[Werde Sponsor auf GitHub](https://github.com/sponsors/sctg-development)**

**Kein Geld? Du kannst immer noch helfen.**

*   Star das Repository: So finden andere Leute das Projekt.
*   Erzählen Sie uns, wie Sie es in[Diskussionen](https://github.com/sctg-development/sctgdesk-server/discussions)oder[ADOPTERS.md](ADOPTERS.md)(Firmennamen sind optional).
*   Melde einen Fehler in den Protokollen, teste eine Pre-Release, verbessere die Dokumentation oder eine Übersetzung.
*   Pack SCTGDesk für eine Distribution, die wir noch nicht abdecken.

### Sponsoren

<!-- Add sponsors here, with their agreement. -->

Vielen Dank an alle, die das Projekt unterstützen, und insbesondere an[@KardelSniper](https://github.com/KardelSniper), unser erster Sponsor.

## Bau es selbst

Du brauchst eine Rust-Toolchain und für die Webkonsole Node.js 20.

```bash
git clone --recurse-submodules https://github.com/sctg-development/sctgdesk-server
cd sctgdesk-server
export DATABASE_URL=sqlite://$(pwd)/db_v2.sqlite3     # the sqlx macros check queries at compile time
cargo build --release --locked                         # hbbs, hbbr, rustdesk-utils in target/release
```

Set`SCTGDESK_SKIP_WEB_BUILD=1`ohne Node.js zu bauen (die Konsole dient dann als Platzhalter). Die[Entwicklerhandbuch](https://sctg-development.github.io/sctgdesk-server/)umfasst Aufbau, Test, benutzerdefinierte Server und
Client-Builds, Packaging, Releases und Synchronisierung mit Upstream.

## Screenshots

### Webkonsole

<img width="1085" alt="login" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/fe72a374-8a98-4606-8632-3d919f9317c9">

<img width="1285" alt="dashboard" src="https://github.com/sctg-development/sctgdesk-api-server/assets/165936401/0bb148d6-8723-491f-88c5-b98331d64f61">

<img width="1085" alt="devices" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/6ae55861-f65c-4950-a068-f22eef3ad81a">

<img width="1084" alt="users" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/8d225841-43f5-44f4-8d41-5b6ca3324096">

<img width="1087" alt="groups" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/d84ce3d3-1d19-4765-883f-001f313a4a1e">

<img width="1089" alt="address books" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/db13010b-077a-4e14-943b-9d8de3266f82">

<img width="730" alt="rules" src="https://github.com/sctg-development/sctgdesk-api-server/assets/165936401/3a990deb-d8bb-4725-a47d-435ec3667fee">

<img width="621" alt="add rules" src="https://github.com/sctg-development/sctgdesk-api-server/assets/165936401/355f3903-2b54-4b08-abd0-e33c84a260ed">

<img width="2880" height="3120" alt="image" src="https://github.com/user-attachments/assets/664c8872-f007-467d-ae23-149f7e566091" />

### API-Dokumentation

<img width="1502" alt="apidoc" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/88fe7910-fe62-43e5-a16c-70dc1201e040">

### Im Client

<img width="913" alt="client 1" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/1b253577-dce2-4163-9a49-ba4b3da37812">

<img width="923" alt="client 2" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/c49b3aba-b13f-4b15-a69c-d492a90e774a">

<img width="927" alt="client 3" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/f447f5fa-bc77-4bc6-858a-c6cadf9b7f6c">

## Sicherheit

*   Der eingebettete API-Server ist nicht vor Missbrauch geschützt: Stellen Sie einen TLS-Reverse-Proxy (HAProxy, NGINX, Caddy...) vor
    davon und von den WebSocket-Ports. Ein HAProxy-Beispiel findet sich in der[Bereitstellungsleitfaden](docs/deployment.md#tls-reverse-proxy).
*   Standard-Admin-Passwort ändern, behalten`id_ed25519`Geheim und sichern: Ändern führt dazu, dass jeder Client ihn ablehnt
    Deinen Server.
*   Melden Sie Schwachstellen wie beschrieben in[SECURITY.md](SECURITY.md).

## Code-Zeichen

Die freie Code-Signierung für die Windows-ausführbaren Dateien der Versionen wird bereitgestellt von[SignPath.io](https://signpath.io), mit einem
Zertifikat von der[SignPath-Stiftung](https://signpath.org). Vielen Dank an SignPath für die Unterstützung von Open Source
Projekte mit diesem Dienst: Ein signiertes Programm zeigt seinen Publisher an und ermöglicht Windows (SmartScreen) und Antivirensoftware
Überprüfe, ob es nach dem Bau nicht modifiziert wurde.

*   Die Dateien werden von der Quelle dieses Repositorys durch die GitHub-Aktionen-Workflows erstellt (`.github/workflows/`), dann
    aus demselben Durchlauf an SignPath gesendet: SignPath überprüft, ob sie aus diesem Repository stammen.
*   Die macOS-Programme werden mit der Apple Developer ID der Maintainer unterschrieben und notariell beglaubigt.
*   Überprüfen Sie die mit jeder Version veröffentlichten SHA-256-Summen, bevor Sie eine heruntergeladene Binärdatei ausführen.

## Lizenz und Quellcode

SCTGDesk wird unter der[GNU Affero General Public Lizenz v3](LICENSE). Der Quellcode jeder Veröffentlichung
ist in diesem Repository, unter dem Tag dieser Version. Wenn Sie diese Software ändern und anderen Menschen erlauben, sie über einen
Network, Abschnitt 13 der Lizenz verlangt, dass Sie ihnen den entsprechenden Quellcode Ihrer modifizierten Version bereitstellen.

## Beitrag

[Entwicklerhandbuch](https://sctg-development.github.io/sctgdesk-server/)·[CONTRIBUTING.md](CONTRIBUTING.md)·[CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)·[SECURITY.md](SECURITY.md). Für allgemeine Fragen zum Self-Hosting, die[RustDesk-Dokumentation](https://rustdesk.com/docs/en/self-host/)gilt ebenfalls.

Wenn dir dieses Werk gefällt, gib ihm einen Stern oder[Sponsoring](https://github.com/sponsors/sctg-development).
