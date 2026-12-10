# configuration

## container setup

`compose.yaml`: core API, worker, Postgres and YouTube resolver.
API on port 3000; other services on the internal network.
Postgres volume: `postgres-data`.

required in `.env`: `WHIO_CREDENTIAL_KEY`, 32 random bytes encoded as base64
(`openssl rand -base64 32`). keep the same key with the database; it encrypts
client credentials.

```sh
docker compose up -d
docker compose ps
docker compose logs -f core
```

create a user, then give them a login for each client app. client logins are
facade accounts: each one works on one facade only (`subsonic` for `/rest`
and `/compat/subsonic/rest`, `navidrome` for `/compat/navidrome`), has its own
username, and never carries admin rights.

```sh
docker compose exec core whio-cli create-user listener "listener"
docker compose exec core whio-cli create-facade-account listener subsonic listener-sub feishin
docker compose exec core whio-cli create-facade-account listener navidrome listener-nd feishin
```

use the account username (`listener-sub` above) and the printed password in a
Subsonic client at `http://localhost:3000`, or the Navidrome account in a
Navidrome client at `http://localhost:3000/compat/navidrome`. the CLI also
supports `list-facade-accounts <user>`, `add-facade-password <account-id>`
to rotate a password, `revoke <account-or-credential-id>`, and
`assign-admin <username>`. admin rights apply to native sign-in only (see
[native sign-in](#native-sign-in-oidc)).

upgrading from an earlier release turns every existing app password into a
Subsonic and a Navidrome account named after its user, with the same password,
so existing clients keep working.

to run the CLI on the host instead, install it with
`cargo install --path apps/cli`; it reads the repository `.env`.
`--database-url` and `--credential-key` override those values.

`docker compose down` stops services and retains the database volume.
for managed local builds, see [development](DEVELOPMENT.md).

## local music

mount music read-only and set the matching container path.
`compose.override.yaml`:

```yaml
services:
  core:
    environment:
      WHIO_MEDIA_ROOTS: /mnt/music
    volumes:
      - /absolute/host/music:/mnt/music:ro
```

the API scans configured libraries at startup. roots are comma-separated
absolute paths, optionally labelled: `local=/mnt/music,archive=/mnt/archive`.
roots sharing a label form one library. saved associations use those paths;
keep container mount paths stable between restarts.

## core environment

| variable | default / requirement | use |
| --- | --- | --- |
| `WHIO_DATABASE_URL` | required | Postgres connection; embedded migrations run before binding |
| `WHIO_CREDENTIAL_KEY` | required | base64-encoded 32-byte encryption key |
| `WHIO_BIND_ADDRESS` | `127.0.0.1:3000` | API listener; container image sets `0.0.0.0:3000` |
| `WHIO_WEB_DIR` | unset | built web app (`apps/web/dist`) served at `/`; unknown non-api paths get its `index.html`. the core image sets `/usr/share/whio/web` |
| `WHIO_TRUSTED_PROXIES` | empty | comma-separated proxy IP addresses trusted for `x-forwarded-for`; without this, clients behind the homelab proxy share its IP throttle key |
| `WHIO_AUTH_FAILURE_BURST` | `10` | failed authentication attempts allowed per account or client IP before throttling |
| `WHIO_AUTH_FAILURE_REPLENISH_SECONDS` | `60` | interval for replenishing one failed-authentication allowance |
| `WHIO_LOG_FORMAT` | `text` | log output format: `text` or `json` |
| `WHIO_LOG` | absent | tracing filter directives; takes precedence over `WHIO_LOG_LEVEL` |
| `WHIO_LOG_LEVEL` | `info` | fallback tracing filter level |
| `WHIO_MEDIA_ROOTS` | absent | local library roots |
| `WHIO_YOUTUBE_ENABLED` | off | enable YouTube resolution |
| `WHIO_YOUTUBE_RESOLVER_URL` | required when enabled | absolute HTTP(S) resolver URL |
| `WHIO_DEDUP_MODE` | `suppress` | substitute conservative local matches; `shadow` logs, `off` skips |
| `WHIO_SEARCH_RESPONSE_BUDGET_MS` | `3000` | response budget for provider discovery; between `100` and `60000` milliseconds |
| `WHIO_SOURCE_TAGS` | `off` | `artist` adds provider prefixes to search display; no stored changes |
| `WHIO_PLAYLIST_NAMING` | `flat` | `grouped` shows curated playlists as `Folder/Name` (for example `Moods/Gym Music`) on Subsonic and Navidrome; no stored changes |
| `WHIO_PLAYBACK_MAX_SESSIONS` | `16` | concurrent spool playbacks before overload |
| `WHIO_PLAYBACK_MAX_CONVERSIONS` | `4` | concurrent progressive and HLS ffmpeg jobs before overload (`1..=32`) |
| `WHIO_PLAYBACK_CLIENT_FORMATS` | empty | comma-separated `<client>=<format>` overrides matched case-insensitively on Subsonic `c` (`raw`, `aac`, `m4a`, `mp3`, `opus`, `flac`, `alac`); lossless targets preserve lossless sources without inflating lossy sources |
| `WHIO_PLAYBACK_EXACT_LENGTH_WAIT_MS` | `3000` | max milliseconds to wait for fast-finishing local or already-spooled transcodes on ranged probes (`0..=30000`); cold remote streams do not wait |
| `WHIO_FFMPEG` | `ffmpeg` | ffmpeg executable for live transcoding and HLS segmentation; when unavailable, direct play stays active and `transcoding`/`transcodeOffset` extensions are omitted |
| `WHIO_PLAYBACK_PREFETCH_TRACKS` | `1` | next tracks warmed after a remote stream starts; `0` disables, maximum `3` |
| `WHIO_PLAYBACK_SPOOL_IDLE_SECONDS` | `900` | idle time before an unread cached spool is evicted; `0` evicts as soon as it is unread, maximum `86400` |
| `WHIO_SPOOL_DIR` | temp directory / `whio-spools` | playback files; stale `.part` spools and `whio-hls-*` session directories are purged at startup |
| `WHIO_PLAYBACK_CACHE_ENABLED` | `true` | keep played YouTube Music tracks on disk as faststart M4A so replays skip the provider |
| `WHIO_PLAYBACK_CACHE_DIR` | beside `WHIO_SPOOL_DIR` / `cache/playback` | must not overlap the spool directory or a media root |
| `WHIO_PLAYBACK_CACHE_TTL_DAYS` | `30` | the worker drops files not played for this long, 1 to 365 |
| `WHIO_PLAYBACK_CACHE_MAX_BYTES` | `10737418240` (10 GiB) | the worker then drops the least recently played files until the cache fits, minimum 64 MiB |
| `WHIO_YOUTUBE_MEDIA_SUFFIX` | `googlevideo.com` | accepted resolved-media host suffix |
| `WHIO_ARTWORK_HOST_SUFFIXES` | `googleusercontent.com,ytimg.com` | comma-separated public artwork host suffixes |
| `WHIO_METADATA_STORE_BUDGET_BYTES` | `33554432` | metadata store budget; minimum 1 MiB |
| `WHIO_METADATA_LANGUAGE` | `en` | metadata language tag |
| `WHIO_ARTWORK_CACHE_DIR` | absent | enable ready artwork storage at the chosen path |
| `WHIO_ARTWORK_CACHE_BYTES` | `2147483648` | artwork cache budget when configured |

Set `WHIO_TRUSTED_PROXIES` to the homelab proxy's IP address when requests
reach Whio through that proxy; only trusted proxies' `x-forwarded-for` headers
are used to identify client IPs.

YouTube resolver connect/total budgets use
`WHIO_YOUTUBE_RESOLVER_CONNECT_TIMEOUT_SECONDS` /
`WHIO_YOUTUBE_RESOLVER_TOTAL_TIMEOUT_SECONDS`. defaults are 2/35 seconds. total
must be at least 35 seconds and greater than connect.

`WHIO_SPOOL_MAX_BYTES` bounds one spool; `WHIO_SPOOL_BUDGET_BYTES` bounds their
combined storage. max must not exceed the total budget. managed development
profiles set smaller storage budgets than the core defaults.

`WHIO_METADATA_ARTIST_PROFILE` / `WHIO_METADATA_SOURCE_ORDER`: profile and
per-field provider order. accepted values: [config.rs](crates/core/src/config.rs).

Progressive transcoding streams live (`200 OK` chunked) unless a byte `Range`
or `estimateContentLength=true` requires a bounded length; local and prefetched
sources wait up to `WHIO_PLAYBACK_EXACT_LENGTH_WAIT_MS` to return exact sizes,
while cold remote streams start with `0 ms` wait. OpenSubsonic clients can also
negotiate via `getTranscodeDecision` / `getTranscodeStream` (`transcoding` +
`transcodeOffset`), and iOS clients receive on-demand fMP4 HLS segments (`aac`
and lossless `alac`) via both `getTranscodeStream` and native
`/playback/tracks/{track_id}/hls/...`.

## native sign-in (OIDC)

the web UI and the native `/api` routes sign in through an OpenID Connect
provider (Pocket ID in the homelab). client apps keep using facade accounts;
an OIDC session never opens a facade and a facade password never opens a
session.

| variable | default | notes |
| --- | --- | --- |
| `WHIO_OIDC_ISSUER_URL` | unset | provider issuer, exactly as it appears in its tokens; setting it enables sign-in |
| `WHIO_OIDC_CLIENT_ID` | required with issuer | |
| `WHIO_OIDC_CLIENT_SECRET` / `WHIO_OIDC_CLIENT_SECRET_FILE` | required with issuer | value or a file holding it |
| `WHIO_PUBLIC_URL` | required with issuer | where users reach whio; register `<public url>/auth/callback` as the client's redirect URI. an `https` URL marks cookies `Secure` |

nothing creates whio users automatically. link a provider account to an
existing user:

```sh
docker compose exec core whio-cli link-identity listener https://auth.example.com <subject>
```

an unlinked account that signs in sees the exact command, subject included.
`list-identities <user>`, `unlink-identity <issuer> <subject>` and
`end-sessions <user>` manage links and sessions.

routes: `GET /auth/login?return_to=/path`, `GET /auth/callback`,
`POST /auth/logout`, and `GET /api/v1/me` for the signed-in user. sessions live
server-side (`web_sessions`, only a SHA-256 digest of the token is stored) in an
`HttpOnly`, `SameSite=Lax` cookie; they end after 30 days unused or 90 days
after sign-in. cookie-authenticated writes from another origin are refused.
until the native clients move over, `/api` also still accepts Subsonic facade
credentials in the query.

## worker

core and worker share the database and credential key. metadata jobs require at
least one enabled document provider, available by default through MusicBrainz.
configured queues in Compose are
`whio.jobs.probe,whio.metadata.refresh,whio.listening.delivery,whio.jobs.playlists`.

| variable | default | use |
| --- | --- | --- |
| `WHIO_WORKER_QUEUES` | empty | comma-separated queues; required for worker startup |
| `WHIO_WORKER_BIND_ADDRESS` | `127.0.0.1:3001` | health listener |
| `WHIO_WORKER_MAX_WORKERS` | `4` | concurrent jobs |
| `WHIO_WORKER_POLL_INTERVAL_MILLISECONDS` | `200` | ready-job polling |
| `WHIO_WORKER_PROMOTE_INTERVAL_MILLISECONDS` | `250` | scheduled-job promotion |
| `WHIO_WORKER_DRAIN_TIMEOUT_SECONDS` | `30` | graceful shutdown budget; used only when the millisecond setting is absent |
| `WHIO_WORKER_DRAIN_TIMEOUT_MILLISECONDS` | `30000` | graceful shutdown budget; takes precedence over the seconds setting |
| `WHIO_WORKER_HEARTBEAT_RESCUE_INTERVAL_MILLISECONDS` | `30000` | stale-heartbeat rescue scan interval |
| `WHIO_WORKER_HEARTBEAT_INTERVAL_MILLISECONDS` | Awa default (`30000`) | optional heartbeat write interval |
| `WHIO_WORKER_HEARTBEAT_STALENESS_MILLISECONDS` | Awa default (`90000`) | optional stale-heartbeat threshold; configure at least three times the heartbeat interval |
| `WHIO_WORKER_RETRY_BASE_DELAY_MILLISECONDS` | `1000` | base unit for the exponential retry policy; attempt `n` starts at `2^n` times this value |
| `WHIO_WORKER_RETRY_MAX_DELAY_MILLISECONDS` | `86400000` | maximum retry delay |

Compose allows 45 seconds to stop the worker so the drain budget can complete.

## metadata providers

provider settings are read by core and worker. Set the same values in both
services; the managed dev launcher forwards mode-0600 `providers.env` settings
to those services only. Every enabled variable accepts exactly `true` or
`false`. Secret values can be supplied directly or through the corresponding
`_FILE` variable; do not set both.

| variable | default / requirement | use |
| --- | --- | --- |
| `WHIO_MUSICBRAINZ_ENABLED` | `true` | enable MusicBrainz, Wikimedia and Wikipedia document lookups |
| `WHIO_MUSICBRAINZ_USER_AGENT` | platform user agent | MusicBrainz client identity |
| `WHIO_WIKIMEDIA_USER_AGENT` | MusicBrainz user agent | optional separate Wikimedia client identity |
| `WHIO_AUDIODB_ENABLED` | `false` | enable TheAudioDB documents |
| `WHIO_AUDIODB_KEY` / `WHIO_AUDIODB_KEY_FILE` | required when enabled | TheAudioDB API key |
| `WHIO_LISTENBRAINZ_METADATA_ENABLED` | `false` | enable ListenBrainz artist documents; does not affect scrobbling |
| `WHIO_LISTENBRAINZ_TOKEN` / `WHIO_LISTENBRAINZ_TOKEN_FILE` | required when enabled | ListenBrainz API token |
| `WHIO_LISTENBRAINZ_ALGORITHM` | pinned session-based default | ListenBrainz similar-artist algorithm |

core reads cached metadata; the worker runs provider refreshes.

## llm playlist curator

when `WHIO_LLM_ENABLED=true`, managed playlist curation, weekly taste clustering,
and prompt playlists use an OpenAI-compatible chat completions endpoint with
tool calling, degrading automatically to deterministic mixing on errors or timeouts.
API keys can be supplied directly or through `WHIO_LLM_API_KEY_FILE`; do not set both.

| variable | default / requirement | use |
| --- | --- | --- |
| `WHIO_LLM_ENABLED` | `false` | enable the OpenAI-compatible playlist curator |
| `WHIO_LLM_BASE_URL` | required when enabled | absolute HTTP(S) base URL (for example `https://generativelanguage.googleapis.com/v1beta/openai`) |
| `WHIO_LLM_MODEL` | required when enabled | model identifier, 1..=200 characters |
| `WHIO_LLM_API_KEY` / `WHIO_LLM_API_KEY_FILE` | optional bearer token | bearer secret sent to the LLM endpoint |
| `WHIO_LLM_TIMEOUT` | `30` | per-request timeout in seconds, 1..=300 |
| `WHIO_LLM_MAX_TURNS` | `8` | maximum tool-calling turns per curation run, 1..=20 |
| `WHIO_LLM_MAX_TOKENS` | `2048` | completion token cap per request, 64..=32768 |

Reasoning/thinking models (such as Gemini 3/4 via `https://generativelanguage.googleapis.com/v1beta/openai`)
share `WHIO_LLM_MAX_TOKENS` with internal thinking tokens, so `WHIO_LLM_MAX_TOKENS=8192`
and `WHIO_LLM_TIMEOUT=60` are recommended when using thinking models.

## acquisition

acquisition lets an admin request an album or track; whio pins the
MusicBrainz id, downloads a complete copy through slskd, and imports it with
beets pinned to that id. It is off unless `WHIO_ACQUISITION_ENABLED=true`, and
enabling it requires slskd and MusicBrainz.

the importer image (`docker/importer/beets.yaml`) runs `whio-worker` with
`WHIO_WORKER_QUEUES=whio.acquisition`. It is the only process with the library
writable and slskd's download directory mounted as staging. `WHIO_BEETS_CONFIG`
must point at that image's config.

slskd settings are read by core and worker when acquisition is enabled. The API
key can be supplied directly or through `WHIO_SLSKD_API_KEY_FILE`; do not set
both.

| variable | default / requirement | use |
| --- | --- | --- |
| `WHIO_SLSKD_ENABLED` | `false` | enable the slskd search and transfer adapter |
| `WHIO_SLSKD_URL` | required when enabled | absolute HTTP(S) slskd base URL |
| `WHIO_SLSKD_API_KEY` / `WHIO_SLSKD_API_KEY_FILE` | required when enabled | slskd API key, sent as `X-API-Key` |
| `WHIO_SLSKD_SEARCH_TIMEOUT_SECONDS` | `15` | Soulseek search timeout, 1..=120 |
| `WHIO_ACQUISITION_ENABLED` | `false` | enable the acquisition API and worker queue |
| `WHIO_ACQUISITION_STAGING_DIR` | required when enabled | absolute path where this process sees slskd's download directory; must not overlap a media root |
| `WHIO_ACQUISITION_LIBRARY_DIR` | required when enabled | absolute import destination; must equal one of `WHIO_MEDIA_ROOTS` |
| `WHIO_ACQUISITION_CANDIDATE_BUDGET` | `6` | ranked users tried per request, one copy per user, 1..=20 |
| `WHIO_ACQUISITION_RACE_WIDTH` | `3` | users queued together until the first bytes select a winner, 1..=5 |
| `WHIO_ACQUISITION_START_TIMEOUT_SECONDS` | `600` | round budget before any user starts downloading, 30..=7200 |
| `WHIO_ACQUISITION_TRANSFER_TIMEOUT_SECONDS` | `1800` | winner transfer budget measured from its win, 60..=86400 |
| `WHIO_ACQUISITION_POLL_SECONDS` | `10` | job snooze while a transfer runs, 1..=300 |
| `WHIO_BEETS_COMMAND` | `beet` | beets executable |
| `WHIO_BEETS_CONFIG` | `/etc/whio/beets.yaml` | beets config read when acquisition is enabled |
| `WHIO_BEETS_DEADLINE_SECONDS` | `600` | per-import deadline, 30..=7200; the queue deadline is this plus 120 seconds |
| `WHIO_BEETS_STALL_SECONDS` | `120` | maximum silence before the beets process group is killed, 5..=3600 |

an admin requests a release or recording id, or an existing whio album/track
id, at `POST /api/v1/acquisition/requests`. `GET /api/v1/acquisition/requests`
lists the most recent request per `origin` id. Both are admin-only; while
acquisition is disabled every route answers 503 `acquisition_disabled`.
