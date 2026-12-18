//! Khinne application binary.
//!
//! Subcommands:
//! * `run`        boot the router and wait for shutdown signals
//! * `doctor`     validate config, locales, license, store paths and adapter
//! * `pair-code`  request a pairing code from the active transport
//! * `pair-qr`    request a QR payload and render it as Unicode blocks
//! * `new-plugin` scaffold a new plugin source file

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use khinne_config::redact;
use khinne_config::{Config, ConfigWatcher};
use khinne_plugin_api::{read_rss_mb, I18n};
use khinne_router::Router;
use khinne_transport::BotTransport;
use tracing_subscriber::EnvFilter;

const LICENSE_MARKER_A: &str = "Apache License";
const LICENSE_MARKER_B: &str = "Khinne (ImKhinne)";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (command, rest) = match args.split_first() {
        Some((command, rest)) => (command.as_str(), rest),
        None => ("run", &[][..]),
    };

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    let result = match command {
        "run" => run(rest),
        "doctor" => doctor(rest),
        "pair-code" => pair_code(rest),
        "pair-qr" => pair_qr(rest),
        "new-plugin" => new_plugin(rest),
        "help" | "--help" | "-h" => {
            print_help();
            Ok(())
        }
        "version" | "--version" | "-V" => {
            println!("khinne {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        other => Err(anyhow::anyhow!(
            "unknown subcommand `{other}`; run `khinne help`"
        )),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn print_help() {
    println!(
        "khinne {} - clean-room WhatsApp bot engine (Apache-2.0, Khinne / ImKhinne)\n\
         \n\
         Usage: khinne <command> [--config <path>] [options]\n\
         \n\
         Commands:\n\
         \x20 run                    Boot the router and wait for SIGINT/SIGTERM\n\
         \x20 doctor                 Validate config, locales, license, store and adapter\n\
         \x20 pair-code <phone>      Request a pairing code (wa-live feature required)\n\
         \x20 pair-qr                Render a pairing QR payload in the terminal\n\
         \x20 new-plugin <category> <name>  Scaffold a plugin source file\n\
         \x20 version                Print version\n\
         \x20 help                   Show this help",
        env!("CARGO_PKG_VERSION")
    );
}

fn config_path(args: &[String]) -> PathBuf {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--config" {
            if let Some(path) = iter.next() {
                return PathBuf::from(path);
            }
        }
    }
    std::env::var("KHINNE_CONFIG")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("config.toml"))
}

fn locales_dir() -> PathBuf {
    std::env::var("KHINNE_LOCALES")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("locales"))
}

fn build_transport() -> Arc<dyn BotTransport> {
    #[cfg(feature = "wa-live")]
    {
        Arc::new(khinne_transport::wa_live::WaLiveTransport::new())
    }
    #[cfg(not(feature = "wa-live"))]
    {
        Arc::new(khinne_transport::MockTransport::new())
    }
}

fn run(args: &[String]) -> anyhow::Result<()> {
    let path = config_path(args);
    let config = Config::load(&path)?;
    let i18n = Arc::new(I18n::load_dir(locales_dir())?);
    let transport = build_transport();
    let router = Arc::new(Router::new(
        config.clone(),
        i18n,
        transport,
        Some(path.clone()),
    ));
    let control = router.control_plane();
    let guard_mb = config.limits.memory_guard_mb;

    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        transport = router.describe(),
        plugins = khinne_plugins::registered_plugin_count(),
        "khinne started"
    );
    tracing::info!("locales loaded; waiting for events or shutdown signal");

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    runtime.block_on(async move {
        let mut watcher = ConfigWatcher::new(&path)?;
        let mut ticker = tokio::time::interval(Duration::from_secs(2));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                signal = shutdown_signal() => {
                    tracing::info!(signal = %signal, "shutdown signal received; draining");
                    break;
                }
                _ = ticker.tick() => {
                    if let Ok(Some(_)) = watcher.poll() {
                        match control.reload() {
                            Ok(()) => tracing::info!("config file changed; reloaded"),
                            Err(err) => tracing::error!(error = %err, "config reload rejected"),
                        }
                    }
                    let rss = read_rss_mb();
                    if guard_mb > 0 && rss > guard_mb as f64 && !control.is_maintenance() {
                        control.set_maintenance(true);
                        tracing::error!(
                            rss_mb = rss,
                            guard_mb,
                            "memory guard exceeded; maintenance mode enabled"
                        );
                    }
                }
            }
        }
        Ok::<(), anyhow::Error>(())
    })?;

    tracing::info!("khinne stopped cleanly");
    Ok(())
}

async fn shutdown_signal() -> &'static str {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut terminate = match signal(SignalKind::terminate()) {
            Ok(stream) => stream,
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
                return "SIGINT";
            }
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => "SIGINT",
            _ = terminate.recv() => "SIGTERM",
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
        "SIGINT"
    }
}

fn doctor(args: &[String]) -> anyhow::Result<()> {
    let path = config_path(args);
    let mut failures = 0usize;
    let mut report = |ok: bool, label: &str, detail: String| {
        let mark = if ok { "OK  " } else { "FAIL" };
        println!("[{mark}] {label}: {detail}");
        if !ok {
            failures += 1;
        }
    };

    let config = match Config::load(&path) {
        Ok(config) => {
            report(
                true,
                "config",
                format!("{} loaded and validated", path.display()),
            );
            Some(config)
        }
        Err(err) => {
            report(false, "config", err.to_string());
            None
        }
    };

    match I18n::load_dir(locales_dir()) {
        Ok(_) => report(
            true,
            "locales",
            format!("{} loaded", locales_dir().display()),
        ),
        Err(err) => report(false, "locales", err.to_string()),
    }

    match std::fs::read_to_string("LICENSE") {
        Ok(text) if text.contains(LICENSE_MARKER_A) && text.contains(LICENSE_MARKER_B) => {
            report(
                true,
                "license",
                "Apache-2.0 with Khinne copyright".to_owned(),
            );
        }
        Ok(_) => report(
            false,
            "license",
            "LICENSE missing expected markers".to_owned(),
        ),
        Err(err) => report(false, "license", format!("cannot read LICENSE: {err}")),
    }

    match std::fs::metadata("THIRD_PARTY_NOTICES.md") {
        Ok(_) => report(true, "notices", "THIRD_PARTY_NOTICES.md present".to_owned()),
        Err(err) => report(false, "notices", format!("missing notices file: {err}")),
    }

    if let Some(config) = &config {
        for (index, owner) in config.bot.owner.iter().enumerate() {
            report(true, &format!("owner[{index}]"), redact::mask_phone(owner));
        }
        let data_parent = Path::new(&config.store.data_path)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        match std::fs::create_dir_all(&data_parent) {
            Ok(()) => match khinne_store::JsonFileDataStore::open(&config.store.data_path) {
                Ok(_) => report(true, "store", format!("{} ready", config.store.data_path)),
                Err(err) => report(false, "store", format!("cannot open data store: {err}")),
            },
            Err(err) => report(false, "store", format!("cannot prepare data dir: {err}")),
        }
        let db_parent = Path::new(&config.store.db_path)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        match std::fs::create_dir_all(&db_parent) {
            Ok(()) => match khinne_store::SqliteDataStore::open(&config.store.db_path) {
                Ok(store) => match store.integrity_check() {
                    Ok(()) => {
                        let version = store.schema_version().unwrap_or_default();
                        report(
                            true,
                            "sqlite",
                            format!("{} ready (schema v{version})", config.store.db_path),
                        );
                    }
                    Err(err) => report(false, "sqlite", format!("integrity check failed: {err}")),
                },
                Err(err) => report(false, "sqlite", format!("cannot open database: {err}")),
            },
            Err(err) => report(false, "sqlite", format!("cannot prepare db dir: {err}")),
        }
    }

    let transport_name = build_transport().name();
    #[cfg(feature = "wa-live")]
    report(
        false,
        "transport",
        format!("{transport_name}: no audited upstream adapter linked"),
    );
    #[cfg(not(feature = "wa-live"))]
    report(
        true,
        "transport",
        format!("{transport_name}: offline mock (wa-live feature off)"),
    );

    report(
        true,
        "plugins",
        format!(
            "{} registered (dev-tools={})",
            khinne_plugins::registered_plugin_count(),
            cfg!(feature = "dev-tools")
        ),
    );
    report(true, "memory", format!("{:.1} MB RSS", read_rss_mb()));

    if failures > 0 {
        anyhow::bail!("{failures} doctor check(s) failed");
    }
    println!("all checks passed");
    Ok(())
}

fn pair_code(args: &[String]) -> anyhow::Result<()> {
    let phone = args
        .iter()
        .find(|arg| !arg.starts_with("--"))
        .ok_or_else(|| anyhow::anyhow!("usage: khinne pair-code <phone-digits>"))?;
    let transport = build_transport();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let code = runtime.block_on(transport.request_pairing_code(phone))?;
    println!("pairing code: {code}");
    Ok(())
}

fn pair_qr(args: &[String]) -> anyhow::Result<()> {
    let _ = args;
    let transport = build_transport();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let payload = runtime.block_on(transport.request_qr())?;
    let art = render_qr_unicode(&payload)?;
    println!("{art}");
    Ok(())
}

/// Render `payload` as a QR code using Unicode half blocks.
fn render_qr_unicode(payload: &str) -> anyhow::Result<String> {
    let code = qrcode::QrCode::new(payload.as_bytes())
        .map_err(|err| anyhow::anyhow!("QR generation failed: {err}"))?;
    let width = code.width();
    let colors = code.to_colors();
    let quiet = 2usize;
    let total = width + quiet * 2;

    let dark_at = |x: usize, y: usize| -> bool {
        if x < quiet || y < quiet || x >= quiet + width || y >= quiet + width {
            return false;
        }
        colors[(y - quiet) * width + (x - quiet)] == qrcode::Color::Dark
    };

    let mut out = String::new();
    let mut y = 0;
    while y < total {
        let mut row = String::new();
        for x in 0..total {
            let top = dark_at(x, y);
            let bottom = if y + 1 < total {
                dark_at(x, y + 1)
            } else {
                false
            };
            row.push(match (top, bottom) {
                (true, true) => '\u{2588}',
                (true, false) => '\u{2580}',
                (false, true) => '\u{2584}',
                (false, false) => ' ',
            });
        }
        out.push_str(row.trim_end());
        out.push('\n');
        y += 2;
    }
    Ok(out)
}

fn new_plugin(args: &[String]) -> anyhow::Result<()> {
    let positionals: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|arg| !arg.starts_with("--"))
        .collect();
    let (Some(category), Some(name)) = (positionals.first().copied(), positionals.get(1).copied())
    else {
        anyhow::bail!("usage: khinne new-plugin <category> <name>");
    };
    if !is_identifier(category) || !is_identifier(name) {
        anyhow::bail!("category and name must be non-empty [a-z0-9_]");
    }
    let command = name.replace('_', "-");
    let ident = name.replace('-', "_");
    let dir = PathBuf::from("plugins").join(category);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{name}.rs"));
    if path.exists() {
        anyhow::bail!("{} already exists", path.display());
    }
    let template = format!(
        "// Generated by `khinne new-plugin`. Move into crates/khinne-plugins/src/ \n\
         // and declare it with `mod` in the owning module.\n\
         use khinne_macros::khinne_plugin;\n\
         use khinne_plugin_api::Ctx;\n\
         use khinne_types::Reply;\n\n\
         #[khinne_plugin(\n\
         \x20   name = \"{command}\",\n\
         \x20   aliases = [],\n\
         \x20   category = \"{category}\",\n\
         \x20   description = \"TODO describe {command}\",\n\
         \x20   usage = \"!{command}\",\n\
         \x20   permission = \"user\",\n\
         \x20   scope = \"both\",\n\
         \x20   cooldown_ms = 1000,\n\
         \x20   energy_cost = 1,\n\
         \x20   timeout_ms = 3000\n\
         )]\n\
         async fn {ident}(ctx: &Ctx) -> Reply {{\n\
         \x20   let _ = ctx;\n\
         \x20   Reply::text(\"TODO: implement {command}\")\n\
         }}\n"
    );
    std::fs::write(&path, template)?;
    println!("created {}", path.display());
    println!("next: move it under crates/khinne-plugins/src/, add `mod`, then cargo check");
    Ok(())
}

fn is_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !value.chars().next().is_some_and(|c| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_renders_blocks() {
        let art = render_qr_unicode("khinne").expect("qr");
        assert!(art.contains('\u{2588}') || art.contains('\u{2580}') || art.contains('\u{2584}'));
        assert!(art.lines().count() > 3);
    }

    #[test]
    fn identifier_validation() {
        assert!(is_identifier("hello_world"));
        assert!(!is_identifier("1abc"));
        assert!(!is_identifier("Hello"));
        assert!(!is_identifier(""));
    }
}
