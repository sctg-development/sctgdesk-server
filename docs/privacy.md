# Privacy policy of SCTGDesk Server

This policy covers **SCTGDesk Server**, the self-hosted software published by SCTG Development: `hbbs` (ID and
rendezvous server, API server and web console), `hbbr` (relay server) and `rustdesk-utils`, including the
`SCTG.SCTGDeskServer` winget package.

Last updated: 31 December 2026.

## Who controls the data

SCTGDesk Server runs on machines chosen and administered by you or your organization (the **operator**). The data
described below is stored on the operator's server. SCTG Development does not host that server, does not receive its
data and has no access to it, and the server software sends no telemetry or usage statistics to SCTG Development.

The operator is therefore the controller of the data: it decides who gets an account, how long records are kept and
how access, correction or deletion requests are answered. Users of a server should direct those requests to its
operator.

## Data stored by the server

| Category | Content |
|---|---|
| Accounts | Name, password (stored as a bcrypt hash), e-mail address, phone number and note when provided, role, group, status, creation date, avatar, language, two-factor authentication data when enabled |
| Sign-in through an identity provider | The name and verified e-mail address returned by the provider |
| Sessions | A hash of the session token, the account and the creation date |
| Devices | Device ID, UUID, public key, IP address, host name, operating system user name, operating system, CPU, memory, client version, note, last time online |
| Connection history | Controlled device, controlling device ID and name, account, IP address, connection type, start and end times, note written on the connection |
| Address books and groups | The entries, tags, notes and sharing rules users create. Entries may contain saved connection credentials if the client sends them |
| Logs | Service messages that can include device IDs, IP addresses, public keys and account names |

The data is used only to operate the service: to authenticate users, let devices find and reach each other, apply
access rules, and show the operator what happened.

The relay server `hbbr` forwards session traffic between devices and does not record its content.

## Retention and deletion

- **Sessions** are removed when the user logs out, and end when the account is disabled or deleted. Sessions older
  than 90 days are purged when the server starts.
- **Connection history** is kept **without time limit**. An administrator can delete selected records or the whole
  history from the web console or with `DELETE /api/audit/conn`.
- **Accounts** can be deleted by an administrator, which removes the account and its address books and ends its sessions. Connection
  history records and device records are not removed with it and have to be deleted separately.
- **Devices** can be deleted by an administrator. Their history and address book entries remain, and a device that is
  still running registers again.
- **Logs** of the Windows services rotate at 10 MB and five old files are kept. Elsewhere, retention is set by the
  operator's logging system.
- **Everything** is removed by deleting the database, the logs and the backups in the server's data directory.
  Uninstalling the package may leave these files in place.

## Exports and backups

The operator can export data from the server. When remote backup is explicitly enabled (it is off by default), an
administrator can download the database, the configuration files and the server keys. Exported files are under the
operator's responsibility.

## Connections to third parties

The server or the web console may contact the following services. Each of them receives at least the IP address of
the machine that contacts it, and applies its own privacy policy.

| Service | When |
|---|---|
| GitHub (`github.com`, `api.github.com`) | The web console, in the user's browser, checks for new releases and shows the number of stars; the server looks up the latest RustDesk client version |
| Identity providers (GitHub, Google, GitLab, Dex, etc.) | Only if the operator configures them and a user signs in with one |
| S3-compatible storage | Only if the operator configures it for client downloads |

## Security

The operator is responsible for securing the host, its network access, the data directory and the backups. To report
a vulnerability, see the
[security policy](https://github.com/sctg-development/sctgdesk-server/blob/tcpserver-master-build/SECURITY.md).

## Changes and contact

Changes to this policy are published on this page, and their history is visible in the
[source repository](https://github.com/sctg-development/sctgdesk-server). Questions about the software can be asked in
its [issue tracker](https://github.com/sctg-development/sctgdesk-server/issues). Issues are public: do not put
personal data in them.
