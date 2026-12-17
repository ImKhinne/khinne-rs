![khinne-rs banner](assets/banner.svg)

# khinne-rs

[![License](https://img.shields.io/badge/license-Apache--2.0-0077b6?style=flat-square&labelColor=020c1b)](LICENSE)
![Rust](https://img.shields.io/badge/Rust-1.80%2B-0077b6?style=flat-square&labelColor=020c1b)
![Targets](https://img.shields.io/badge/targets-x86__64%20%7C%20aarch64%20musl-00b4d8?style=flat-square&labelColor=020c1b)
![Launcher](https://img.shields.io/badge/launcher-zero--dep%20Node%2018%2B-00b4d8?style=flat-square&labelColor=020c1b)

[English](#english) | [Bahasa Indonesia](#bahasa-indonesia)

---

<a id="english"></a>
## English

### Overview

**khinne-rs** is a clean-room, multi-crate Rust engine for a Multi-Device WhatsApp bot, authored by **Khinne (ImKhinne)** and released under Apache-2.0. The live WhatsApp transport and remote storage mirrors are deliberately kept behind explicit stubs until their upstream APIs are verified; the core engine, plugin registry, router, CLI, and zero-dependency launcher are functional and testable offline.

### Architecture principles

- **Clean-room**: original implementation and naming; no code copied from other bot projects.
- **Compile-time plugins**: `#[khinne_plugin(...)]` validates metadata at compile time and registers plugins into `PLUGIN_REGISTRY` via `linkme`, with no runtime plugin loading.
- **Fault isolation**: the router runs plugin futures under `FutureExt::catch_unwind` plus `tokio::time::timeout`, so a panic or slow plugin cannot take down the process (`panic = "unwind"` is therefore required, including in release).
- **Transport boundary**: `BotTransport` separates the engine from WhatsApp. `MockTransport` enables offline tests; the live adapter is an explicit stub behind the `wa-live` feature (off by default).
- **Config and i18n**: TOML config with validation, env overrides, file watching, and redaction helpers (`mask_phone`, `mask_secret`, `redact_env_value`); flat dotted locale keys in `locales/id.toml` and `locales/en.toml`.
- **Memory guard**: RSS is sampled from `/proc/self/statm` on Linux/Android; exceeding `limits.memory_guard_mb` enables maintenance mode.
- **Secure launcher**: zero-dependency Node.js launcher with pinned version, HTTPS-only release URLs, strict SHA-256 verification, atomic install, `.bak` rollback, and signal forwarding.
- **Release builds in CI only**: static Linux musl binaries (`x86_64`, `aarch64`) are built and smoke-tested by GitHub Actions; contributors never need to run release builds on Termux.

### Component status

| Component | Status | Notes |
| --- | --- | --- |
| `khinne-types` | Ready | Typed IDs, `IncomingEvent`, `Reply`, `Button`, `Permission`, `ChatScope`, `Locale`. |
| `khinne-config` | Ready | `Config` load/validate, env overrides, `ConfigWatcher`, redaction module. |
| `khinne-store` | Mixed | In-memory and JSON file stores implemented. `SqliteDataStore` and `TursoMirror` (`turso` feature) are explicit skeletons. |
| `khinne-plugin-api` | Ready | `Ctx`, `I18n`, `PluginMeta`, `Plugin`, `ControlPlane`, `linkme` registry, RSS/metrics helpers. |
| `khinne-macros` | Ready | `#[khinne_plugin(...)]` compile-time validation and registration. |
| `khinne-transport` | Mixed | `BotTransport` trait and `MockTransport` ready. `wa-live` / `WaLiveTransport` is a documented stub, default off; not a working WhatsApp connection. |
| `khinne-router` | Ready | Dedup ring, per-user/per-group token buckets, permission/scope/cooldown/energy gates, maintenance, panic isolation, timeout, metrics. |
| `khinne-plugins` | Ready | Core plugins `ping`, `menu`, `stats`, `owner`, `plugin-info`; opt-in `panic-test` behind `dev-tools`. |
| `khinne-app` | Ready | `run`, `doctor`, `pair-code`, `pair-qr`, `new-plugin`, graceful SIGINT/SIGTERM, memory guard. `pair-code`/`pair-qr` use the active transport (mock until `wa-live` is implemented). |
| `launcher.mjs` | Ready | Pinned version, HTTPS-only URLs, strict `SHA256SUMS`, atomic install + rollback, signal forwarding. Unit-tested locally. |
| `.github/workflows/release.yml` | Configured | Check job, musl build matrix with x86_64 smoke test, tag-triggered release. Runs for the first time after pushing to GitHub. |

### Workspace layout

```text
khinne-rs/
├── Cargo.toml / Cargo.lock          workspace, shared deps, release profile
├── package.json                     metadata + test/license scripts (no deps)
├── launcher.mjs / launcher.test.mjs zero-dependency launcher + node:test suite
├── config.example.toml / .env.example
├── LICENSE / THIRD_PARTY_NOTICES.md
├── locales/{id,en}.toml
├── assets/banner.svg
├── scripts/check-license.mjs
├── .github/workflows/release.yml
└── crates/
    ├── khinne-types        src/lib.rs
    ├── khinne-config       src/lib.rs, src/redact.rs
    ├── khinne-store        src/lib.rs
    ├── khinne-plugin-api   src/lib.rs
    ├── khinne-macros       src/lib.rs
    ├── khinne-transport    src/lib.rs
    ├── khinne-router       src/lib.rs
    ├── khinne-plugins      src/lib.rs, src/core_plugins.rs, src/dev_tools.rs
    └── khinne-app          src/main.rs  -> binary `khinne`
```

### Quick start

Requirements: Node.js 18+ for the launcher; Rust 1.80+ (edition 2021) for building from source. Static release binaries are produced only by GitHub Actions.

**Using the launcher (pinned release):**

```sh
cp config.example.toml config.toml
node launcher.mjs version
node launcher.mjs doctor --config config.example.toml
node launcher.mjs run --config config.toml
```

The first run downloads `khinne-<target>` for the pinned version (default `0.1.0`) plus `SHA256SUMS` from `https://github.com/ImKhinne/khinne-rs/releases/download/v0.1.0/`, verifies it, and installs it under `~/.cache/khinne-rs/<target>/<version>/khinne`.

**Local development / Termux (no release build):**

```sh
cargo run -q -p khinne-app -- doctor --config config.example.toml
cargo run -q -p khinne-app -- pair-qr
cargo run -q -p khinne-app -- pair-code 628111222333
cargo run -q -p khinne-app -- new-plugin tools hello
KHINNE_BIN=target/debug/khinne node launcher.mjs doctor --config config.example.toml
cargo test --workspace
node --test launcher.test.mjs
node scripts/check-license.mjs
```

**Pterodactyl / VPS:**

- Pterodactyl: use a Node.js 18+ egg and set the startup command to `node launcher.mjs run --config config.toml`, or place the static `khinne` binary in the server directory and run `./khinne run --config config.toml`. Mount `config.toml` and `locales/` as needed.
- VPS: install Node.js 18+ or download the matching `khinne-<target>` binary and `SHA256SUMS` from a tagged release, verify with `sha256sum -c`, then run it under systemd/tmux/screen.
- Termux: use `cargo run` for development and tests; do not run `cargo build --release` locally.

### Launcher security

| Variable | Default | Purpose |
| --- | --- | --- |
| `KHINNE_VERSION` | `0.1.0` (explicit pin) | Release to fetch; invalid or non-semver values are rejected. Never silently tracks `latest`. |
| `KHINNE_AUTO_UPDATE` | `false` | When `false`, a cached binary is reused only if its sidecar digest matches. Set `true` to force re-downloading the same pinned release. |
| `KHINNE_REPO` | `ImKhinne/khinne-rs` | GitHub `owner/repo`; validated before URL construction. |
| `KHINNE_CACHE_DIR` | `~/.cache/khinne-rs` | Versioned binary cache. |
| `KHINNE_BIN` | unset | Local binary override for development; skips download/verification. |
| `KHINNE_FAST_FAIL_MS` | `1500` | If a freshly installed binary exits non-zero within this window (before any user signal), the launcher restores `.bak` and retries once. |

Security behavior enforced by `launcher.mjs`:

- HTTPS-only `https://github.com/<owner>/<repo>/releases/download/v<version>/...` URLs; HTTP, foreign hosts, credentialed URLs, and unexpected paths are rejected. Redirect targets are restricted to GitHub release CDN hosts over HTTPS.
- `SHA256SUMS` is parsed strictly as `<64-hex>  <filename>`; malformed lines, missing entries, and mismatched digests refuse execution. Digest comparison uses `crypto.timingSafeEqual`.
- Downloads are verified in memory before any temp file is written; `atomicInstall` writes `.tmp`, sets mode `0755`, preserves an existing binary as `.bak`, then renames into place. Temp files are removed on failure.
- CLI arguments are forwarded unchanged. `SIGINT`/`SIGTERM` are forwarded to the child; automatic rollback is skipped when the user signaled shutdown.
- Config logging uses `khinne_config::redact` helpers; keep secrets out of `config.toml` and logs. See `.env.example`.

### CI and releases

`.github/workflows/release.yml` defines three jobs with least-privilege permissions (`contents: read` by default, `contents: write` only for the release job):

1. `check`: `node --check launcher.mjs`, `node --test launcher.test.mjs`, `node scripts/check-license.mjs`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`.
2. `build`: matrix `x86_64-unknown-linux-musl` (`ubuntu-latest`) and `aarch64-unknown-linux-musl` (`ubuntu-24.04-arm`), both with `musl-tools` and `musl-gcc`. The x86_64 binary is smoke-tested with `doctor --config config.example.toml`, including a non-zero plugin registration check. Each target uploads its binary and per-target `SHA256SUMS`, merged into one `SHA256SUMS` for the release.
3. `release`: only for tags `v*`; downloads artifacts, verifies `sha256sum -c SHA256SUMS`, and publishes the GitHub Release with `gh`.

### License and credit

Created by **Khinne (ImKhinne)**. Licensed under Apache-2.0; see [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

---

<a id="bahasa-indonesia"></a>
## Bahasa Indonesia

### Ringkasan

**khinne-rs** adalah engine bot WhatsApp Multi-Device berbasis Rust dengan banyak crate, dikembangkan clean-room oleh **Khinne (ImKhinne)** di bawah lisensi Apache-2.0. Transport WhatsApp live dan mirror penyimpanan jarak jauh sengaja masih berupa stub eksplisit sampai API upstream terverifikasi; engine inti, registry plugin, router, CLI, dan launcher tanpa dependensi sudah berfungsi dan dapat diuji offline.

### Prinsip arsitektur

- **Clean-room**: implementasi dan penamaan orisinal; tidak menyalin kode proyek bot lain.
- **Plugin compile-time**: `#[khinne_plugin(...)]` memvalidasi metadata saat kompilasi dan mendaftarkan plugin ke `PLUGIN_REGISTRY` lewat `linkme`, tanpa pemuatan plugin runtime.
- **Isolasi kegagalan**: router menjalankan future plugin di bawah `FutureExt::catch_unwind` dan `tokio::time::timeout`, sehingga panic atau plugin lambat tidak menjatuhkan proses (`panic = "unwind"` wajib, termasuk di profil release).
- **Batas transport**: `BotTransport` memisahkan engine dari WhatsApp. `MockTransport` untuk pengujian offline; adapter live adalah stub eksplisit di balik fitur `wa-live` (default mati).
- **Konfigurasi dan i18n**: config TOML dengan validasi, override env, file watcher, dan helper redaksi (`mask_phone`, `mask_secret`, `redact_env_value`); kunci locale bertitik datar di `locales/id.toml` dan `locales/en.toml`.
- **Memory guard**: RSS dibaca dari `/proc/self/statm` di Linux/Android; melewati `limits.memory_guard_mb` mengaktifkan mode maintenance.
- **Launcher aman**: launcher Node.js tanpa dependensi dengan versi ter-pin, URL rilis HTTPS-only, verifikasi SHA-256 ketat, instalasi atomik, rollback `.bak`, dan penerusan sinyal.
- **Build rilis hanya di CI**: binary statis Linux musl (`x86_64`, `aarch64`) dibangun dan diuji asap oleh GitHub Actions; kontributor tidak perlu menjalankan build rilis di Termux.

### Status komponen

| Komponen | Status | Catatan |
| --- | --- | --- |
| `khinne-types` | Siap | ID bertipe, `IncomingEvent`, `Reply`, `Button`, `Permission`, `ChatScope`, `Locale`. |
| `khinne-config` | Siap | Muat/validasi `Config`, override env, `ConfigWatcher`, modul redaksi. |
| `khinne-store` | Campuran | Store in-memory dan file JSON sudah ada. `SqliteDataStore` dan `TursoMirror` (fitur `turso`) masih skeleton eksplisit. |
| `khinne-plugin-api` | Siap | `Ctx`, `I18n`, `PluginMeta`, `Plugin`, `ControlPlane`, registry `linkme`, helper RSS/metrik. |
| `khinne-macros` | Siap | Validasi dan registrasi compile-time `#[khinne_plugin(...)]`. |
| `khinne-transport` | Campuran | Trait `BotTransport` dan `MockTransport` siap. `wa-live` / `WaLiveTransport` masih stub terdokumentasi, default mati; belum koneksi WhatsApp nyata. |
| `khinne-router` | Siap | Dedup ring, token bucket per pengguna/grup, gate permission/scope/cooldown/energy, maintenance, isolasi panic, timeout, metrik. |
| `khinne-plugins` | Siap | Plugin inti `ping`, `menu`, `stats`, `owner`, `plugin-info`; `panic-test` opsional di balik `dev-tools`. |
| `khinne-app` | Siap | `run`, `doctor`, `pair-code`, `pair-qr`, `new-plugin`, shutdown SIGINT/SIGTERM rapi, memory guard. `pair-code`/`pair-qr` memakai transport aktif (mock sampai `wa-live` diimplementasikan). |
| `launcher.mjs` | Siap | Versi ter-pin, URL HTTPS-only, `SHA256SUMS` ketat, instalasi atomik + rollback, penerusan sinyal. Diuji lokal. |
| `.github/workflows/release.yml` | Terkonfigurasi | Job check, matrix build musl dengan smoke test x86_64, rilis saat tag. Baru berjalan setelah repo di-push ke GitHub. |

### Struktur workspace

```text
khinne-rs/
├── Cargo.toml / Cargo.lock          workspace, dependensi bersama, profil release
├── package.json                     metadata + skrip test/lisensi (tanpa deps)
├── launcher.mjs / launcher.test.mjs launcher zero-dependency + suite node:test
├── config.example.toml / .env.example
├── LICENSE / THIRD_PARTY_NOTICES.md
├── locales/{id,en}.toml
├── assets/banner.svg
├── scripts/check-license.mjs
├── .github/workflows/release.yml
└── crates/
    ├── khinne-types        src/lib.rs
    ├── khinne-config       src/lib.rs, src/redact.rs
    ├── khinne-store        src/lib.rs
    ├── khinne-plugin-api   src/lib.rs
    ├── khinne-macros       src/lib.rs
    ├── khinne-transport    src/lib.rs
    ├── khinne-router       src/lib.rs
    ├── khinne-plugins      src/lib.rs, src/core_plugins.rs, src/dev_tools.rs
    └── khinne-app          src/main.rs  -> binary `khinne`
```

### Mulai cepat

Kebutuhan: Node.js 18+ untuk launcher; Rust 1.80+ (edisi 2021) untuk build dari source. Binary rilis statis hanya dibuat oleh GitHub Actions.

**Memakai launcher (rilis ter-pin):**

```sh
cp config.example.toml config.toml
node launcher.mjs version
node launcher.mjs doctor --config config.example.toml
node launcher.mjs run --config config.toml
```

Jalan pertama mengunduh `khinne-<target>` untuk versi ter-pin (default `0.1.0`) beserta `SHA256SUMS` dari `https://github.com/ImKhinne/khinne-rs/releases/download/v0.1.0/`, memverifikasinya, lalu memasangnya di `~/.cache/khinne-rs/<target>/<version>/khinne`.

**Pengembangan lokal / Termux (tanpa build rilis):**

```sh
cargo run -q -p khinne-app -- doctor --config config.example.toml
cargo run -q -p khinne-app -- pair-qr
cargo run -q -p khinne-app -- pair-code 628111222333
cargo run -q -p khinne-app -- new-plugin tools hello
KHINNE_BIN=target/debug/khinne node launcher.mjs doctor --config config.example.toml
cargo test --workspace
node --test launcher.test.mjs
node scripts/check-license.mjs
```

**Pterodactyl / VPS:**

- Pterodactyl: gunakan egg Node.js 18+ dan set startup command `node launcher.mjs run --config config.toml`, atau letakkan binary statis `khinne` di direktori server lalu jalankan `./khinne run --config config.toml`. Pasang `config.toml` dan `locales/` sesuai kebutuhan.
- VPS: pasang Node.js 18+ atau unduh binary `khinne-<target>` dan `SHA256SUMS` yang cocok dari rilis bertag, verifikasi dengan `sha256sum -c`, lalu jalankan lewat systemd/tmux/screen.
- Termux: gunakan `cargo run` untuk pengembangan dan tes; jangan menjalankan `cargo build --release` secara lokal.

### Keamanan launcher

| Variabel | Default | Fungsi |
| --- | --- | --- |
| `KHINNE_VERSION` | `0.1.0` (pin eksplisit) | Rilis yang diunduh; nilai non-semver ditolak. Tidak pernah diam-diam mengikuti `latest`. |
| `KHINNE_AUTO_UPDATE` | `false` | Saat `false`, cache binary hanya dipakai ulang jika digest sidecar cocok. Set `true` untuk memaksa unduh ulang rilis ter-pin yang sama. |
| `KHINNE_REPO` | `ImKhinne/khinne-rs` | GitHub `owner/repo`; divalidasi sebelum URL dibentuk. |
| `KHINNE_CACHE_DIR` | `~/.cache/khinne-rs` | Cache binary berversi. |
| `KHINNE_BIN` | tidak diset | Override binary lokal untuk pengembangan; melewati unduhan/verifikasi. |
| `KHINNE_FAST_FAIL_MS` | `1500` | Jika binary yang baru dipasang keluar non-nol dalam jendela ini (sebelum sinyal pengguna), launcher memulihkan `.bak` dan mencoba sekali lagi. |

Perilaku keamanan yang ditegakkan `launcher.mjs`:

- URL hanya `https://github.com/<owner>/<repo>/releases/download/v<version>/...`; HTTP, host asing, URL berkredensial, dan path tak terduga ditolak. Target redirect dibatasi ke host CDN rilis GitHub via HTTPS.
- `SHA256SUMS` di-parse ketat sebagai `<64-hex>  <filename>`; baris rusak, entri hilang, dan digest tidak cocok menolak eksekusi. Perbandingan digest memakai `crypto.timingSafeEqual`.
- Unduhan diverifikasi di memori sebelum file sementara ditulis; `atomicInstall` menulis `.tmp`, mengatur mode `0755`, menyimpan binary lama sebagai `.bak`, lalu rename atomik. File sementara dihapus saat gagal.
- Argumen CLI diteruskan apa adanya. `SIGINT`/`SIGTERM` diteruskan ke child; rollback otomatis dilewati bila pengguna yang mengirim sinyal shutdown.
- Logging config memakai helper `khinne_config::redact`; jangan taruh rahasia di `config.toml` maupun log. Lihat `.env.example`.

### CI dan rilis

`.github/workflows/release.yml` berisi tiga job dengan izin minimal (`contents: read` default, `contents: write` hanya untuk job release):

1. `check`: `node --check launcher.mjs`, `node --test launcher.test.mjs`, `node scripts/check-license.mjs`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`.
2. `build`: matrix `x86_64-unknown-linux-musl` (`ubuntu-latest`) dan `aarch64-unknown-linux-musl` (`ubuntu-24.04-arm`), keduanya dengan `musl-tools` dan `musl-gcc`. Binary x86_64 diuji asap dengan `doctor --config config.example.toml`, termasuk cek plugin terdaftar != 0. Tiap target mengunggah binary dan `SHA256SUMS` per-target yang digabung menjadi satu `SHA256SUMS` untuk rilis.
3. `release`: hanya untuk tag `v*`; mengunduh artifact, memverifikasi `sha256sum -c SHA256SUMS`, dan menerbitkan GitHub Release dengan `gh`.

### Lisensi dan kredit

Dibuat oleh **Khinne (ImKhinne)**. Berlisensi Apache-2.0; lihat [LICENSE](LICENSE) dan [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
