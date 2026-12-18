<div align="center">

<h1 align="center">khinne-rs</h1>

<p><strong>Engine bot WhatsApp Rust modular clean-room dengan plugin compile-time,<br>routing terisolasi panic, dan launcher terverifikasi SHA-256.</strong></p>

<p align="center">
  <a href="https://github.com/ImKhinne/khinne-rs/actions"><img src="https://img.shields.io/github/actions/workflow/status/ImKhinne/khinne-rs/release.yml?branch=main&style=flat&logo=githubactions&logoColor=white&label=CI&labelColor=0a192f&color=0077b6" alt="CI"></a>
  <a href="https://github.com/ImKhinne/khinne-rs/releases"><img src="https://img.shields.io/github/v/release/ImKhinne/khinne-rs?style=flat&logo=github&logoColor=white&label=release&labelColor=0a192f&color=00b4d8" alt="rilis"></a>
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
  <img src="https://img.shields.io/badge/plugins-5%20default-1d4ed8?style=flat&logo=rust&logoColor=white&labelColor=0a192f" alt="5 plugin default">
  <img src="https://img.shields.io/badge/locales-id%20%7C%20en-00b4d8?style=flat&logo=googletranslate&logoColor=white&labelColor=0a192f" alt="id | en">
</p>

<p align="center">
  <a href="#mulai-cepat">Mulai Cepat</a> &middot;
  <a href="#cara-kerja">Cara Kerja</a> &middot;
  <a href="#termux">Termux</a> &middot;
  <a href="#struktur">Struktur</a> &middot;
  <a href="#plugin">Plugin</a> &middot;
  <a href="#konfigurasi">Konfigurasi</a> &middot;
  <a href="#build">Build</a>
</p>

<p align="center">
  <a href="README.md">English</a> &middot; <strong>Bahasa Indonesia</strong>
</p>

</div>

---

## Ikhtisar

`khinne-rs` adalah engine bot WhatsApp yang ditulis dari nol oleh Khinne (ImKhinne) dengan lisensi Apache-2.0. Semua command dikompilasi ke satu binary statis `musl` lewat registry compile-time: `aarch64` berukuran 1.25 MiB, `x86_64` 1.42 MiB. Router menjalankan tiap plugin di dalam isolasi panic dan timeout, jadi satu command bermasalah tidak bisa mematikan proses.

Repo ini tidak pernah menyimpan binary hasil kompilasi. `launcher.mjs` (Node.js 18+, tanpa dependensi npm) mengunduh binary rilis resmi dari GitHub Releases, memverifikasi `SHA256SUMS` lewat HTTPS, memasangnya secara atomik, dan rollback kalau binary baru langsung gagal. Di v0.1.0, core engine, router, plugin, CLI, dan launcher sudah jalan offline; transport `wa-live` serta persistensi SQLite/Turso masih berupa stub terdokumentasi untuk tahap berikutnya.

| **Registry Plugin Compile-Time** | **Launcher Tanpa Toolchain** |
| --- | --- |
| Plugin ditautkan ke binary lewat `linkme`; tidak ada pemindaian direktori saat runtime dan tidak ada dynamic loading. | `launcher.mjs` memakai Node.js 18+ tanpa dependensi npm untuk mengambil, memverifikasi, dan menjalankan rilis yang di-pin. |
| **Router Terisolasi Panic** | **Termux ARM64 Native** |
| Tiap plugin berjalan di bawah `catch_unwind` dan `tokio::time::timeout`, jadi panic atau hang tetap terkurung. | Binary `aarch64-unknown-linux-musl` berukuran 1.25 MiB dan mencatat 1.1 MB RSS saat `doctor`; jalan native di Termux. |

## Mulai Cepat

Jalankan binary rilis dari checkout repo supaya `config.example.toml` dan `locales/` tersedia.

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

Ganti `aarch64-unknown-linux-musl` dengan `x86_64-unknown-linux-musl` di mesin x86_64. Output `doctor`:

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

Atau biarkan launcher mengambil rilis yang di-pin, mengecek `SHA256SUMS`, dan menyimpannya di `~/.cache/khinne-rs`:

```sh
node launcher.mjs doctor --config config.example.toml
```

Untuk build debug lokal, arahkan launcher ke binary:

```sh
cargo build -p khinne-app
KHINNE_BIN=target/debug/khinne node launcher.mjs doctor \
  --config config.example.toml
```

## Cara Kerja

```text
event -> transport -> router
      -> dedup -> rate limit -> gates
      -> plugin (catch_unwind + timeout)
      -> metrics -> reply
```

<p align="center"><img src="assets/architecture.svg" alt="arsitektur khinne-rs" width="100%"></p>

- `#![forbid(unsafe_code)]` ada di `khinne-types`, `khinne-config`, `khinne-store`, `khinne-plugin-api`, `khinne-transport`, `khinne-router`, dan `khinne-plugins`. `khinne-macros` dan `khinne-app` tidak memakainya.
- Profil rilis mempertahankan `panic = "unwind"`; router membungkus future plugin dengan `AssertUnwindSafe(...).catch_unwind()` dan `tokio::time::timeout`.
- `#[khinne_plugin(...)]` mendaftarkan factory ke `PLUGIN_REGISTRY` lewat `linkme`, tanpa pemindaian runtime dan tanpa dynamic library.

## Termux

Build ARM64 statis jalan native di Termux tanpa `proot-distro`. Salin binary `khinne-aarch64-unknown-linux-musl` dan jalankan dari checkout:

```sh
chmod +x khinne-aarch64-unknown-linux-musl
./khinne-aarch64-unknown-linux-musl doctor \
  --config config.example.toml
```

Binary ARM64 v0.1.0 berukuran 1.25 MiB dan mencatat 1.1 MB RSS saat `doctor`. `launcher.mjs` mengecek `process.platform === 'linux'`; Termux melaporkan `android`, jadi launcher menolaknya. Pakai `KHINNE_BIN` dengan binary native, atau jalankan launcher di host Linux.

## Struktur

```text
khinne-rs/
├── assets/                  architecture.svg, banner.svg
├── crates/                  9 crate workspace
├── locales/                 en.toml, id.toml
├── scripts/                 check-license.mjs
├── .github/workflows/       release.yml
├── data/                    .gitkeep (JSON runtime di sini)
├── docs/ lib/ native/       placeholder .gitkeep
├── plugin/ src/ test/       placeholder .gitkeep
├── tests/ vendor/           placeholder .gitkeep
├── .githooks/               .gitkeep
├── plugins/        scaffold kosong; output new-plugin
├── Cargo.toml Cargo.lock
├── launcher.mjs
├── config.example.toml
├── .env.example
├── LICENSE
├── THIRD_PARTY_NOTICES.md
├── README.md
└── README.id.md
```

Folder berisi `.gitkeep` cuma kerangka; belum ada kode yang dikirim di sana. `plugins/` dibuat saat `khinne new-plugin` dipakai.

| Crate | Peran |
| --- | --- |
| `khinne-types` | ID bertipe, `IncomingEvent`, `Reply`, `Permission`, `ChatScope`, `Locale`. |
| `khinne-config` | Load dan validasi TOML ketat, override env, `ConfigWatcher`, redaksi. |
| `khinne-store` | Trait session/data; adapter in-memory dan JSON; stub SQLite/Turso. |
| `khinne-plugin-api` | `Ctx`, `I18n`, `PluginMeta`, `Plugin`, `ControlPlane`, registry `linkme`. |
| `khinne-macros` | Validasi dan registrasi compile-time `#[khinne_plugin(...)]`. |
| `khinne-transport` | `BotTransport`; `MockTransport`; stub `wa-live`. |
| `khinne-router` | Dedup, rate limit, gate permission/scope/cooldown/energy, isolasi panic, timeout. |
| `khinne-plugins` | Plugin core plus `panic-test` opt-in. |
| `khinne-app` | Binary `khinne`; `run`, `doctor`, `pair-code`, `pair-qr`, `new-plugin`. |

## Plugin

Build default (`plugins-core`) menautkan lima command:

| Command | Alias | Kategori | Permission |
| --- | --- | --- | --- |
| `ping` | `p` | core | user |
| `menu` | `help`, `m` | core | user |
| `stats` | `stat` | core | user |
| `owner` | `ow` | core | owner |
| `plugin-info` | `pi`, `info` | core | user |

`panic-test` (`pt`, kategori `dev`, permission `owner`) ada di balik fitur `dev-tools` dan sengaja panic untuk membuktikan isolasi:

```sh
cargo run -p khinne-app --features dev-tools -- \
  doctor --config config.example.toml
```

## Konfigurasi

`khinne <command> [--config <path>]`. Path diambil dari `--config`, lalu `KHINNE_CONFIG`, lalu `config.toml`. Locale diambil dari `KHINNE_LOCALES` (default `locales`).

Override env skalar: `KHINNE_PREFIX`, `KHINNE_OWNER` (dipisah koma), `KHINNE_LOCALE`, `KHINNE_MAINTENANCE`, `KHINNE_MEMORY_GUARD_MB`, `KHINNE_RATE_LIMIT_PER_MIN`, `KHINNE_PLUGIN_TIMEOUT_MS`. `.env.example` cuma template; export nilainya di shell karena binary tidak membaca `.env` otomatis.

<details>
<summary>config.example.toml lengkap</summary>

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

Variabel launcher: `KHINNE_VERSION` (default `0.1.0`), `KHINNE_REPO` (`ImKhinne/khinne-rs`), `KHINNE_AUTO_UPDATE` (`false`), `KHINNE_CACHE_DIR` (`~/.cache/khinne-rs`), `KHINNE_BIN`, dan `KHINNE_FAST_FAIL_MS` (`1500`).

## Build

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
node --check launcher.mjs
node --test launcher.test.mjs
```

`.github/workflows/release.yml` menjalankan cek di atas, lalu build binary statis `musl` untuk kedua target dengan `musl-gcc`:

```sh
cargo build --release --locked -p khinne-app \
  --target x86_64-unknown-linux-musl
cargo build --release --locked -p khinne-app \
  --target aarch64-unknown-linux-musl
```

---

Ditulis oleh Khinne (ImKhinne) &middot; [Apache-2.0](LICENSE) &middot; [Third-Party Notices](THIRD_PARTY_NOTICES.md)
