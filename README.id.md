<p align="center">
  <img src="assets/banner.svg" alt="khinne-rs" width="100%">
</p>

<p align="center">
  <a href="https://github.com/ImKhinne/khinne-rs/releases"><img src="https://img.shields.io/github/v/release/ImKhinne/khinne-rs?style=flat-square&labelColor=0a192f&color=0077b6" alt="Rilis"></a>
  <a href="https://github.com/ImKhinne/khinne-rs/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/ImKhinne/khinne-rs/release.yml?style=flat-square&label=CI&labelColor=0a192f&color=00b4d8" alt="CI"></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-0077b6?style=flat-square&labelColor=0a192f" alt="Apache-2.0"></a>
  <img src="https://img.shields.io/badge/MSRV-1.80-00b4d8?style=flat-square&labelColor=0a192f" alt="MSRV 1.80">
  <img src="https://img.shields.io/badge/targets-x86__64%20%7C%20aarch64%20musl-1f6feb?style=flat-square&labelColor=0a192f" alt="x86_64 | aarch64 musl">
</p>

<p align="center">
  <a href="README.md">English</a> &#183; <strong>Bahasa Indonesia</strong> &#183; <a href="https://github.com/ImKhinne/khinne-rs/releases">Rilis</a> &#183; <a href="https://github.com/ImKhinne/khinne-rs/commits/main">Commit</a>
</p>

`khinne-rs` adalah engine bot WhatsApp Multi-Device berbasis Rust dengan pendekatan clean-room, ditulis oleh Khinne (ImKhinne) dan dirilis dengan lisensi Apache-2.0. v0.1.0 sudah membawa router inti, registry plugin compile-time, config/i18n, CLI, adapter penyimpanan, dan launcher Node tanpa dependensi. Adapter WhatsApp live serta store SQLite/Turso masih berupa stub terdokumentasi; engine berjalan dan diuji offline lewat transport mock.

## Ringkasan terverifikasi (v0.1.0)

| Pemeriksaan | Hasil | Konteks |
| --- | --- | --- |
| Binary statis ARM64 | 1.25 MiB | `aarch64-unknown-linux-musl`; native di Termux ARM64, tanpa `proot-distro` |
| Binary statis x86_64 | 1.42 MiB | `x86_64-unknown-linux-musl` |
| Memori (`doctor`) | 1.1 MB RSS | binary statis ARM64 v0.1.0; build debug lokal lebih tinggi |
| Plugin default | 5 | `ping`, `menu`, `stats`, `owner`, `plugin-info`; `dev-tools` mati |
| Launcher | Node.js 18+, 0 dependensi npm | rilis ter-pin, HTTPS, SHA-256, instalasi atomik, rollback |
| Tes Rust | 37 lulus | `cargo test --offline --workspace`; 35 unit + 2 doc |
| Tes launcher | 13 lulus | `node --test launcher.test.mjs` di checkout ini |

## Status komponen

| Komponen | Status | Catatan |
| --- | --- | --- |
| inti dan router | Siap | Types, config, plugin API, router, dedup, token bucket, gate, metrik. |
| registry plugin | Siap | Registrasi compile-time `linkme`; 5 plugin default; `panic-test` di balik `dev-tools`. |
| config dan i18n | Siap | Validasi TOML, override env, `ConfigWatcher`, redaksi, `locales/{en,id}.toml`. |
| store | Sebagian | Adapter in-memory dan file JSON berfungsi. `SqliteDataStore` dan `TursoMirror` (`turso`) masih skeleton. |
| transport | Sebagian | `MockTransport` berfungsi offline. `WaLiveTransport` (`wa-live`) masih stub terdokumentasi. |
| CLI | Siap | `run`, `doctor`, `pair-code`, `pair-qr`, `new-plugin`, `version`, `help`. |
| launcher.mjs | Siap | Node.js 18+, tanpa dependensi npm, rilis ter-pin, SHA-256, instalasi atomik, rollback `.bak`. |
| release.yml | Terkonfigurasi | `check`, `build` musl untuk x86_64/aarch64, `release` saat tag. |

## Arsitektur

<p align="center">
  <img src="assets/architecture.svg" alt="arsitektur crate khinne-rs" width="100%">
</p>

| Crate | Peran |
| --- | --- |
| `khinne-types` | ID bertipe, `IncomingEvent`, `Reply`, `Button`, `Permission`, `ChatScope`, `Locale`. |
| `khinne-config` | Muat/validasi TOML, override env, `ConfigWatcher`, helper redaksi. |
| `khinne-store` | Trait session/data; adapter memory dan JSON; stub SQLite/Turso. |
| `khinne-plugin-api` | `Ctx`, `I18n`, `PluginMeta`, `Plugin`, `ControlPlane`, registry `linkme`, RSS/metrik. |
| `khinne-macros` | Validasi dan registrasi compile-time `#[khinne_plugin(...)]`. |
| `khinne-transport` | `BotTransport`; `MockTransport`; stub `wa-live`. |
| `khinne-router` | Dedup, token bucket, gate permission/scope/cooldown/energy, maintenance, isolasi panic, timeout, metrik. |
| `khinne-plugins` | Plugin inti `ping`, `menu`, `stats`, `owner`, `plugin-info`; `panic-test` opsional. |
| `khinne-app` | Binary `khinne`; `run`, `doctor`, `pair-code`, `pair-qr`, `new-plugin`. |

- `#![forbid(unsafe_code)]` ada di `khinne-types`, `khinne-config` (`lib.rs` dan `redact.rs`), `khinne-store`, `khinne-plugin-api`, `khinne-transport`, `khinne-router`, dan `khinne-plugins`. `khinne-macros` dan `khinne-app` tidak memakai atribut ini.
- Router membungkus future plugin dengan `AssertUnwindSafe(future).catch_unwind()` dan `tokio::time::timeout`. Profil release tetap memakai `panic = "unwind"`.
- `#[khinne_plugin(...)]` mendaftarkan factory ke `PLUGIN_REGISTRY` lewat `linkme`. Tidak ada pemindaian direktori saat runtime dan tidak ada pemuatan dinamis.

## Mulai cepat

### Binary rilis

Pakai checkout repo agar `config.example.toml` dan `locales/` tersedia.

```sh
BASE=https://github.com/ImKhinne/khinne-rs/releases/download/v0.1.0
curl -LO "$BASE/SHA256SUMS"
curl -LO "$BASE/khinne-aarch64-unknown-linux-musl"
sha256sum -c SHA256SUMS --ignore-missing
chmod +x khinne-aarch64-unknown-linux-musl
./khinne-aarch64-unknown-linux-musl doctor --config config.example.toml
```

Ganti `aarch64-unknown-linux-musl` dengan `x86_64-unknown-linux-musl` di mesin x86_64. Output `doctor` terlihat seperti ini:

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

### Build dan launcher

```sh
cargo run -q -p khinne-app -- doctor --config config.example.toml
cargo run -q -p khinne-app -- pair-qr
cargo run -q -p khinne-app -- new-plugin tools hello
KHINNE_BIN=target/debug/khinne node launcher.mjs doctor --config config.example.toml
cargo test --workspace
node --test launcher.test.mjs
```

`launcher.mjs` hanya menerima `process.platform === 'linux'`. Termux melaporkan `android`, jadi pakai `KHINNE_BIN` di Termux atau jalankan launcher di host Linux. Unduhan pertama membaca rilis ter-pin (default `0.1.0`) dan `SHA256SUMS` dari `https://github.com/ImKhinne/khinne-rs/releases/download/v0.1.0/`, memverifikasi digest, lalu memasang binary di `~/.cache/khinne-rs/<target>/<version>/khinne`.

## Konfigurasi dan CLI

`khinne <command> [--config <path>]`

| Perintah | Fungsi |
| --- | --- |
| `run` | Jalankan router dan tunggu SIGINT/SIGTERM. |
| `doctor` | Validasi config, locales, lisensi, notices, store, transport, plugin, memori. |
| `pair-code <phone>` | Minta kode pairing dari transport aktif. Mock sampai `wa-live` diimplementasikan. |
| `pair-qr` | Minta payload QR dan render sebagai blok Unicode. |
| `new-plugin <category> <name>` | Buat kerangka `plugins/<category>/<name>.rs`. |
| `version`, `help` | Cetak versi atau bantuan. |

Path config diambil dari `--config` atau `KHINNE_CONFIG`, default `config.toml`. Direktori locale dari `KHINNE_LOCALES`, default `locales`. Override env skalar: `KHINNE_PREFIX`, `KHINNE_OWNER`, `KHINNE_LOCALE`, `KHINNE_MAINTENANCE`, `KHINNE_MEMORY_GUARD_MB`, `KHINNE_RATE_LIMIT_PER_MIN`, `KHINNE_PLUGIN_TIMEOUT_MS`.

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

## Keamanan dan lisensi

`launcher.mjs` hanya menerima URL rilis HTTPS dari GitHub. Redirect dibatasi ke `github.com`, `objects.githubusercontent.com`, dan `release-assets.githubusercontent.com`. Entri `SHA256SUMS` harus cocok dengan `<64-hex>  <filename>`, perbandingan digest memakai `crypto.timingSafeEqual`, instalasi atomik (`.tmp` lalu rename), dan binary lama disimpan sebagai `.bak` untuk rollback. `SIGINT` dan `SIGTERM` diteruskan ke child.

Variabel launcher: `KHINNE_VERSION` (default `0.1.0`), `KHINNE_AUTO_UPDATE` (`false`), `KHINNE_REPO` (`ImKhinne/khinne-rs`), `KHINNE_CACHE_DIR` (`~/.cache/khinne-rs`), `KHINNE_BIN`, dan `KHINNE_FAST_FAIL_MS` (`1500`).

Lisensi Apache-2.0. Lihat [LICENSE](LICENSE) dan [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

---

Ditulis oleh [Khinne (ImKhinne)](https://github.com/ImKhinne) &#183; [Apache-2.0](LICENSE) &#183; [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)
