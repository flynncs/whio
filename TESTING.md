# testing

run the affected module or integration target during development:

```sh
just test features::music_library::domain
just test-db features::listens::postgres_delivery_tests
just test-it native_artist_info_http
```

| location | coverage | runner |
| --- | --- | --- |
| `crates/core/src/` test modules | Rust domain/service/storage behaviour | unit or Postgres, depending on feature |
| `crates/core/tests/integration/` | HTTP, playback, wiring and spawned-worker integration | the `integration` target, filtered by module |
| `crates/core/tests/integration/support/` | shared credentials, media and worker fixtures | imported by integration tests |
| `apps/ytm-resolver/tests/` | resolver/provider contracts and controlled responses | pytest |
| `crates/core/src/integrations/*/fixtures/` | native-provider response fixtures, including malformed/absent fields | consumed by provider tests |
| `tools/tests/` | dev lifecycle, watching, Docker ownership, worktrees and check admission | unittest |

Rust unit checks need no database. Postgres checks enable `postgres-integration`
and create a disposable server per run, with full migrations and SQLx database
isolation. they never select personal/dev databases. fixtures cover malformed provider data and retry/failure paths.

## fast native targeted runs

During playback or API iteration, run scoped Rust unit and real-`ffmpeg` suites
directly in ~1–2 seconds without starting Docker or Postgres (add `--offline`
when dependencies are already fetched in Cargo's cache):

```sh
cargo test --locked --manifest-path crates/core/Cargo.toml --lib features::playback::transcode
cargo test --locked --manifest-path crates/core/Cargo.toml --lib features::playback::delivery
cargo test --locked --manifest-path crates/core/Cargo.toml --lib features::playback::delivery::hls
cargo test --locked --manifest-path crates/core/Cargo.toml --lib features::playback::media::ffmpeg
cargo test --locked --manifest-path crates/core/Cargo.toml --lib facades::subsonic
cargo test --locked --manifest-path crates/core/Cargo.toml --test integration --no-run
```

Run a single Postgres integration test module when needed via:

```sh
just test-it playback_http
# or directly:
python3 tools/test-postgres.py --docker -- --test integration playback_http
```

On Windows hosts with `ffmpeg` on `PATH`, the targeted transcode, delivery, HLS,
`ffmpeg`, and Subsonic unit suites run natively; Unix-path/loopback suites and
full Postgres integration runs use `--docker` or Linux/WSL2.

target filters and runner options are available directly:

```sh
python3 tools/test-postgres.py --docker -- --test integration artist_info_http
python3 tools/test-core.py --docker -- --lib features::metadata::freshness
```

scoped runners require a library filter or named target and reject zero executed
tests. omit `--docker` for native Cargo checks. each checkout has one heavy
execution slot; the machine/user has two. builds use two Cargo jobs. excess
commands print queue progress and fail after 60 seconds; `--queue-timeout 0`
fails immediately when busy. use separate worktrees for concurrent workers.

output streams live and is retained up to 16 MiB per check log. the default
execution deadline is 600 seconds; `--timeout` changes it. test threads default
to two; `--threads` accepts 1–4. poll running jobs with short waits and retain a
progressing run instead of restarting it.

Postgres test containers use a 512 MiB memory filesystem, 768 MiB memory cap
and two CPUs, without a persistent volume. success/failure/timeout/interruption
removes the owned environment. surviving children retain execution locks;
leased Docker resources are reclaimed once inactive. memory-backed runs do not
prove disk persistence or VM recovery. CI uses disk-backed Postgres.

## Python checks

```sh
python3 -m unittest discover -s tools/tests -v
cd apps/ytm-resolver
uv run --with pytest --python 3.14 python -m pytest tests -q
```

tool tests use temporary state, mocked subprocesses and temporary Git repositories.

## feature dependencies

```sh
python3 tools/check-feature-deps.py
```

each folder in `crates/core/src/features` may only use the features listed for it in the script. it fails if a feature reaches into `app`, `facades`, `jobs`, or a feature above it.

## combined gates

full suites: CI or the combined integration gate.

```sh
python3 tools/test-core.py --docker --full
python3 tools/test-postgres.py --docker --full
cargo fmt --manifest-path crates/core/Cargo.toml --all -- --check
cargo clippy --locked --manifest-path crates/core/Cargo.toml --all-targets -- -D warnings
```

[CI](.github/workflows/checks.yml) defines the authoritative commands, including
worker-process tests, contract drift and resolver pytest. full native CI tests
use `cargo test --locked --manifest-path crates/core/Cargo.toml`, adding
`--features postgres-integration` and a disposable `DATABASE_URL` for DB coverage.

## generated contracts

`contracts/resolver-v1.openapi.yaml` generates the Python models and Rust client.
install openapi-generator 7.24.0 or set `OPENAPI_GENERATOR_JAR` to that version's
jar, plus Java, uv and Cargo. generate changes through the source contract:

```sh
./tools/generate-resolver-contract.sh
./tools/generate-resolver-contract.sh --check
./tools/generate-subsonic-types.sh --check
```

do not edit `crates/resolver-client-generated/`,
`apps/ytm-resolver/app/generated/resolver_v1.py` or Subsonic generated types by hand.

the web api goes the other way: `contracts/whio-api-v1.openapi.json` is
generated from the axum handlers (utoipa), and `apps/web/src/api/schema.d.ts`
from that. a unit test fails when the json is stale, and CI checks the types.
after changing a documented route, run (needs node):

```sh
./tools/generate-web-api-contract.sh
```
