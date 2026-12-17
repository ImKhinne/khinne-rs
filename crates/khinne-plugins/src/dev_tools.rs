//! Development-only plugins. Enabled with the `dev-tools` feature.

use khinne_macros::khinne_plugin;
use khinne_plugin_api::Ctx;
use khinne_types::Reply;

/// Intentionally panics. The router must isolate it and keep serving other
/// commands; this is the proof that `catch_unwind` isolation works in release
/// and debug builds.
#[khinne_plugin(
    name = "panic-test",
    aliases = ["pt"],
    category = "dev",
    description = "Intentionally panics to prove plugin isolation.",
    usage = "!panic-test",
    permission = "owner",
    scope = "both",
    cooldown_ms = 0,
    energy_cost = 0,
    timeout_ms = 2000
)]
async fn panic_test(_ctx: &Ctx) -> Reply {
    panic!("khinne panic-test: intentional panic for isolation check");
}
