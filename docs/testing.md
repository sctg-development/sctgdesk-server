# Testing

```sh
export DATABASE_URL=sqlite://$(pwd)/db_v2.sqlite3
export SCTGDESK_SKIP_WEB_BUILD=1        # no Node.js needed
cargo test --workspace --exclude oauth2 --locked --no-fail-fast -- --skip test_nat64
```

This is what the CI runs (`.github/workflows/ci.yml`), together with `rustfmt` and `clippy` on `crates/*`, a
`cargo build --workspace --locked`, the web console build and an informational `cargo audit`.

## What is excluded, and why

| Test | Reason |
|---|---|
| `crates/api-oauth2` unit tests | they do not compile (they call functions that no longer exist); open issue |
| `hbb_common` `test_nat64` | needs DNS64 and network access |
| `s3software` bucket test | calls the live S3 bucket of `s3config.toml`; ignored, run with `--ignored` |

## End-to-end tests of `hbbs`

`tests/hbbs_e2e.rs` starts the real `hbbs` binary in a temporary directory and talks to it the way the official
client does: the key exchange of [TCP key exchange](key-exchange.md) is the client's own code, then a punch hole
request, and plain HTTP to the API. They exist because each of these failed in production and no unit test could see it:

| Test | What it prevents |
|---|---|
| `a_malformed_bearer_token_does_not_stop_the_server` | one request with `Authorization: Bearer x` aborted the whole process (the API server runs inside `hbbs`) |
| `logged_in_only_answers_when_the_api_server_is_unreachable` | with `--logged-in-only` the client waited forever for an answer |
| `logged_in_only_checks_tokens_on_the_configured_api_port` | the token check ignored `--api-port` and called port 21114 |
| `logged_in_only_also_covers_relay_requests` | `--logged-in-only` checked connection requests but not relay requests |
| `the_web_client_is_told_whether_a_login_is_required` | a web client that offers to connect although `hbbs` refuses signed-out users |
| `key_exchange_works_with_the_official_client_logic` | a change that breaks the official client's handshake |
| `hbbr_pairs_two_ends_that_arrive_together` | when both ends of a session reached `hbbr` at the same moment, it stored both and paired neither |
| `the_device_of_a_user_opens_the_online_states_to_its_address`, `a_token_opens_the_online_states_to_the_address_it_comes_from` | with `--online-logged-in-only`, a stranger learns who is online, also after registering a device or once the account is disabled, or a logged-in user does not |
| `the_online_states_are_closed_on_websocket_too` | the same question on the WebSocket port, which the web client uses, answered to everybody |
| `relay_approval_on_the_same_machine`, `relay_approval_over_the_network` | with `--relay-approval`, `hbbr` relaying a session that `hbbs` did not forward, or refusing one that it did |
| `relay_approval_needs_a_login_with_logged_in_only` | with `--relay-approval` and `--logged-in-only`, a relayed session approved for somebody who is not logged in |
| `a_group_is_deleted_only_when_it_has_no_user` | deleting a group answered 200 whatever happened and left its users pointing at a group that no longer exists; it now needs no body, answers 404 / 409 |
| `a_device_changes_its_id_and_keeps_its_record` | "Change ID" in the client always answered "Invalid format" |
| `an_id_change_is_refused_without_changing_anything` | an id change with another uuid, to a taken or invalid id, or too often |
| `an_id_change_is_refused_from_another_address` | an id change with the right uuid from an address the device did not register from |
| `the_uuid_of_a_device_is_not_given_to_any_user` | `GET /api/peers` gave the uuid of a device to every user who could see it, and the server accepts it as proof of being the device |
| `a_device_report_needs_both_its_id_and_its_uuid` | a system information or heartbeat report changed every device with the uuid, former ids of the machine included; without uuid it made the handler panic |
| `the_debug_log_holds_no_secret` | `RUST_LOG=debug` wrote passwords, tokens, uuids and address books in the log; at the default level Rocket also quoted unreadable bodies (a password) and the queries of the URLs (the code of a sign-in) |
| `the_address_in_a_header_is_only_read_from_a_trusted_proxy` | any client could choose its address with `X-Real-IP` on the WebSocket port |
| `a_device_on_websocket_is_reached_from_tcp_and_websocket` | a device with "Use WebSocket" registered but was never reached (`hbbs` wrote to it over UDP), and two WebSocket controllers behind one address got each other's answers |
| `a_device_on_tcp_is_reached` | the same with "Disable UDP", on the encrypted connection |
| `a_device_moves_between_connections_and_udp` | an old connection, or a request without the uuid and key, that takes a device offline or moves it |
| `an_id_change_leaves_the_connection_of_the_device_alone` | a device that is no longer reached after it changed its id, because the short connection of the request took the place of its own |
| `a_device_on_websocket_stays_online_as_long_as_it_answers_the_heartbeats` | the connection of a device closed after 30 s, or a dead one that stays online (this test takes 50 s) |
| `webrtc_signalling_reaches_both_sides` | hbbs dropped the WebRTC offers, answers and ICE candidates of the clients, which then never connected over WebRTC |
| `webrtc_signalling_reaches_a_device_on_websocket` | the offer and the candidates written over UDP to a device with "Use WebSocket" |
| `ice_candidates_are_only_forwarded_within_a_session` | ICE candidates forwarded without an accepted request, with another key, or after the controller left |
| `controllers_behind_one_address_keep_their_own_sessions` | behind a proxy, the WebRTC session of one controller took the answer to another one |
| `no_offer_is_forwarded_when_the_relay_is_mandatory` | WebRTC connecting two clients directly with `ALWAYS_USE_RELAY=Y` |
| `a_session_survives_a_restart` | every restart of `hbbs` logged all users out (the sessions were only in memory); also checks `/api/device-group/accessible` and that a logout is final |
| `disabling_demoting_or_deleting_a_user_applies_at_once` | the rights of a session were read once, at the login: a disabled, demoted or deleted user kept them until the next restart |
| `a_deleted_default_admin_does_not_come_back` | every start recreated the default administrator, with its public password, if it had been deleted; also checks that the last administrator cannot be deleted |

`hbbs` listens on fixed ports (21115, 21116, 21118), so these tests run one after the other and need the ports free:
stop a local `hbbs` first.

They are checked to fail without the fixes: with the previous code each one fails for the reason given in its row.
`key_exchange_works_with_the_official_client_logic` is a guard and passes on both.

This does not replace a test with a released official client, which is still done by hand after an upstream sync or a
change in `rendezvous_server.rs`.

## End-to-end tests of the web console

`web/console/e2e/` holds Playwright tests that drive the console in a real browser against a real server: Cancel,
Escape and click outside on every user and group dialog, moving a user between groups (checked through the API, not
only on screen, and with each network answer delayed in turn to catch ordering bugs), deleting groups, and the sign-in
session (survives a reload, ends on sign out or on an invalid token, no uncaught JavaScript error), and the dashboard
and user menu of an account that is not an administrator (no empty charts, a long name stays inside the menu), and the users table (long names never hide the
actions, buttons stay readable under the mouse).

```
cd web/console
npm run build                      # only to test an unreleased console
E2E_LOCAL_DIST=1 npm run e2e       # console from dist/, API of the server below
```

| Variable | Meaning |
|---|---|
| `E2E_BASE_URL` | origin of the server (default: the project test server) |
| `TEST_USER`, `TEST_USER_PASSWORD` | an **administrator**; read from `.env.local` at the repository root if not set (never commit it) |
| `E2E_LOCAL_DIST=1` | serve `web/console/dist` instead of the console shipped by the server |

The tests create users and groups named `pw-...` and delete them at the end, so run them on a server whose data you
can afford to touch (take a backup first on a production one). After a crash, delete the `pw-` objects by hand.
Some tests need the server of the same release (group deletion answers 409 only since 1.1.16-sctg.14).

## Writing tests

- Prefer small tests next to the code, like `key_exchange_tests` in `src/rendezvous_server.rs`.
- Tests must not need the network or your production database: use a temporary SQLite file.
- Do not commit credentials: `no_real_credentials_in_the_repository` (`crates/api-s3software`) fails when an `AccessKey` or a
  `SecretKey` is not a placeholder starting with `your_`.
- Do not commit generated files (`s3config.toml` credentials, databases touched by a build).
