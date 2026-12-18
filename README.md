<div align="center">

<h1 align="center">khinne-rs</h1>

<p><strong>Clean-room modular Rust WhatsApp bot engine with compile-time plugins,<br>panic-isolated routing, and a SHA-256 verified launcher.</strong></p>

<p align="center">
  <a href="https://github.com/ImKhinne/khinne-rs/actions"><img src="https://img.shields.io/github/actions/workflow/status/ImKhinne/khinne-rs/release.yml?branch=main&style=flat&logo=githubactions&logoColor=white&label=CI&labelColor=0a192f&color=0077b6" alt="CI"></a>
  <a href="https://github.com/ImKhinne/khinne-rs/releases"><img src="https://img.shields.io/github/v/release/ImKhinne/khinne-rs?style=flat&logo=github&logoColor=white&label=release&labelColor=0a192f&color=00b4d8" alt="release"></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-023e8a?style=flat&logo=apache&logoColor=white&labelColor=0a192f" alt="Apache-2.0"></a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/linux-x86__64%20%7C%20aarch64%20static%20musl-335c67?style=flat&logo=linux&logoColor=white&labelColor=0a192f" alt="x86_64 | aarch64 static musl">
</p>

<p align="center">
  <img src="https://img.shields.io/badge/rust-1.80-0077b6?style=flat&logo=rust&logoColor=white&labelColor=0a192f" alt="Rust 1.80">
  <img src="https://img.shields.io/badge/node-18%2B-0096c7?style=flat&logo=nodedotjs&logoColor=white&labelColor=0a192f" alt="Node.js 18+">
  <img src="https://img.shields.io/badge/transport-mock%20%7C%20wa--live%20wip-0f766e?style=flat&logo=whatsapp&logoColor=white&labelColor=0a192f" alt="mock | wa-live wip">
</p>

<p align="center">
  <img src="https://img.shields.io/badge/plugins-5%20default-1d4ed8?style=flat&logo=rust&logoColor=white&labelColor=0a192f" alt="5 default plugins">
  <img src="https://img.shields.io/badge/locales-id%20%7C%20en-00b4d8?style=flat&logo=googletranslate&logoColor=white&labelColor=0a192f" alt="id | en">
</p>

<p align="center">
  <a href="#quick-start">Quick Start</a> &middot;
  <a href="#how-it-works">How It Works</a> &middot;
  <a href="#termux">Termux</a> &middot;
  <a href="#structure">Structure</a> &middot;
  <a href="#plugins">Plugins</a> &middot;
  <a href="#config">Config</a> &middot;
  <a href="#build">Build</a>
</p>

<p align="center">
  <strong>English</strong> &middot; <a href="README.id.md">Bahasa Indonesia</a>
</p>

</div>

---

## Overview

`khinne-rs` is a clean-room WhatsApp bot engine written from scratch by Khinne (ImKhinne) under Apache-2.0. Every command is compiled into one static `musl` binary through a compile-time registry. The router runs each plugin inside panic isolation and a timeout, so one bad command cannot stop the process.

The repository never commits compiled binaries. `launcher.mjs` (Node.js 18+, zero npm dependencies) downloads the official release binary from GitHub Releases, verifies `SHA256SUMS` over HTTPS, installs it atomically, and rolls back if a fresh binary exits early. In v0.1.0 the core engine, router, plugins, CLI, launcher, and SQLite store backend (WAL, versioned migrations, integrity check) work; the live `wa-live` transport and Turso mirror remain explicit stubs.

| **Compile-Time Plugin Registry** | **Zero-Toolchain Launcher** |
| --- | --- |
| Plugins are linked into the binary with `linkme`; there is no runtime directory scan or dynamic loading. | `launcher.mjs` uses Node.js 18+ and zero npm dependencies to fetch, verify, and run the pinned release. |
| **Panic-Isolated Router** | **Native Termux ARM64** |
| Each plugin runs under `catch_unwind` and `tokio::time::timeout`, so a panic or hang stays contained. | The `aarch64-unknown-linux-musl` binary runs natively in Termux, and `launcher.mjs` accepts `android` as well as `linux`. |

## Quick Start

Run a release binary from a repository checkout so `config.example.toml` and `locales/` are present.

```sh
GH=https://github.com/ImKhinne/khinne-rs
BASE="$GH/releases/download/v0.1.0"
curl -LO "$BASE/SHA256SUMS"
curl -LO "$BASE/khinne-aarch64-unknown-linux-musl"
sha256sum -c SHA256SUMS --ignore-missing
chmod +x khinne-aarch64-unknown-linux-musl
./khinne-aarch64-unknown-linux-musl doctor \
  --config config.example.toml
```

Use `x86_64-unknown-linux-musl` instead of `aarch64-unknown-linux-musl` on x86_64. `doctor` prints:

```text
[OK  ] config: config.example.toml loaded and validated
[OK  ] locales: locales loaded
[OK  ] license: Apache-2.0 with Khinne copyright
[OK  ] notices: THIRD_PARTY_NOTICES.md present
[OK  ] store: data/khinne.json ready
[OK  ] sqlite: data/khinne.db ready (schema v1)
[OK  ] transport: mock: offline mock (wa-live feature off)
[OK  ] plugins: 5 registered (dev-tools=false)
[OK  ] memory: 8.1 MB RSS
all checks passed
```

Or let the launcher fetch the pinned release, check `SHA256SUMS`, and cache it under `~/.cache/khinne-rs`:

```sh
node launcher.mjs doctor --config config.example.toml
```

For a local debug build, point the launcher at the binary:

```sh
cargo build -p khinne-app
KHINNE_BIN=target/debug/khinne node launcher.mjs doctor \
  --config config.example.toml
```

## How It Works

```text
event -> transport -> router
      -> dedup -> rate limit -> gates
      -> plugin (catch_unwind + timeout)
      -> metrics -> reply
```

<p align="center"><img src="assets/architecture.svg" alt="khinne-rs architecture" width="100%"></p>

- `#![forbid(unsafe_code)]` is set in `khinne-types`, `khinne-config`, `khinne-store`, `khinne-plugin-api`, `khinne-transport`, `khinne-router`, and `khinne-plugins`. `khinne-macros` and `khinne-app` do not carry it.
- The release profile keeps `panic = "unwind"`; the router wraps each plugin future with `AssertUnwindSafe(...).catch_unwind()` and `tokio::time::timeout`.
- `#[khinne_plugin(...)]` registers factories into `PLUGIN_REGISTRY` through `linkme`, with no runtime scan and no dynamic library loading.

## Termux

The static ARM64 build runs natively on Termux without `proot-distro`. Copy the `khinne-aarch64-unknown-linux-musl` binary and run it from a checkout:

```sh
chmod +x khinne-aarch64-unknown-linux-musl
./khinne-aarch64-unknown-linux-musl doctor \
  --config config.example.toml
```

`launcher.mjs` accepts both `linux` and Termux's `android` platform value, so it can fetch and verify the static binary directly on Termux.

## Structure

```text
khinne-rs/
├── assets/                  architecture.svg, banner.svg
├── crates/                  9 workspace crates
├── locales/                 en.toml, id.toml
├── scripts/                 check-license.mjs
├── .github/workflows/       release.yml
├── data/                    .gitkeep (runtime JSON and SQLite live here)
├── docs/ lib/ native/       .gitkeep placeholders
├── plugin/ src/ test/       .gitkeep placeholders
├── tests/ vendor/           .gitkeep placeholders
├── .githooks/               .gitkeep
├── plugins/        empty scaffold; new-plugin output
├── Cargo.toml Cargo.lock
├── launcher.mjs
├── config.example.toml
├── .env.example
├── LICENSE
├── THIRD_PARTY_NOTICES.md
├── README.md
└── README.id.md
```

Folders with `.gitkeep` are scaffolding only; no code ships there yet. `plugins/` is created on demand by `khinne new-plugin`.

| Crate | Role |
| --- | --- |
| `khinne-types` | Typed IDs, `IncomingEvent`, `Reply`, `Permission`, `ChatScope`, `Locale`. |
| `khinne-config` | Strict TOML load and validation, env overrides, `ConfigWatcher`, redaction. |
| `khinne-store` | Session/data traits; in-memory, JSON, and bundled SQLite adapters (WAL, migrations); Turso stub. |
| `khinne-plugin-api` | `Ctx`, `I18n`, `PluginMeta`, `Plugin`, `ControlPlane`, `linkme` registry. |
| `khinne-macros` | `#[khinne_plugin(...)]` compile-time validation and registration. |
| `khinne-transport` | `BotTransport`; `MockTransport`; explicit `wa-live` contract (no audited upstream linked). |
| `khinne-router` | Dedup, rate limits, permission/scope/cooldown/energy gates, panic isolation, timeout. |
| `khinne-plugins` | Core plugins plus opt-in `panic-test`. |
| `khinne-app` | Binary `khinne`; `run`, `doctor`, `pair-code`, `pair-qr`, `new-plugin`. |

## Plugins

The default build (`plugins-core`) links five commands:

| Command | Aliases | Category | Permission |
| --- | --- | --- | --- |
| `ping` | `p` | core | user |
| `menu` | `help`, `m` | core | user |
| `stats` | `stat` | core | user |
| `owner` | `ow` | core | owner |
| `plugin-info` | `pi`, `info` | core | user |

`panic-test` (`pt`, category `dev`, permission `owner`) is gated behind the `dev-tools` feature and panics on purpose to prove isolation:

```sh
cargo run -p khinne-app --features dev-tools -- \
  doctor --config config.example.toml
```

## Config

`khinne <command> [--config <path>]`. The path comes from `--config`, then `KHINNE_CONFIG`, then `config.toml`. Locales come from `KHINNE_LOCALES` (default `locales`).

Scalar env overrides: `KHINNE_PREFIX`, `KHINNE_OWNER` (comma-separated), `KHINNE_LOCALE`, `KHINNE_MAINTENANCE`, `KHINNE_MEMORY_GUARD_MB`, `KHINNE_RATE_LIMIT_PER_MIN`, `KHINNE_PLUGIN_TIMEOUT_MS`. `.env.example` is a template; export the values in your shell, because the binary does not load `.env` by itself.

<details>
<summary>Full config.example.toml</summary>

```toml
# Khinne runtime configuration. Copy to config.toml and edit locally.

[bot]
prefix = "!"
owner = []
locale = "id"
maintenance = false

[limits]
memory_guard_mb = 256
rate_limit_per_min = 30
plugin_timeout_ms = 5000
dedup_capacity = 2048

[store]
data_path = "data/khinne.json"
session_path = "data/session.json"
db_path = "data/khinne.db"
```

</details>

Launcher variables: `KHINNE_VERSION` (default `0.1.0`), `KHINNE_REPO` (`ImKhinne/khinne-rs`), `KHINNE_AUTO_UPDATE` (`false`), `KHINNE_CACHE_DIR` (`~/.cache/khinne-rs`), `KHINNE_BIN`, and `KHINNE_FAST_FAIL_MS` (`1500`).

## Build

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
node --check launcher.mjs
node --test launcher.test.mjs
```

`.github/workflows/release.yml` runs those checks, then builds static `musl` binaries for both targets with `musl-gcc`:

```sh
cargo build --release --locked -p khinne-app \
  --target x86_64-unknown-linux-musl
cargo build --release --locked -p khinne-app \
  --target aarch64-unknown-linux-musl
```

---

Authored by Khinne (ImKhinne) &middot; [Apache-2.0](LICENSE) &middot; [Third-Party Notices](THIRD_PARTY_NOTICES.md)
