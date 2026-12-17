//! Core plugins: ping, menu, stats, owner, plugin-info.

use khinne_macros::khinne_plugin;
use khinne_plugin_api::{format_duration, Ctx};
use khinne_types::Reply;

#[khinne_plugin(
    name = "ping",
    aliases = ["p"],
    category = "core",
    description = "Health check; replies pong.",
    usage = "!ping",
    permission = "user",
    scope = "both",
    cooldown_ms = 1000,
    energy_cost = 1,
    timeout_ms = 2000
)]
async fn ping(ctx: &Ctx) -> Reply {
    Reply::text(ctx.tr("ping.pong"))
}

#[khinne_plugin(
    name = "menu",
    aliases = ["help", "m"],
    category = "core",
    description = "List every registered plugin.",
    usage = "!menu",
    permission = "user",
    scope = "both",
    cooldown_ms = 1500,
    energy_cost = 1,
    timeout_ms = 3000
)]
async fn menu(ctx: &Ctx) -> Reply {
    let mut lines = vec![ctx.tr("menu.title")];
    if ctx.metas.is_empty() {
        lines.push(ctx.tr("menu.empty"));
        return Reply::text(lines.join("\n"));
    }
    let prefix = ctx.prefix.clone();
    for (index, meta) in ctx.metas.iter().enumerate() {
        let entry = ctx.tr_args(
            "menu.entry",
            &[
                ("prefix", &prefix),
                ("command", meta.name),
                ("description", meta.description),
            ],
        );
        lines.push(format!("{}. {entry}", index + 1));
    }
    Reply::text(lines.join("\n"))
}

#[khinne_plugin(
    name = "stats",
    aliases = ["stat"],
    category = "core",
    description = "Show uptime, memory, latency and error counters.",
    usage = "!stats",
    permission = "user",
    scope = "both",
    cooldown_ms = 2000,
    energy_cost = 2,
    timeout_ms = 3000
)]
async fn stats(ctx: &Ctx) -> Reply {
    let metrics = ctx.control.metrics();
    let calls: u64 = metrics.iter().map(|m| m.calls).sum();
    let errors: u64 = metrics.iter().map(|m| m.errors).sum();
    let total_latency: u64 = metrics.iter().map(|m| m.total_latency_ms).sum();
    let avg_latency = if calls == 0 {
        0.0
    } else {
        total_latency as f64 / calls as f64
    };

    let uptime = format_duration(ctx.uptime);
    let rss = format!("{:.1}", ctx.memory_rss_mb);
    let plugins = ctx.metas.len().to_string();
    let calls_text = calls.to_string();
    let errors_text = errors.to_string();
    let latency_text = format!("{avg_latency:.2}");
    let guard = ctx.control.memory_guard_mb().to_string();

    let lines = [
        ctx.tr("stats.title"),
        ctx.tr_args("stats.uptime", &[("uptime", &uptime)]),
        ctx.tr_args("stats.rss", &[("rss_mb", &rss)]),
        ctx.tr_args("stats.plugins", &[("plugins", &plugins)]),
        ctx.tr_args("stats.calls", &[("calls", &calls_text)]),
        ctx.tr_args("stats.errors", &[("errors", &errors_text)]),
        ctx.tr_args("stats.latency", &[("latency_ms", &latency_text)]),
        ctx.tr_args("stats.guard", &[("guard_mb", &guard)]),
    ];
    Reply::text(lines.join("\n"))
}

#[khinne_plugin(
    name = "owner",
    aliases = ["ow"],
    category = "core",
    description = "Owner controls: maintenance, prefix, reload and status.",
    usage = "!owner <maintenance on|off|status|prefix <new>|reload>",
    permission = "owner",
    scope = "both",
    cooldown_ms = 0,
    energy_cost = 0,
    timeout_ms = 3000
)]
async fn owner(ctx: &Ctx) -> Reply {
    let args = ctx.args();
    let prefix = ctx.prefix.clone();
    let usage = || ctx.tr_args("owner.usage", &[("prefix", &prefix)]);
    let action = args.first().copied().unwrap_or("status");

    match action {
        "maintenance" | "mt" => match args.get(1).copied() {
            Some("on") => {
                ctx.control.set_maintenance(true);
                Reply::text(ctx.tr("owner.maintenance_on"))
            }
            Some("off") => {
                ctx.control.set_maintenance(false);
                Reply::text(ctx.tr("owner.maintenance_off"))
            }
            _ => Reply::text(status_line(ctx)),
        },
        "prefix" => match args.get(1).copied() {
            Some(next) if is_valid_prefix(next) => {
                ctx.control.set_prefix(next.to_owned());
                Reply::text(ctx.tr_args("owner.prefix_changed", &[("prefix", next)]))
            }
            _ => Reply::text(usage()),
        },
        "reload" | "rl" => match ctx.control.reload() {
            Ok(()) => Reply::text(ctx.tr("owner.reload_ok")),
            Err(error) => Reply::text(ctx.tr_args("owner.reload_failed", &[("error", &error)])),
        },
        "status" => Reply::text(status_line(ctx)),
        _ => Reply::text(usage()),
    }
}

fn status_line(ctx: &Ctx) -> String {
    let state = ctx.control.is_maintenance();
    let state_key = if state {
        "owner.state_on"
    } else {
        "owner.state_off"
    };
    let state_text = ctx.tr(state_key);
    let prefix = ctx.control.prefix();
    format!(
        "{}\n{}",
        ctx.tr_args("owner.maintenance_status", &[("state", &state_text)]),
        ctx.tr_args("owner.prefix_changed", &[("prefix", &prefix)]),
    )
}

fn is_valid_prefix(candidate: &str) -> bool {
    let len = candidate.chars().count();
    (1..=8).contains(&len) && !candidate.chars().any(char::is_whitespace)
}

#[khinne_plugin(
    name = "plugin-info",
    aliases = ["pi", "info"],
    category = "core",
    description = "Show metadata for one registered plugin.",
    usage = "!plugin-info <name>",
    permission = "user",
    scope = "both",
    cooldown_ms = 1000,
    energy_cost = 1,
    timeout_ms = 3000
)]
async fn plugin_info(ctx: &Ctx) -> Reply {
    let prefix = ctx.prefix.clone();
    let usage = || ctx.tr_args("plugin_info.usage", &[("prefix", &prefix)]);
    let Some(query) = ctx.args().first().copied() else {
        return Reply::text(usage());
    };
    let Some(meta) = ctx.metas.iter().find(|meta| meta.matches_command(query)) else {
        return Reply::text(ctx.tr_args("plugin_info.not_found", &[("name", query)]));
    };

    let aliases = if meta.aliases.is_empty() {
        ctx.tr("plugin_info.none")
    } else {
        meta.aliases.join(", ")
    };
    let cooldown = meta.cooldown_ms.to_string();
    let energy = meta.energy_cost.to_string();
    let timeout = meta.timeout_ms.to_string();
    let permission = meta.permission.as_str();
    let scope = meta.scope.as_str();

    let lines = vec![
        ctx.tr_args("plugin_info.title", &[("name", meta.name)]),
        ctx.tr_args("plugin_info.category", &[("category", meta.category)]),
        ctx.tr_args(
            "plugin_info.description",
            &[("description", meta.description)],
        ),
        ctx.tr_args("plugin_info.usage_line", &[("usage", meta.usage)]),
        ctx.tr_args("plugin_info.permission", &[("permission", permission)]),
        ctx.tr_args("plugin_info.scope", &[("scope", scope)]),
        ctx.tr_args("plugin_info.cooldown", &[("cooldown_ms", &cooldown)]),
        ctx.tr_args("plugin_info.energy", &[("energy_cost", &energy)]),
        ctx.tr_args("plugin_info.timeout", &[("timeout_ms", &timeout)]),
        ctx.tr_args("plugin_info.aliases", &[("aliases", &aliases)]),
    ];
    Reply::text(lines.join("\n"))
}
