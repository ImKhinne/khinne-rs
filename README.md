<p align="center">
  <img src="assets/banner.svg" alt="khinne-rs" width="100%">
</p>

<p align="center">
  <a href="https://github.com/ImKhinne/khinne-rs/releases"><img src="https://img.shields.io/github/v/release/ImKhinne/khinne-rs?style=flat-square&labelColor=0a192f&color=0077b6" alt="Release"></a>
  <a href="https://github.com/ImKhinne/khinne-rs/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/ImKhinne/khinne-rs/release.yml?style=flat-square&label=CI&labelColor=0a192f&color=00b4d8" alt="CI"></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-0077b6?style=flat-square&labelColor=0a192f" alt="Apache-2.0"></a>
  <img src="https://img.shields.io/badge/MSRV-1.80-00b4d8?style=flat-square&labelColor=0a192f" alt="MSRV 1.80">
  <img src="https://img.shields.io/badge/targets-x86__64%20%7C%20aarch64%20musl-1f6feb?style=flat-square&labelColor=0a192f" alt="x86_64 | aarch64 musl">
</p>

<p align="center">
  <strong>English</strong> &#183; <a href="README.id.md">Bahasa Indonesia</a> &#183; <a href="https://github.com/ImKhinne/khinne-rs/releases">Releases</a> &#183; <a href="https://github.com/ImKhinne/khinne-rs/commits/main">Commits</a>
</p>

`khinne-rs` is a clean-room Rust engine for a Multi-Device WhatsApp bot, authored by Khinne (ImKhinne) and licensed Apache-2.0. v0.1.0 ships the core router, compile-time plugin registry, config/i18n, CLI, storage adapters, and a zero-dependency Node launcher. The live WhatsApp adapter and SQLite/Turso stores are documented stubs; the engine runs and is tested offline against a mock transport.

## Verified snapshot (v0.1.0)

| Check | Result | Context |
| --- | --- | --- |
| Static ARM64 binary | 1.25 MiB | `aarch64-unknown-linux-musl`; native Termux ARM64, no `proot-distro` |
| Static x86_64 binary | 1.42 MiB | `x86_64-unknown-linux-musl` |
| Memory (`doctor`) | 1.1 MB RSS | v0.1.0 static ARM64 binary; local debug builds report higher |
| Default plugins | 5 | `ping`, `menu`, `stats`, `owner`, `plugin-info`; `dev-tools` off |
| Launcher | Node.js 18+, 0 npm deps | Pinned release, HTTPS, SHA-256, atomic install, rollback |
| Rust tests | 37 passed | `cargo test --offline --workspace`; 35 unit + 2 doc |
| Launcher tests | 13 passed | `node --test launcher.test.mjs` on this checkout |

## Component status

| Component | Status | Notes |
| --- | --- | --- |
| core and router | Ready | Types, config, plugin API, router, dedup, token buckets, gates, metrics. |
| plugin registry | Ready | `linkme` compile-time registration; 5 default plugins; `panic-test` behind `dev-tools`. |
| config and i18n | Ready | TOML validation, env overrides, `ConfigWatcher`, redaction, `locales/{en,id}.toml`. |
| store | Partial | In-memory and JSON file adapters work. `SqliteDataStore` and `TursoMirror` (`turso`) are skeletons. |
| transport | Partial | `MockTransport` works offline. `WaLiveTransport` (`wa-live`) is a documented stub. |
| CLI | Ready | `run`, `doctor`, `pair-code`, `pair-qr`, `new-plugin`, `version`, `help`. |
| launcher.mjs | Ready | Node.js 18+, zero npm deps, pinned release, SHA-256, atomic install, `.bak` rollback. |
| release.yml | Configured | `check`, musl `build` for x86_64/aarch64, tag-triggered `release`. |

## Architecture

<p align="center">
  <img src="assets/architecture.svg" alt="khinne-rs crate architecture" width="100%">
</p>

| Crate | Role |
| --- | --- |
| `khinne-types` | Typed IDs, `IncomingEvent`, `Reply`, `Button`, `Permission`, `ChatScope`, `Locale`. |
| `khinne-config` | TOML load/validate, env overrides, `ConfigWatcher`, redaction helpers. |
| `khinne-store` | Session/data traits; memory and JSON adapters; SQLite/Turso stubs. |
| `khinne-plugin-api` | `Ctx`, `I18n`, `PluginMeta`, `Plugin`, `ControlPlane`, `linkme` registry, RSS/metrics. |
| `khinne-macros` | `#[khinne_plugin(...)]` compile-time validation and registration. |
| `khinne-transport` | `BotTransport`; `MockTransport`; `wa-live` stub. |
| `khinne-router` | Dedup, token buckets, permission/scope/cooldown/energy gates, maintenance, panic isolation, timeout, metrics. |
| `khinne-plugins` | Core plugins `ping`, `menu`, `stats`, `owner`, `plugin-info`; opt-in `panic-test`. |
| `khinne-app` | Binary `khinne`; `run`, `doctor`, `pair-code`, `pair-qr`, `new-plugin`. |

- `#![forbid(unsafe_code)]` is present in `khinne-types`, `khinne-config` (`lib.rs` and `redact.rs`), `khinne-store`, `khinne-plugin-api`, `khinne-transport`, `khinne-router`, and `khinne-plugins`. `khinne-macros` and `khinne-app` do not carry the attribute.
- The router wraps each plugin future with `AssertUnwindSafe(future).catch_unwind()` and `tokio::time::timeout`. The release profile keeps `panic = "unwind"`.
- `#[khinne_plugin(...)]` registers factories into `PLUGIN_REGISTRY` through `linkme`. There is no runtime directory scan or dynamic loading.

## Quick start

### Release binary

Use a repository checkout so `config.example.toml` and `locales/` are present.

```sh
BASE=https://github.com/ImKhinne/khinne-rs/releases/download/v0.1.0
curl -LO "$BASE/SHA256SUMS"
curl -LO "$BASE/khinne-aarch64-unknown-linux-musl"
sha256sum -c SHA256SUMS --ignore-missing
chmod +x khinne-aarch64-unknown-linux-musl
./khinne-aarch64-unknown-linux-musl doctor --config config.example.toml
```

Replace `aarch64-unknown-linux-musl` with `x86_64-unknown-linux-musl` on x86_64. The `doctor` output looks like this:

```text
[OK  ] config: config.example.toml loaded and validated
[OK  ] locales: locales loaded
[OK  ] license: Apache-2.0 with Khinne copyright
[OK  ] notices: THIRD_PARTY_NOTICES.md present
[OK  ] store: data/khinne.json ready
[OK  ] transport: mock: offline mock (wa-live feature off)
[OK  ] plugins: 5 registered (dev-tools=false)
[OK  ] memory: 1.1 MB RSS
all checks passed
```

### Build and launcher

```sh
cargo run -q -p khinne-app -- doctor --config config.example.toml
cargo run -q -p khinne-app -- pair-qr
cargo run -q -p khinne-app -- new-plugin tools hello
KHINNE_BIN=target/debug/khinne node launcher.mjs doctor --config config.example.toml
cargo test --workspace
node --test launcher.test.mjs
```

`launcher.mjs` accepts `process.platform === 'linux'` only. Termux reports `android`, so use `KHINNE_BIN` there or run the launcher on a Linux host. The first launcher download reads the pinned release (default `0.1.0`) and `SHA256SUMS` from `https://github.com/ImKhinne/khinne-rs/releases/download/v0.1.0/`, verifies the digest, and installs under `~/.cache/khinne-rs/<target>/<version>/khinne`.

## Configuration and CLI

`khinne <command> [--config <path>]`

| Command | Purpose |
| --- | --- |
| `run` | Boot the router and wait for SIGINT/SIGTERM. |
| `doctor` | Validate config, locales, license, notices, store, transport, plugins, memory. |
| `pair-code <phone>` | Request a pairing code from the active transport. Mock until `wa-live` is implemented. |
| `pair-qr` | Request a QR payload and render it as Unicode blocks. |
| `new-plugin <category> <name>` | Scaffold `plugins/<category>/<name>.rs`. |
| `version`, `help` | Print version or usage. |

Config path comes from `--config` or `KHINNE_CONFIG`, default `config.toml`. Locales come from `KHINNE_LOCALES`, default `locales`. Scalar env overrides: `KHINNE_PREFIX`, `KHINNE_OWNER`, `KHINNE_LOCALE`, `KHINNE_MAINTENANCE`, `KHINNE_MEMORY_GUARD_MB`, `KHINNE_RATE_LIMIT_PER_MIN`, `KHINNE_PLUGIN_TIMEOUT_MS`.

<details>
<summary><code>config.example.toml</code></summary>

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
```

</details>

## Security and license

`launcher.mjs` accepts HTTPS GitHub release URLs only. Redirects are limited to `github.com`, `objects.githubusercontent.com`, and `release-assets.githubusercontent.com`. `SHA256SUMS` entries must match `<64-hex>  <filename>`, digest comparison uses `crypto.timingSafeEqual`, installs are atomic (`.tmp` then rename), and an existing binary is kept as `.bak` for rollback. `SIGINT` and `SIGTERM` are forwarded to the child.

Launcher variables: `KHINNE_VERSION` (default `0.1.0`), `KHINNE_AUTO_UPDATE` (`false`), `KHINNE_REPO` (`ImKhinne/khinne-rs`), `KHINNE_CACHE_DIR` (`~/.cache/khinne-rs`), `KHINNE_BIN`, and `KHINNE_FAST_FAIL_MS` (`1500`).

Licensed under Apache-2.0. See [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

---

Authored by [Khinne (ImKhinne)](https://github.com/ImKhinne) &#183; [Apache-2.0](LICENSE) &#183; [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)
