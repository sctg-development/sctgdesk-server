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

**Un serveur de bureau à distance entièrement auto-hébergé : le serveur RustDesk, plus l’API REST, la console web, le client web et
packages pour Linux, OpenWrt, Windows et macOS que l’open source en amont ne fournit pas.**

SCTGDesk est un serveur de bureau distant auto-hébergé, avec ses propres clients, dérivé de[RustDesk](https://github.com/rustdesk/rustdesk). C’est un logiciel libre au sens de la**AGPL-3.0**.

> **SCTGDesk est un projet indépendant. Il n’est ni affilié, ni approuvé ni sponsorisé par le projet RustDesk
> ou Purslane Ltd.**« RustDesk » est le nom de ce projet ; il est utilisé ici uniquement pour indiquer ce logiciel
> dérivé de et compatible avec .

Ce référentiel représente l’ensemble du projet : le serveur, le serveur API, la console web et la superposition client. Il remplace
Les anciens dépôts`sctgdesk-api-server`et`sctgdesk`, qui sont archivés.

> **Utiliser SCTGDesk ? Dis-nous.**L’image a été consultée plus de 100 000 fois, mais nous entendons très peu d’entre vous. 
> Une étoile, une ligne dans[Discussions](https://github.com/sctg-development/sctgdesk-server/discussions)ou une entrée dans[ADOPTERS.md](ADOPTERS.md)prend une minute et nous dit que le travail est utile. 
> Si votre équipe en dépend, veuillez lire[Support SCTGDesk](#support-sctgdesk).

## Ce que vous obtenez

*   Le serveur RustDesk :`hbbs`(Serveur ID et rendez-vous) et`hbbr`(relais), plus`rustdesk-utils`(paires de clés, 
    Vérification de connectivité). Compatible avec les clients officiels RustDesk.
*   Le côté serveur du**connexion TCP et WebSocket chiffrée**(échanges de clés versions 0 et 1), que le
    le serveur en amont open source ne s’implémente pas. C’est ce qui fait que le**client web**Travail.
*   A**REST API**intégré dans`hbbs`, compatible avec les clients : login (mot de passe, OpenID Connect / OAuth2 : 
    GitHub, Dex ou tout fournisseur OAuth2 standard), des sessions qui survivent à un redémarrage, des carnets d’adresses personnels et partagés (par utilisateur et
    par groupe, lecture seule / lecture-écriture / admin), utilisateurs et groupes, points de terminaison pour mise à jour logicielle.
*   A**console web**pour gérer tout cela, et la documentation interactive de l’API.
*   A**Historique des connexions**avec une note sur chaque connexion (ce qui a été fait), consultable et exportable en CSV, remplie par les clients RustDesk.
*   Une option pour refuser un contrôle non authentifié (`--logged-in-only`).
*   A**Client**(`client/`): RustDesk en amont plus une petite superposition, marquée au moment de la compilation avec votre nom, vos serveurs et
    clé ; et un**client web**.

## Un seul serveur, chaque plateforme

Le même serveur fonctionne sur une machine de centre de données, un serveur Windows, un Mac, un Raspberry Pi ou un routeur, depuis le même
Sortie, avec les formats que chaque plateforme attend :

| Plateforme | Architectures | Comment l’obtenir |
|---|---|---|
|**Linux**| AMD64, ARM64, ARMv7 (ARMHF) |`deb`et`rpm`colis :**Dépôts APT et DNF signés**, binaires statiques, image Docker (amd64, arm64) |
|**OpenWrt**25.12+ | x86\_64, aarch64, armv7,**MIPS big endian**(ath79) et**MIPS little endian**(ramips) |**signé`apk`dépôt**, avec un`procd`service et configuration UCI |
|**Windows**| AMD64, ARM64 | ZIP,**Winget**, et**Services Windows natifs**(`sc.exe`) |
|**macOS**| Intel, Apple Silicon | zip |

Chaque binaire Linux et OpenWrt est**statique**(MUSL) : Pas de bibliothèque à installer, même fichier sur n’importe quelle distribution.

La compatibilité passe avant tout : le serveur doit continuer à fonctionner avec les clients officiels de RustDesk, et nos changements en amont
Les fichiers sont maintenus petits afin que les nouvelles versions en amont puissent être fusionnées.

## Installer

Choisis-en un. Quoi que tu choisisses, tu as besoin d’un**paire de clés**et les ports en dessous.

### Paquets Linux (deb, rpm) et dépôts de paquets

Chaque sortie a`sctgdesk-server-hbbs`,`sctgdesk-server-hbbr`et`sctgdesk-server-utils`pour**AMD64**,**arm64**et**Armv7**(ARM 32 bits,`armhf`), comme`.deb`et`.rpm`, construit à partir de binaires musl statiques (sans dépendance de bibliothèque). Ils
remplacez le premier`rustdesk-server-*`colis de paquets.

**À partir des référentiels signés**(mises à jour avec le système) :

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

**Ou à partir des fichiers d’une version :**

```bash
sudo apt install ./sctgdesk-server-hbbs_*_amd64.deb ./sctgdesk-server-hbbr_*_amd64.deb ./sctgdesk-server-utils_*_amd64.deb
# or: sudo dnf install ./sctgdesk-server-*.rpm
```

Une première installation sur un répertoire de données vide démarre les deux services avec une paire de clés aléatoire ; les options entrent`/etc/default/sctgdesk-hbbs`et`-hbbr`(voir[le guide de déploiement](docs/deployment.md), ce qui explique également le
migration depuis les anciens`rustdesk-server-*`Emballages :**ne les purgez pas**). Une mise à niveau redémarre les services
qui étaient en cours. Les données sont dans`/var/lib/rustdesk-server`, se connecte`/var/log/rustdesk-server`; Les unités fonctionnent comme racine.

Les référentiels et les clés de signature sont décrits dans[Dépôts de paquets](docs/repositories.md).

### OpenWrt

Pour OpenWrt 25.12 et ultérieurs (`apk`), sur x86\_64, ARM (aarch64, armv7) et MIPS (`mips_24kc`pour ath79,`mipsel_24kc`pour
RAMIPS) :

```sh
wget -O /etc/apk/keys/sctgdesk.rsa.pub https://sctg-development.github.io/sctgdesk-server/apk/sctgdesk.rsa.pub
. /etc/openwrt_release        # DISTRIB_ARCH: the architecture of the packages of your router, for example mips_24kc
echo "https://sctg-development.github.io/sctgdesk-server/apk/$DISTRIB_ARCH/APKINDEX.tar.gz" > /etc/apk/repositories.d/sctgdesk.list
apk update && apk add sctgdesk-server-hbbs sctgdesk-server-hbbr
```

Chaque programme est un`procd`service configuré avec UCI (`/etc/config/sctgdesk-hbbs`).`hbbs`est d’environ 13 Mo sur MIPS (construit
pour la taille) et 33 Mo sur les autres architectures : sauf si la flash a de la place, placez-la, ainsi que ses données, sur une disquette USB ou sur un
extroot ;`hbbr`est de 3 Mo. Le`mips_24kc`La compilation a été testée sur deux véritables routeurs ath79 (QCA9558 et QCA956X) ; l’autre
les architectures étaient exécutées sous QEMU ou uniquement sur d’autres matériels. Anciennes versions OpenWrt et autres
Les architectures peuvent utiliser les binaires statiques d’une version. Détails :[Dépôts de paquets](docs/repositories.md).

### Binaires (Linux, Windows, macOS)

Le[Sorties](https://github.com/sctg-development/sctgdesk-server/releases)page possède également des archives postales avec`hbbs`,`hbbr`et`rustdesk-utils`pour Windows (amd64, arm64) et macOS (Intel, Apple Silicon), avec`SHA256SUMS-*`dossiers. 
Décompressez-les, puis exécutez-les depuis le répertoire où les données devraient résider (voir[Première partie](#first-run)).

On**Windows**ils peuvent être installés avec`winget install SCTG.SCTGDeskServer --scope machine`et fonctionnent en tant que services
(`hbbs.exe --windows-service`, créé avec`sc.exe`): voir[Sur Windows](docs/windows.md).

Les exécutables Windows sont signés en code, gratuitement, par[SignPath.io](https://signpath.io)avec un certificat de
le[Fondation SignPath](https://signpath.org). Voir[Signature de code](#code-signing).

### Docker

Les images sont publiées sur[Docker hub](https://hub.docker.com/r/sctg/sctgdesk-server/)comme`sctg/sctgdesk-server`. 
Enregistrer sous`docker-compose.yml`, remplaçant`sctgdesk.example.com`avec l’adresse de votre serveur :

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

Pour SELinux, ajoutez`:z`au volume, ou à l’utilisation`--security-opt label=disable`. Sans`--net=host`Pair à pair direct
Les connexions ne peuvent pas fonctionner (tout passe par le relais). Un graphique de Helm est en`deploy/helm`(à refactoriser) et
Un exemple de manifeste dans`kubernetes/`.

### Ports

| Port | Protocole | Utilisé par | Objet |
|---|---|---|---|
| 21114 | TCP |`hbbs`| API REST, console web, documentation API (`--api-port`) |
| 21115 | TCP |`hbbs`| Test de type NAT |
| 21116 | TCP +**UDP**|`hbbs`| ID / rendez-vous |
| 21117 | TCP |`hbbr`| relais |
| 21118 | TCP |`hbbs`| WebSocket (client web) |
| 21119 | TCP |`hbbr`| WebSocket (client web) |

Ouvrez-les sur votre pare-feu. Les ports API et WebSocket doivent être derrière un proxy inverse TLS sur Internet : voir
le[Guide de déploiement](docs/deployment.md).

## Première partie

`hbbs`et`hbbr`conservez leurs données (paire de clés, base de données SQLite) dans le**Annuaire actuel**.

```bash
mkdir -p /var/lib/sctgdesk && cd /var/lib/sctgdesk
hbbr &
hbbs -r relay.example.com &
```

Au premier départ`hbbs`crée`id_ed25519`(secret) et`id_ed25519.pub`(le**clé publique**, que tu donnes à
vos clients). Pour fabriquer vous-même une paire de clés, ou pour en vérifier une :

```bash
rustdesk-utils genkeypair
rustdesk-utils validatekeypair <public key> <secret key>
```

Pour refuser les clients qui n’ont pas la clé, démarrez les deux serveurs avec`-k <key>`(ou`KEY=<key>`). Vérifiez qu’un
le serveur répond sur tous ses ports avec`rustdesk-utils doctor <server>`.

**Administrateur par défaut.**La console web est à`http://<server>:21114/`et la documentation de l’API à`http://<server>:21114/api/doc/`. Une nouvelle base de données a l’utilisateur`admin`avec le mot de passe`Hello,world!`, c’est-à-dire
Public :**Modifiez-le dès la première connexion**.

## Configuration

`hbbs`et`hbbr`prendre les options en ligne de commande (`hbbs --help`) et à partir de variables d’environnement, ou d’un`.env`dossier.

| variable | binaire | description |
| --- | --- | --- |
| ALWAYS_USE_RELAY | hbbs | si réglé sur**« Y »**interdit la connexion directe entre les pairs |
| DB_URL | hbbs | chemin de la base de données SQLite (par défaut`./db_v2.sqlite3`) |
| LOGGED_IN_ONLY | hbbs | si réglé sur**« Y »**seuls les utilisateurs connectés peuvent contrôler un pair (identique à`--logged-in-only`) |
| ONLINE_LOGGED_IN_ONLY | hbbs | si réglé sur**« Y »**seules les adresses des utilisateurs connectés sont informées de quels appareils sont en ligne (identique à`--online-logged-in-only`); désactivé par défaut, voir[le guide de déploiement](docs/deployment.md#only-logged-in-users-see-who-is-online)|
| ALLOW_REMOTE_BACKUP | hbbs | si réglé sur**« Y »**, un administrateur peut télécharger une sauvegarde (base de données, paire de clés, configuration) avec`GET /api/backup`ou depuis la console (identique à`--allow-remote-backup`); désactivé par défaut, voir[le guide de déploiement](docs/deployment.md#download-a-backup)|
| RELAY_APPROVAL | hbbs, hbbr | si réglé sur**« Y »**sur les deux,`hbbr`ne relaie que les sessions qui`hbbs`transféré (identique à`--relay-approval`); désactivé par défaut, voir[le guide de déploiement](docs/deployment.md#relay-only-the-sessions-of-hbbs)|
| REQUIRE_KX_V1 | hbbs | si défini sur**« Y »**refuse les clients utilisant l’ancien échange de clés TCP (version 0) (identique à`--require-kx-v1`) |
| DOWNGRADE_START_CHECK | hbbr | Vérification du délai (en secondes) avant la rétrogradation |
| DOWNGRADE_THRESHOLD | hbbr | seuil de contrôle de rétrogradation (bit/ms) |
| CLÉ | hbbs/hbbr | si c’est réglé, forcez l’utilisation d’une clé spécifique, si c’est réglé à**"\_"**forcer l’utilisation de n’importe quelle clé |
| LIMIT_SPEED | hbbr | limite de vitesse (en Mb/s) |
| OAUTH2\_CONFIG_FILE | hbbs | chemin du fichier des fournisseurs OAuth2 / OpenID Connect (`oauth2.toml`) |
| OAUTH2\_CREATE_USER | hbbs | si réglé sur**"1"**créer un utilisateur dès la première connexion avec un fournisseur |
| PORT | HBBS/HBBR | port d’écoute (21116 pour HBBS - 21117 pour HBBR) |
| HEALTH_PORT | hbbr | si c’est réglé, hbbr répond`GET /livez`et`GET /readyz`(HTTP) sur ce port ; désactivé par défaut |
| RELAY | hbbs | Adresse IP/nom DNS des machines exécutant hbbr (séparé par une virgule) |
| LOG_FORMAT | HBBS, HBBR |**« JSON »**: un objet JSON par ligne logarithme (`time`,`level`,`target`,`file`,`line`,`msg`); par défaut : texte |
| RUST_LOG | tous | définir le niveau de débogage (error|warn|info|debug|trace) |
| ROCKET_SECRET_KEY | hbbs | clé qui signe les cookies du serveur API (base64, 64 octets). Par défaut : généré au premier démarrage dans`secret_key.txt`à côté de la base de données |
| TRUSTED_PROXIES | hbbs, hbbr | adresses ou réseaux (séparés par une virgule) des proxies inverses dont`X-Real-IP`et`X-Forwarded-For`sont supposés sur les ports WebSocket ; par défaut : aucun, voir[le guide de déploiement](docs/deployment.md#the-address-of-the-clients-behind-a-proxy)|
| S3CONFIG_FILE | hbbs | chemin du fichier de mise à jour logicielle (`s3config.toml`) |
| SINGLE_BANDWIDTH | hbbr | bande passante maximale pour une seule connexion (en Mb/s) |
| TOTAL_BANDWIDTH | hbbr | bande passante totale maximale (en Mb/s) |

### Seuls les utilisateurs connectés peuvent contrôler

`--logged-in-only`(ou`LOGGED_IN_ONLY=Y`) marque`hbbs`demandez au serveur d’API si le jeton du client est un token live
Avant de connecter deux pairs. N’importe qui peut toujours enregistrer son appareil, mais personne ne peut contrôler un appareil
sans se connecter. Un client qui n’est pas connecté voit « La connexion n’est pas autorisée. Vous ne vous êtes pas connecté. » ; un
dont la session s’est terminée signifie « Votre session a expiré. »

### Connectez-vous avec GitHub, Dex ou un autre fournisseur OAuth2

Copié`oauth2.toml`et remplissez les fournisseurs que vous utilisez (chacun nécessite une application enregistrée auprès du fournisseur, dont
le callback est votre serveur API). Les types de fournisseurs pouvant se connecter sont`Github`,`Dex`et le générique`Oauth2`(n’importe quel
fournisseur standard OAuth2 / OpenID Connect : vous en donnez les adresses). La console web vérifie un fichier par rapport au réel
Fournisseur avant de le sauvegarder. Puis définissez`OAUTH2_CONFIG_FILE=oauth2.toml`, et`OAUTH2_CREATE_USER=1`pour créer le
utilisateur lors de la première connexion. Voir le[Guide de déploiement](docs/deployment.md#login-with-openid-connect-and-oauth2).

> **Changement de dernière minute après 1.1.16-sctg.14 :**les comptes fournisseurs sont désormais liés aux comptes console par e-mail vérifié
> adresse au lieu du nom.[Vérifiez vos comptes avant la mise à niveau](docs/deployment.md#upgrading-from-1116-sctg14-or-earlier-breaking-change).

### Mises à jour du client

Les clients peuvent rechercher de nouvelles versions sur votre serveur API plutôt que sur GitHub : il répond`POST /api/software/version/latest`(la vérification des clients RustDesk actuels) et`GET /api/software/releases/latest`. 
La dernière version et les liens de téléchargement sont consultés à partir de`s3config.toml`(Stockage compatible S3), voir[l’API REST](docs/api.md#software-update-endpoints).

## Clients

*   **Clients officiels de RustDesk**Travaillez avec ce serveur : Donnez-leur votre serveur et votre clé publique.
*   **Le client SCTGDesk**est RustDesk en amont ainsi que notre superposition (nom, icônes, serveurs par défaut et clé). Vous le construisez
    pour vos propres serveurs, voir[Builds personnalisés](docs/custom-builds.md#the-client). Le**client web**est construit à partir de
    La même superposition.

## Support SCTGDesk

SCTGDesk est gratuit et reste gratuit. Il est également entretenu par une très petite équipe, pendant son temps libre, et il est facile de
oubliez que quelqu’un est derrière un`docker pull`.

**Ce qu’est réellement le travail.**Suivre chaque version upstream de RustDesk et maintenir la compatibilité du serveur avec
les clients officiels ; l’échange de clés TCP/WebSocket chiffré et le client web que l’amont ne fournit pas ; 
créer, signer et tester des packages pour cinq plateformes (y compris les routeurs MIPS, ce qui signifie du matériel réel) ; 
la publication des référentiels APT, DNF et APK ; la réponse aux problèmes ; et les correctifs de sécurité.

**Si SCTGDesk vous fait gagner du temps ou gère quelque chose dont votre entreprise dépend, veuillez envisager de le soutenir :**

*   **Entreprises et équipes**: si vous gérez SCTGDesk pour votre personnel, vos clients ou vos produits, le parrainage est le
    la manière la plus directe de s’assurer que le projet soit maintenu dans deux ans. Cela nous permet également de prioriser le
    Fonctionnalités et correctifs que vous demandez.
*   **Individus et laboratoires à domicile**: même une petite somme mensuelle nous indique que le travail mérite d’être poursuivi.

<!-- Adjust to match the tiers configured on https://github.com/sponsors/sctg-development -->

| | Ce que vous obtenez |
|---|---|
|**N’importe quel montant**| Nos remerciements, et votre nom (si vous le souhaitez) en[SPONSORS.md](SPONSORS.md)|
|**Supporter**| Votre nom ou logo dans ce README |
|**Affaires**| Logo et lien dans ce README et sur le site de documentation, et priorité accordée à vos problèmes |

**[Devenez sponsor sur GitHub](https://github.com/sponsors/sctg-development)**

**Pas d’argent ? Tu peux encore aider.**

*   Étoile le dépôt : c’est la façon dont les autres trouvent le projet.
*   Dites-nous comment vous l’utilisez dans[Discussions](https://github.com/sctg-development/sctgdesk-server/discussions)ou[ADOPTERS.md](ADOPTERS.md)(les noms des entreprises sont optionnels).
*   Signalez un bug dans les logs, testez une pré-version, améliorez la documentation ou une traduction.
*   Package SCTGDesk pour une distribution que nous ne couvrons pas encore.

### Sponsors

<!-- Add sponsors here, with their agreement. -->

Merci à tous ceux qui soutiennent le projet, et en particulier à[@KardelSniper](https://github.com/KardelSniper), notre premier sponsor.

## Construisez-le vous-même

Il vous faut une chaîne d’outils Rust et, pour la console web, Node.js 20.

```bash
git clone --recurse-submodules https://github.com/sctg-development/sctgdesk-server
cd sctgdesk-server
export DATABASE_URL=sqlite://$(pwd)/db_v2.sqlite3     # the sqlx macros check queries at compile time
cargo build --release --locked                         # hbbs, hbbr, rustdesk-utils in target/release
```

Ensemble`SCTGDESK_SKIP_WEB_BUILD=1`pour construire sans Node.js (la console devient alors un marque-place). Le[Manuel du développeur](https://sctg-development.github.io/sctgdesk-server/)couvre la création, les tests, les serveurs personnalisés et
Compilation, empaquetage, sorties et synchronisation du client en amont.

## Captures d’écran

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

### Documentation APIe

<img width="1502" alt="apidoc" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/88fe7910-fe62-43e5-a16c-70dc1201e040">

### Dans le client

<img width="913" alt="client 1" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/1b253577-dce2-4163-9a49-ba4b3da37812">

<img width="923" alt="client 2" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/c49b3aba-b13f-4b15-a69c-d492a90e774a">

<img width="927" alt="client 3" src="https://github.com/sctg-development/sctgdesk-server/assets/165936401/f447f5fa-bc77-4bc6-858a-c6cadf9b7f6c">

## Sécurité

*   Le serveur API intégré n’est pas protégé contre les abus : placez un proxy inverse TLS (HAProxy, NGINX, Caddy...) devant
    de celui-ci, et des ports WebSocket. Un exemple HAProxy se trouve dans le[Guide de déploiement](docs/deployment.md#tls-reverse-proxy).
*   Modifier le mot de passe administrateur par défaut, conserver`id_ed25519`Secret et Sauvegarde : Le changer fait rejeter chaque client
    Votre serveur.
*   Signalez les vulnérabilités comme décrit dans[SECURITY.md](SECURITY.md).

## Signature de code

La signature de code gratuite pour les exécutables Windows des versions est fournie par[SignPath.io](https://signpath.io), avec un
certificat de la[Fondation SignPath](https://signpath.org). Merci à SignPath pour son soutien à l’open source
projets avec ce service : un programme signé montre son éditeur et permet à Windows (SmartScreen) ainsi qu’aux logiciels antivirus
Vérifiez qu’il n’a pas été modifié après la compilation.

*   Les fichiers sont construits à partir de la source de ce référentiel par les flux de travail GitHub Actions (`.github/workflows/`), alors
    envoyés à SignPath depuis la même exécution : SignPath vérifie qu’ils proviennent de ce référentiel.
*   Les programmes macOS sont signés et notariés avec l’identifiant développeur Apple des mainteneurs.
*   Vérifiez les sommes SHA-256 publiées à chaque version avant d’exécuter un binaire téléchargé.

## Licence et code source

SCTGDesk est distribué sous le[GNU Affero General Public License v3](LICENSE). Le code source de chaque version
est dans ce référentiel, au tag de cette version. Si vous modifiez ce logiciel et laissez d’autres personnes l’utiliser via un
Réseau, la section 13 de la licence exige que vous leur fournissiez le code source correspondant de votre version modifiée.

## Contribution

[Manuel du développeur](https://sctg-development.github.io/sctgdesk-server/)·[CONTRIBUTING.md](CONTRIBUTING.md)·[CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)·[SECURITY.md](SECURITY.md). Pour les questions générales sur l’auto-hébergement, le[Documentation RustDesk](https://rustdesk.com/docs/en/self-host/)s’applique également.

Si vous aimez ce travail, pensez à lui donner une étoile, ou[le parrainer](https://github.com/sponsors/sctg-development).
