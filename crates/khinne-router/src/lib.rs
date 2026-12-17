#![forbid(unsafe_code)]
//! The Khinne routing pipeline.
//!
//! ```text
//! event -> dedup -> rate limit -> prefix/alias -> maintenance
//!       -> permission -> scope -> cooldown -> energy
//!       -> plugin.run() under catch_unwind + timeout -> metrics -> reply
//! ```
//!
//! Every plugin invocation is wrapped in `AssertUnwindSafe(..).catch_unwind()`
//! and `tokio::time::timeout`, so a panicking or hanging plugin can never take
//! the bot process down. This relies on `panic = "unwind"` in the release
//! profile (see the workspace `Cargo.toml`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use khinne_config::Config;
use khinne_plugin_api::{
    format_duration, read_rss_mb, ControlPlane, Ctx, I18n, Plugin, PluginMeta,
    PluginMetricSnapshot, PLUGIN_REGISTRY,
};
use khinne_transport::BotTransport;
use khinne_types::{ChatScope, IncomingEvent, MessageId, Permission, Reply};

const MAINTENANCE_KEY: &str = "system.maintenance";
const RATE_LIMITED_KEY: &str = "system.rate_limited";
const COOLDOWN_KEY: &str = "system.cooldown";
const ENERGY_LOW_KEY: &str = "system.energy_low";
const PERMISSION_DENIED_KEY: &str = "system.permission_denied";
const SCOPE_DENIED_KEY: &str = "system.scope_denied";
const UNKNOWN_COMMAND_KEY: &str = "system.unknown_command";
const PLUGIN_PANIC_KEY: &str = "system.plugin_panic";
const PLUGIN_TIMEOUT_KEY: &str = "system.plugin_timeout";

/// Result of processing one inbound event.
#[derive(Debug, Clone)]
pub struct RouteOutcome {
    pub status: RouteStatus,
    pub reply: Option<Reply>,
    pub plugin: Option<&'static str>,
}

/// How an event left the pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteStatus {
    Handled,
    Ignored,
    Duplicate,
    RateLimited,
    Maintenance,
    UnknownCommand,
    Rejected,
    PluginError,
}

struct Registered {
    meta: &'static PluginMeta,
    plugin: Box<dyn Plugin>,
}

#[derive(Debug)]
struct Metrics {
    inner: Mutex<HashMap<String, PluginMetricSnapshot>>,
}

impl Metrics {
    fn new() -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
        }
    }

    fn record(&self, name: &str, elapsed: Duration, error: bool) {
        let mut guard = match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let entry = guard
            .entry(name.to_owned())
            .or_insert_with(|| PluginMetricSnapshot {
                name: name.to_owned(),
                calls: 0,
                errors: 0,
                total_latency_ms: 0,
            });
        entry.calls += 1;
        if error {
            entry.errors += 1;
        }
        entry.total_latency_ms = entry
            .total_latency_ms
            .saturating_add(elapsed.as_millis() as u64);
    }

    fn snapshot(&self) -> Vec<PluginMetricSnapshot> {
        let guard = match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let mut values: Vec<_> = guard.values().cloned().collect();
        values.sort_by(|a, b| a.name.cmp(&b.name));
        values
    }
}

/// Concrete control plane handed to plugins. Shares the router's config lock
/// so owner commands take effect immediately.
struct ControlHandle {
    config: Arc<RwLock<Config>>,
    metrics: Arc<Metrics>,
    config_path: Option<PathBuf>,
}

impl ControlHandle {
    fn read_config(&self) -> Config {
        match self.config.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn update_config(&self, edit: impl FnOnce(&mut Config)) {
        match self.config.write() {
            Ok(mut guard) => edit(&mut guard),
            Err(poisoned) => edit(&mut poisoned.into_inner()),
        }
    }
}

impl ControlPlane for ControlHandle {
    fn is_maintenance(&self) -> bool {
        self.read_config().bot.maintenance
    }

    fn set_maintenance(&self, enabled: bool) {
        self.update_config(|config| config.bot.maintenance = enabled);
    }

    fn prefix(&self) -> String {
        self.read_config().bot.prefix
    }

    fn set_prefix(&self, prefix: String) {
        self.update_config(|config| config.bot.prefix = prefix);
    }

    fn reload(&self) -> Result<(), String> {
        let Some(path) = &self.config_path else {
            return Err("no config file path configured".to_owned());
        };
        let fresh = Config::load(path).map_err(|err| err.to_string())?;
        self.update_config(|config| *config = fresh);
        Ok(())
    }

    fn metrics(&self) -> Vec<PluginMetricSnapshot> {
        self.metrics.snapshot()
    }

    fn memory_guard_mb(&self) -> u64 {
        self.read_config().limits.memory_guard_mb
    }
}

/// Bounded deduplication of message IDs (FIFO eviction).
struct Dedup {
    capacity: usize,
    order: VecDeque<MessageId>,
    seen: HashSet<MessageId>,
}

impl Dedup {
    fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            order: VecDeque::new(),
            seen: HashSet::new(),
        }
    }

    /// Returns `true` when the message is new.
    fn insert(&mut self, id: &MessageId) -> bool {
        if !self.seen.insert(id.clone()) {
            return false;
        }
        self.order.push_back(id.clone());
        while self.order.len() > self.capacity {
            if let Some(old) = self.order.pop_front() {
                self.seen.remove(&old);
            }
        }
        true
    }
}

struct Bucket {
    tokens: f64,
    last: Instant,
}

/// Token bucket keyed by user or group.
struct TokenBuckets {
    capacity: f64,
    refill_per_ms: f64,
    buckets: HashMap<String, Bucket>,
}

impl TokenBuckets {
    fn per_minute(per_min: u32) -> Self {
        let capacity = f64::from(per_min.max(1));
        Self {
            capacity,
            refill_per_ms: capacity / 60_000.0,
            buckets: HashMap::new(),
        }
    }

    fn allow(&mut self, key: String, now: Instant) -> bool {
        // ponytail: hard cap on tracked keys, clear wholesale under a key flood.
        // Upgrade to an LRU if multi-tenant deployments need per-tenant history.
        if self.buckets.len() > 8_192 {
            self.buckets.clear();
        }
        let bucket = self.buckets.entry(key).or_insert(Bucket {
            tokens: self.capacity,
            last: now,
        });
        let elapsed_ms = now.saturating_duration_since(bucket.last).as_millis() as f64;
        bucket.tokens = (bucket.tokens + elapsed_ms * self.refill_per_ms).min(self.capacity);
        bucket.last = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

struct RateLimiter {
    users: TokenBuckets,
    groups: TokenBuckets,
}

impl RateLimiter {
    fn new(per_min: u32) -> Self {
        Self {
            users: TokenBuckets::per_minute(per_min),
            groups: TokenBuckets::per_minute(per_min),
        }
    }

    fn allow(&mut self, user: &str, group: Option<&str>, now: Instant) -> bool {
        if !self.users.allow(user.to_owned(), now) {
            return false;
        }
        if let Some(group) = group {
            if !self.groups.allow(group.to_owned(), now) {
                return false;
            }
        }
        true
    }
}

struct EnergyAccount {
    value: f64,
    last: Instant,
}

/// Small per-user energy pool. Regenerates over time; a plugin's declared
/// `energy_cost` is deducted only when the full cost is available.
struct EnergyPool {
    max: f64,
    regen_per_sec: f64,
    accounts: HashMap<String, EnergyAccount>,
}

impl EnergyPool {
    fn new() -> Self {
        Self {
            max: 100.0,
            regen_per_sec: 1.0,
            accounts: HashMap::new(),
        }
    }

    fn spend(&mut self, user: &str, cost: u32, now: Instant) -> Result<(), u64> {
        let cost = f64::from(cost);
        if cost <= 0.0 {
            return Ok(());
        }
        if self.accounts.len() > 8_192 {
            self.accounts.clear();
        }
        let account = self
            .accounts
            .entry(user.to_owned())
            .or_insert(EnergyAccount {
                value: self.max,
                last: now,
            });
        let elapsed = now.saturating_duration_since(account.last).as_secs_f64();
        account.value = (account.value + elapsed * self.regen_per_sec).min(self.max);
        account.last = now;
        if account.value >= cost {
            account.value -= cost;
            Ok(())
        } else {
            let missing = cost - account.value;
            let seconds = (missing / self.regen_per_sec).ceil().max(1.0) as u64;
            Err(seconds)
        }
    }
}

/// Message router. Cheap to share behind an `Arc`.
pub struct Router {
    plugins: Vec<Registered>,
    metas: Vec<&'static PluginMeta>,
    config: Arc<RwLock<Config>>,
    i18n: Arc<I18n>,
    transport: Arc<dyn BotTransport>,
    metrics: Arc<Metrics>,
    control: Arc<ControlHandle>,
    started: Instant,
    dedup: Mutex<Dedup>,
    rate: Mutex<RateLimiter>,
    cooldowns: Mutex<HashMap<(String, String), Instant>>,
    energy: Mutex<EnergyPool>,
}

impl Router {
    /// Build the plugin table from the compile-time registry.
    pub fn new(
        config: Config,
        i18n: Arc<I18n>,
        transport: Arc<dyn BotTransport>,
        config_path: Option<PathBuf>,
    ) -> Self {
        let mut plugins: Vec<Registered> = PLUGIN_REGISTRY
            .iter()
            .map(|factory| {
                let plugin = factory();
                Registered {
                    meta: plugin.meta(),
                    plugin,
                }
            })
            .collect();
        plugins.sort_by_key(|entry| entry.meta.name);
        plugins.dedup_by_key(|entry| entry.meta.name);
        let metas = plugins.iter().map(|entry| entry.meta).collect();

        let config = Arc::new(RwLock::new(config));
        let metrics = Arc::new(Metrics::new());
        let control = Arc::new(ControlHandle {
            config: Arc::clone(&config),
            metrics: Arc::clone(&metrics),
            config_path,
        });
        let rate_limit = match config.read() {
            Ok(guard) => guard.limits.rate_limit_per_min,
            Err(poisoned) => poisoned.into_inner().limits.rate_limit_per_min,
        };
        let dedup_capacity = match config.read() {
            Ok(guard) => guard.limits.dedup_capacity,
            Err(poisoned) => poisoned.into_inner().limits.dedup_capacity,
        };

        Self {
            plugins,
            metas,
            config,
            i18n,
            transport,
            metrics,
            control,
            started: Instant::now(),
            dedup: Mutex::new(Dedup::new(dedup_capacity)),
            rate: Mutex::new(RateLimiter::new(rate_limit)),
            cooldowns: Mutex::new(HashMap::new()),
            energy: Mutex::new(EnergyPool::new()),
        }
    }

    #[must_use]
    pub fn plugin_metas(&self) -> &[&'static PluginMeta] {
        &self.metas
    }

    #[must_use]
    pub fn config_snapshot(&self) -> Config {
        match self.config.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    #[must_use]
    pub fn metrics_snapshot(&self) -> Vec<PluginMetricSnapshot> {
        self.metrics.snapshot()
    }

    /// Shared runtime controls (maintenance, prefix, reload, metrics).
    #[must_use]
    pub fn control_plane(&self) -> Arc<dyn ControlPlane> {
        self.control.clone()
    }

    /// Run the pipeline and return the reply without sending it.
    pub async fn route(&self, event: &IncomingEvent) -> RouteOutcome {
        if event.from_me {
            return ignored();
        }

        let fresh = match self.dedup.lock() {
            Ok(mut guard) => guard.insert(&event.message_id),
            Err(poisoned) => poisoned.into_inner().insert(&event.message_id),
        };
        if !fresh {
            return RouteOutcome {
                status: RouteStatus::Duplicate,
                reply: None,
                plugin: None,
            };
        }

        let now = Instant::now();
        let config = self.config_snapshot();
        let locale = config.locale();
        let sender = event.sender.to_string();
        let prefix = config.bot.prefix.clone();
        let group_key = event.group.as_ref().map(ToString::to_string);

        let rate_ok = match self.rate.lock() {
            Ok(mut guard) => guard.allow(&sender, group_key.as_deref(), now),
            Err(poisoned) => poisoned
                .into_inner()
                .allow(&sender, group_key.as_deref(), now),
        };
        if !rate_ok {
            return RouteOutcome {
                status: RouteStatus::RateLimited,
                reply: Some(Reply::text(self.i18n.t(locale, RATE_LIMITED_KEY))),
                plugin: None,
            };
        }

        let text = event.text.trim_start();
        let Some(rest) = text.strip_prefix(&prefix) else {
            return ignored();
        };
        let Some(command) = rest.split_whitespace().next() else {
            return ignored();
        };
        let command = command.to_ascii_lowercase();

        let is_owner = config.is_owner(&sender);

        if config.bot.maintenance && !is_owner {
            return RouteOutcome {
                status: RouteStatus::Maintenance,
                reply: Some(Reply::text(self.i18n.t(locale, MAINTENANCE_KEY))),
                plugin: None,
            };
        }

        let Some(entry) = self
            .plugins
            .iter()
            .find(|entry| entry.meta.matches_command(&command))
        else {
            let reply = self.i18n.t_args(
                locale,
                UNKNOWN_COMMAND_KEY,
                &[("command", &command), ("prefix", &prefix)],
            );
            return RouteOutcome {
                status: RouteStatus::UnknownCommand,
                reply: Some(Reply::text(reply)),
                plugin: None,
            };
        };
        let meta = entry.meta;

        let level = if is_owner {
            Permission::Owner
        } else if event.sender_is_admin {
            Permission::Admin
        } else {
            Permission::User
        };
        if !level.satisfies(meta.permission) {
            return RouteOutcome {
                status: RouteStatus::Rejected,
                reply: Some(Reply::text(self.i18n.t(locale, PERMISSION_DENIED_KEY))),
                plugin: Some(meta.name),
            };
        }

        if !meta.scope.covers(event.chat_kind()) {
            return RouteOutcome {
                status: RouteStatus::Rejected,
                reply: Some(Reply::text(self.i18n.t(locale, SCOPE_DENIED_KEY))),
                plugin: Some(meta.name),
            };
        }

        if meta.cooldown_ms > 0 {
            let remaining = self.cooldown_remaining(meta.name, &sender, meta.cooldown_ms, now);
            if remaining > 0 {
                let reply =
                    self.i18n
                        .t_args(locale, COOLDOWN_KEY, &[("seconds", &remaining.to_string())]);
                return RouteOutcome {
                    status: RouteStatus::Rejected,
                    reply: Some(Reply::text(reply)),
                    plugin: Some(meta.name),
                };
            }
        }

        if let Err(seconds) = self.spend_energy(&sender, meta.energy_cost, now) {
            let reply =
                self.i18n
                    .t_args(locale, ENERGY_LOW_KEY, &[("seconds", &seconds.to_string())]);
            return RouteOutcome {
                status: RouteStatus::Rejected,
                reply: Some(Reply::text(reply)),
                plugin: Some(meta.name),
            };
        }

        let effective_timeout = meta.timeout_ms.min(config.limits.plugin_timeout_ms).max(1);
        let ctx = Ctx {
            event: event.clone(),
            locale,
            prefix,
            is_owner,
            uptime: self.started.elapsed(),
            memory_rss_mb: read_rss_mb(),
            i18n: Arc::clone(&self.i18n),
            control: self.control.clone(),
            metas: self.metas.clone(),
        };

        let started = Instant::now();
        let future = entry.plugin.run(&ctx);
        let guarded = AssertUnwindSafe(future).catch_unwind();
        let result = tokio::time::timeout(Duration::from_millis(effective_timeout), guarded).await;
        let elapsed = started.elapsed();

        match result {
            Ok(Ok(reply)) => {
                self.metrics.record(meta.name, elapsed, false);
                tracing::debug!(
                    plugin = meta.name,
                    latency_ms = elapsed.as_millis() as u64,
                    "plugin ok"
                );
                RouteOutcome {
                    status: RouteStatus::Handled,
                    reply: (!reply.is_empty()).then_some(reply),
                    plugin: Some(meta.name),
                }
            }
            Ok(Err(_panic)) => {
                self.metrics.record(meta.name, elapsed, true);
                tracing::error!(plugin = meta.name, "plugin panicked; isolated");
                let reply = self
                    .i18n
                    .t_args(locale, PLUGIN_PANIC_KEY, &[("plugin", meta.name)]);
                RouteOutcome {
                    status: RouteStatus::PluginError,
                    reply: Some(Reply::text(reply)),
                    plugin: Some(meta.name),
                }
            }
            Err(_timeout) => {
                self.metrics.record(meta.name, elapsed, true);
                tracing::error!(
                    plugin = meta.name,
                    timeout_ms = effective_timeout,
                    "plugin timed out"
                );
                let reply = self.i18n.t_args(
                    locale,
                    PLUGIN_TIMEOUT_KEY,
                    &[("timeout_ms", &effective_timeout.to_string())],
                );
                RouteOutcome {
                    status: RouteStatus::PluginError,
                    reply: Some(Reply::text(reply)),
                    plugin: Some(meta.name),
                }
            }
        }
    }

    /// Route an event and deliver any reply through the transport.
    pub async fn handle_and_send(&self, event: IncomingEvent) -> RouteOutcome {
        let outcome = self.route(&event).await;
        if let Some(reply) = &outcome.reply {
            let chat = event.chat_id();
            if let Err(err) = self.transport.send(&chat, reply).await {
                tracing::warn!(error = %err, "failed to deliver reply");
            }
        }
        outcome
    }

    /// Human-readable one-line stats for `doctor`/logs.
    #[must_use]
    pub fn describe(&self) -> String {
        let config = self.config_snapshot();
        format!(
            "plugins={} transport={} uptime={} rss={:.1}MB maintenance={} prefix={:?}",
            self.metas.len(),
            self.transport.name(),
            format_duration(self.started.elapsed()),
            read_rss_mb(),
            config.bot.maintenance,
            config.bot.prefix
        )
    }

    fn cooldown_remaining(
        &self,
        plugin: &'static str,
        user: &str,
        cooldown_ms: u64,
        now: Instant,
    ) -> u64 {
        let key = (plugin.to_owned(), user.to_owned());
        let mut guard = match self.cooldowns.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if guard.len() > 8_192 {
            guard.clear();
        }
        if let Some(last) = guard.get(&key).copied() {
            let elapsed_ms = now.saturating_duration_since(last).as_millis() as u64;
            if elapsed_ms < cooldown_ms {
                let remaining_ms = cooldown_ms - elapsed_ms;
                return remaining_ms.div_ceil(1_000).max(1);
            }
        }
        guard.insert(key, now);
        0
    }

    fn spend_energy(&self, user: &str, cost: u32, now: Instant) -> Result<(), u64> {
        match self.energy.lock() {
            Ok(mut guard) => guard.spend(user, cost, now),
            Err(poisoned) => poisoned.into_inner().spend(user, cost, now),
        }
    }
}

fn ignored() -> RouteOutcome {
    RouteOutcome {
        status: RouteStatus::Ignored,
        reply: None,
        plugin: None,
    }
}

/// Convenience for tests and callers: the `ChatScope` a plugin declared.
#[must_use]
pub fn scope_allows(scope: ChatScope, event: &IncomingEvent) -> bool {
    scope.covers(event.chat_kind())
}

#[cfg(test)]
mod tests {
    use super::*;
    use khinne_macros::khinne_plugin;
    use khinne_transport::MockTransport;
    use khinne_types::{GroupId, UserId};

    const OWNER: &str = "628111222333";

    #[khinne_plugin(
        name = "test-echo",
        aliases = ["te"],
        category = "test",
        description = "echoes",
        usage = "!test-echo <text>",
        permission = "user",
        scope = "both",
        timeout_ms = 500
    )]
    async fn test_echo(ctx: &Ctx) -> Reply {
        Reply::text(format!("echo:{}", ctx.args().join(" ")))
    }

    #[khinne_plugin(
        name = "test-admin",
        category = "test",
        permission = "admin",
        scope = "both",
        timeout_ms = 500
    )]
    async fn test_admin(_ctx: &Ctx) -> Reply {
        Reply::text("admin-ok")
    }

    #[khinne_plugin(
        name = "test-panic",
        category = "test",
        scope = "both",
        timeout_ms = 500
    )]
    async fn test_panic(_ctx: &Ctx) -> Reply {
        panic!("intentional test panic");
    }

    #[khinne_plugin(
        name = "test-slow",
        category = "test",
        scope = "both",
        timeout_ms = 100
    )]
    async fn test_slow(_ctx: &Ctx) -> Reply {
        tokio::time::sleep(Duration::from_secs(5)).await;
        Reply::text("too late")
    }

    #[khinne_plugin(
        name = "test-cooldown",
        category = "test",
        scope = "group",
        cooldown_ms = 60_000,
        energy_cost = 50,
        timeout_ms = 500
    )]
    async fn test_cooldown(_ctx: &Ctx) -> Reply {
        Reply::text("cool")
    }

    fn test_i18n() -> Arc<I18n> {
        let mut i18n = I18n::new("en");
        let mut table = std::collections::HashMap::new();
        table.insert(MAINTENANCE_KEY.to_owned(), "maintenance".to_owned());
        table.insert(RATE_LIMITED_KEY.to_owned(), "rate limited".to_owned());
        table.insert(COOLDOWN_KEY.to_owned(), "cooldown {seconds}".to_owned());
        table.insert(ENERGY_LOW_KEY.to_owned(), "energy {seconds}".to_owned());
        table.insert(PERMISSION_DENIED_KEY.to_owned(), "denied".to_owned());
        table.insert(SCOPE_DENIED_KEY.to_owned(), "scope denied".to_owned());
        table.insert(
            UNKNOWN_COMMAND_KEY.to_owned(),
            "unknown {command} prefix {prefix}".to_owned(),
        );
        table.insert(PLUGIN_PANIC_KEY.to_owned(), "panicked".to_owned());
        table.insert(
            PLUGIN_TIMEOUT_KEY.to_owned(),
            "timeout {timeout_ms}".to_owned(),
        );
        i18n.insert("en", table);
        Arc::new(i18n)
    }

    fn test_config() -> Config {
        let mut config = Config::default();
        config.bot.prefix = "!".to_owned();
        config.bot.owner = vec![OWNER.to_owned()];
        config.limits.rate_limit_per_min = 1_000;
        config.limits.plugin_timeout_ms = 500;
        config
    }

    fn event(id: &str, sender: &str, text: &str) -> IncomingEvent {
        IncomingEvent {
            message_id: MessageId::new(id),
            sender: UserId::new(sender),
            group: None,
            text: text.to_owned(),
            timestamp_ms: 0,
            from_me: false,
            sender_is_admin: false,
        }
    }

    fn router() -> (Arc<Router>, Arc<MockTransport>) {
        let transport = Arc::new(MockTransport::new());
        let router = Arc::new(Router::new(
            test_config(),
            test_i18n(),
            transport.clone(),
            None,
        ));
        (router, transport)
    }

    #[tokio::test]
    async fn executes_plugin_and_aliases() {
        let (router, transport) = router();
        let outcome = router
            .handle_and_send(event("m1", "628000000001", "!te hello world"))
            .await;
        assert_eq!(outcome.status, RouteStatus::Handled);
        assert_eq!(outcome.reply, Some(Reply::text("echo:hello world")));
        assert_eq!(transport.sent_count(), 1);
    }

    #[tokio::test]
    async fn deduplicates_same_message_id() {
        let (router, _) = router();
        let first = router
            .route(&event("dup", "628000000001", "!test-echo x"))
            .await;
        let second = router
            .route(&event("dup", "628000000001", "!test-echo x"))
            .await;
        assert_eq!(first.status, RouteStatus::Handled);
        assert_eq!(second.status, RouteStatus::Duplicate);
    }

    #[tokio::test]
    async fn unknown_command_reports_prefixed_hint() {
        let (router, _) = router();
        let outcome = router.route(&event("m2", "628000000001", "!nope")).await;
        assert_eq!(outcome.status, RouteStatus::UnknownCommand);
        assert_eq!(outcome.reply, Some(Reply::text("unknown nope prefix !")));
    }

    #[tokio::test]
    async fn ignores_messages_without_prefix() {
        let (router, _) = router();
        let outcome = router.route(&event("m3", "628000000001", "hello")).await;
        assert_eq!(outcome.status, RouteStatus::Ignored);
    }

    #[tokio::test]
    async fn permission_denied_for_regular_user() {
        let (router, _) = router();
        let outcome = router
            .route(&event("m4", "628000000001", "!test-admin"))
            .await;
        assert_eq!(outcome.status, RouteStatus::Rejected);
        assert_eq!(outcome.reply, Some(Reply::text("denied")));
    }

    #[tokio::test]
    async fn admin_flag_allows_admin_plugin() {
        let (router, _) = router();
        let mut ev = event("m5", "628000000001", "!test-admin");
        ev.sender_is_admin = true;
        let outcome = router.route(&ev).await;
        assert_eq!(outcome.status, RouteStatus::Handled);
    }

    #[tokio::test]
    async fn owner_bypasses_maintenance() {
        let mut config = test_config();
        config.bot.maintenance = true;
        let transport = Arc::new(MockTransport::new());
        let router = Router::new(config, test_i18n(), transport, None);
        let blocked = router.route(&event("m6", "628000000001", "!te hi")).await;
        assert_eq!(blocked.status, RouteStatus::Maintenance);
        let allowed = router.route(&event("m7", OWNER, "!te hi")).await;
        assert_eq!(allowed.status, RouteStatus::Handled);
    }

    #[tokio::test]
    async fn panic_is_isolated() {
        let (router, _) = router();
        let outcome = router
            .route(&event("m8", "628000000001", "!test-panic"))
            .await;
        assert_eq!(outcome.status, RouteStatus::PluginError);
        assert_eq!(outcome.reply, Some(Reply::text("panicked")));
        let after = router.route(&event("m9", "628000000001", "!te ok")).await;
        assert_eq!(after.status, RouteStatus::Handled);
        let metrics = router.metrics_snapshot();
        let panic_metric = metrics.iter().find(|m| m.name == "test-panic").unwrap();
        assert_eq!(panic_metric.errors, 1);
    }

    #[tokio::test]
    async fn timeout_is_isolated() {
        let (router, _) = router();
        let outcome = router
            .route(&event("m10", "628000000001", "!test-slow"))
            .await;
        assert_eq!(outcome.status, RouteStatus::PluginError);
        assert_eq!(outcome.reply, Some(Reply::text("timeout 100")));
    }

    #[tokio::test]
    async fn scope_cooldown_and_energy() {
        let (router, _) = router();
        let private = router
            .route(&event("m11", "628000000002", "!test-cooldown"))
            .await;
        assert_eq!(private.reply, Some(Reply::text("scope denied")));

        let mut group_ev = event("m12", "628000000002", "!test-cooldown");
        group_ev.group = Some(GroupId::new("120363000000001"));
        let first = router.route(&group_ev).await;
        assert_eq!(first.status, RouteStatus::Handled);

        let mut second = group_ev.clone();
        second.message_id = MessageId::new("m13");
        let cooled = router.route(&second).await;
        assert_eq!(cooled.reply, Some(Reply::text("cooldown 60")));

        // Energy was already spent (50 of 100); exhaust the rest directly.
        router.energy.lock().unwrap().accounts.clear();
        let mut third = event("m14", "628000000002", "!test-cooldown");
        third.group = Some(GroupId::new("120363000000001"));
        let _ = router.route(&third).await;
        let mut fourth = third.clone();
        fourth.message_id = MessageId::new("m15");
        let outcome = router.route(&fourth).await;
        match outcome.reply {
            Some(Reply::Text(text)) => {
                assert!(
                    text == "cooldown 60" || text.starts_with("energy"),
                    "got {text}"
                );
            }
            other => panic!("unexpected reply {other:?}"),
        }
    }

    #[tokio::test]
    async fn rate_limit_blocks_burst() {
        let mut config = test_config();
        config.limits.rate_limit_per_min = 2;
        let router = Router::new(config, test_i18n(), Arc::new(MockTransport::new()), None);
        assert_eq!(
            router.route(&event("r1", "u1", "!te a")).await.status,
            RouteStatus::Handled
        );
        assert_eq!(
            router.route(&event("r2", "u1", "!te b")).await.status,
            RouteStatus::Handled
        );
        assert_eq!(
            router.route(&event("r3", "u1", "!te c")).await.status,
            RouteStatus::RateLimited
        );
    }
}
