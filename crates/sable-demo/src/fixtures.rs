use std::fmt;

use sable::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RegionChoice {
    pub id: String,
    pub label: String,
    pub matched_indices: Vec<usize>,
}

impl ModalItem for RegionChoice {
    type Key = String;

    fn item_key(&self) -> String {
        self.id.clone()
    }

    fn yank_item(&self) -> YankPayload {
        YankPayload::inline(self.id.clone())
    }

    fn search_haystack(&self) -> String {
        format!("{} {}", self.id, self.label).to_lowercase()
    }
}

const REGIONS: &[(&str, &str)] = &[
    ("us-east-1", "us-east-1 (Virginia)"),
    ("us-west-2", "us-west-2 (Oregon)"),
    ("eu-west-1", "eu-west-1 (Dublin)"),
    ("eu-central-1", "eu-central-1 (Frankfurt)"),
    ("ap-south-1", "ap-south-1 (Mumbai)"),
    ("ap-northeast-1", "ap-northeast-1 (Tokyo)"),
    ("ca-central-1", "ca-central-1 (Montreal)"),
    ("sa-east-1", "sa-east-1 (Sao Paulo)"),
    ("me-central-1", "me-central-1 (UAE)"),
];

pub fn filter_regions(query: &str) -> Vec<RegionChoice> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return REGIONS
            .iter()
            .map(|(id, label)| RegionChoice {
                id: (*id).to_owned(),
                label: (*label).to_owned(),
                matched_indices: Vec::new(),
            })
            .collect();
    }
    REGIONS
        .iter()
        .filter_map(|(id, label)| {
            let indices = sable_match(label, &q)?;
            Some(RegionChoice {
                id: (*id).to_owned(),
                label: (*label).to_owned(),
                matched_indices: indices,
            })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum AppScreen {
    Triage,
    Configurator,
    Observability,
    Review,
}

impl fmt::Display for AppScreen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Triage => f.write_str("Triage"),
            Self::Configurator => f.write_str("Configurator"),
            Self::Observability => f.write_str("Observability"),
            Self::Review => f.write_str("Review"),
        }
    }
}

impl AppScreen {
    pub const ALL: [Self; 4] = [
        Self::Triage,
        Self::Configurator,
        Self::Observability,
        Self::Review,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Triage => "triage",
            Self::Configurator => "form",
            Self::Observability => "obs",
            Self::Review => "review",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Triage => "1 · PR & Deploy Triage",
            Self::Configurator => "2 · Service Config Form",
            Self::Observability => "3 · Observability Grid",
            Self::Review => "4 · Rapid Review",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Triage => Self::Configurator,
            Self::Configurator => Self::Observability,
            Self::Observability => Self::Review,
            Self::Review => Self::Triage,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Triage => Self::Review,
            Self::Configurator => Self::Triage,
            Self::Observability => Self::Configurator,
            Self::Review => Self::Observability,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TriageItem {
    pub id: String,
    pub branch: String,
    pub title: String,
    pub service: String,
    pub cluster: String,
    pub status: &'static str,
    pub tone: SableTone,
    pub approved: bool,
    pub age: &'static str,
    pub age_mins: u32,
    pub diff: String,
    pub spec: Value,
}

impl TriageItem {
    pub fn cell_value(&self, col: usize) -> String {
        match col {
            0 => self.id.clone(),
            1 => self.title.clone(),
            2 => self.service.clone(),
            3 => self.status.to_owned(),
            4 => self.age.to_owned(),
            _ => self.branch.clone(),
        }
    }

    pub const COLUMN_NAMES: [&'static str; 5] = ["PR", "Title", "Service", "Gate", "Age"];
    pub const COLUMN_KEYS: [&'static str; 5] = ["pr", "title", "service", "status", "age"];
}

#[derive(Clone, Debug)]
pub struct EnvVarRow {
    pub key: String,
    pub value: String,
}

#[derive(Clone, Debug)]
pub struct ServiceNodeCard {
    pub id: &'static str,
    pub name: &'static str,
    pub status: &'static str,
    pub tone: SableTone,
    pub latency_ms: Vec<f32>,
    pub cpu_pct: f32,
    pub replicas: &'static str,
    pub restarts: usize,
}

#[derive(Clone, Debug)]
pub struct ObsLogRow {
    pub id: String,
    pub time: &'static str,
    pub level: LogLevel,
    pub service: &'static str,
    pub message: String,
}

impl ObsLogRow {
    pub fn cell_value(&self, col: usize) -> String {
        match col {
            0 => self.time.to_owned(),
            1 => format!("{:?}", self.level).to_uppercase(),
            2 => self.service.to_owned(),
            _ => self.message.clone(),
        }
    }

    pub const COLUMN_NAMES: [&'static str; 4] = ["Time", "Level", "Service", "Event"];
}

#[allow(clippy::too_many_arguments)]
fn mk_pr(
    id: &str,
    branch: &str,
    title: &str,
    service: &str,
    cluster: &str,
    status: &'static str,
    tone: SableTone,
    approved: bool,
    age: &'static str,
    age_mins: u32,
    diff: &str,
    spec: Value,
) -> TriageItem {
    TriageItem {
        id: id.into(),
        branch: branch.into(),
        title: title.into(),
        service: service.into(),
        cluster: cluster.into(),
        status,
        tone,
        approved,
        age,
        age_mins,
        diff: diff.into(),
        spec,
    }
}

pub fn initial_triage_items() -> Vec<TriageItem> {
    let mut items = vec![
        mk_pr(
            "PR-418",
            "feat/edge-rate-limit",
            "Enforce token-bucket rate limit at gateway",
            "gateway-api",
            "us-east-prod",
            "Ready",
            SableTone::Success,
            true,
            "14m",
            14,
            "--- a/src/limit.rs
+++ b/src/limit.rs
@@ -18,3 +18,5 @@ pub fn check(req: &Req) -> Verdict {
-    Verdict::Allow
+    let quota = bucket_for(req.tenant_id);
+    quota.consume(1)
 }",
            json!({
                "id": "PR-418",
                "service": "gateway-api",
                "cluster": "us-east-prod",
                "checks": { "clippy": "pass", "proptest": "pass", "canary": "ready" },
                "replicas": 4
            }),
        ),
        mk_pr(
            "PR-419",
            "fix/worker-lease-renew",
            "Renew queue lease before long batch checkpoint",
            "queue-worker",
            "us-east-prod",
            "Failing CI",
            SableTone::Danger,
            false,
            "31m",
            31,
            "--- a/src/lease.rs
+++ b/src/lease.rs
@@ -42,4 +42,5 @@ async fn step(job: &Job) {
-    let ttl = Duration::from_secs(15);
+    let ttl = Duration::from_secs(45);
+    renew_every(ttl / 3).await;
 }",
            json!({
                "id": "PR-419",
                "service": "queue-worker",
                "cluster": "us-east-prod",
                "checks": { "clippy": "pass", "lease_timeout_test": "fail" },
                "replicas": 6
            }),
        ),
        mk_pr(
            "PR-421",
            "refactor/auth-jwks-cache",
            "Refresh JWKS keys asynchronously ahead of expiry",
            "auth-edge",
            "eu-west-stage",
            "Needs Review",
            SableTone::Warning,
            false,
            "1h",
            60,
            "--- a/src/jwks.rs
+++ b/src/jwks.rs
@@ -9,3 +9,4 @@ pub struct KeyCache {
     ttl_secs: u64,
+    prefetch_ratio: f32,
 }",
            json!({
                "id": "PR-421",
                "service": "auth-edge",
                "cluster": "eu-west-stage",
                "checks": { "clippy": "pass", "proptest": "pass" },
                "replicas": 2
            }),
        ),
        mk_pr(
            "PR-424",
            "ops/billing-index-concurrent",
            "Build ledger composite index concurrently",
            "ledger-db",
            "us-east-prod",
            "Needs Review",
            SableTone::Info,
            false,
            "2h",
            120,
            "--- a/migrations/044.sql
+++ b/migrations/044.sql
@@ -1,2 +1,3 @@
+-- migrate:no-transaction
+CREATE INDEX CONCURRENTLY idx_ledger_tenant_ts ON ledger (tenant_id, created_at);",
            json!({
                "id": "PR-424",
                "service": "ledger-db",
                "cluster": "us-east-prod",
                "checks": { "sql_lint": "pass", "dry_run": "pass" },
                "lock_risk": "none"
            }),
        ),
        mk_pr(
            "PR-425",
            "fix/cache-evict-race",
            "Guard shard eviction against generation wrap",
            "cache-cluster",
            "eu-west-stage",
            "Failing CI",
            SableTone::Danger,
            false,
            "3h",
            180,
            "--- a/src/shard.rs
+++ b/src/shard.rs
@@ -77,3 +77,3 @@ fn evict(&mut self, gen: u64) {
-    if self.gen < gen {
+    if self.gen.wrapping_sub(gen) > (u64::MAX / 2) {",
            json!({
                "id": "PR-425",
                "service": "cache-cluster",
                "cluster": "eu-west-stage",
                "checks": { "miri": "fail", "proptest": "pass" },
                "replicas": 3
            }),
        ),
    ];

    type ExtraPrRow = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        SableTone,
        bool,
        &'static str,
        u32,
    );
    let extra: &[ExtraPrRow] = &[
        (
            "PR-426",
            "feat/grpc-keepalive",
            "Enable HTTP/2 keepalive pings on edge proxy",
            "gateway-api",
            "us-east-prod",
            "Ready",
            SableTone::Success,
            true,
            "4h",
            240,
        ),
        (
            "PR-427",
            "fix/dlq-backoff",
            "Cap dead-letter exponential backoff at 120s",
            "queue-worker",
            "us-east-prod",
            "Needs Review",
            SableTone::Warning,
            false,
            "4h",
            255,
        ),
        (
            "PR-428",
            "perf/jwt-ed25519",
            "Batch Ed25519 signature verification in auth",
            "auth-edge",
            "eu-west-stage",
            "Ready",
            SableTone::Success,
            true,
            "5h",
            300,
        ),
        (
            "PR-429",
            "ops/wal-archive-zstd",
            "Compress WAL archive segments with zstd level 3",
            "ledger-db",
            "us-east-prod",
            "Needs Review",
            SableTone::Info,
            false,
            "5h",
            320,
        ),
        (
            "PR-430",
            "fix/slot-migration-eof",
            "Handle EOF during live hash-slot rebalance",
            "cache-cluster",
            "eu-west-stage",
            "Failing CI",
            SableTone::Danger,
            false,
            "6h",
            360,
        ),
        (
            "PR-431",
            "feat/trace-baggage",
            "Propagate W3C baggage headers to event bus",
            "event-bus",
            "us-east-prod",
            "Ready",
            SableTone::Success,
            true,
            "7h",
            420,
        ),
        (
            "PR-432",
            "fix/cors-preflight",
            "Preserve Vary: Origin on cached preflight responses",
            "gateway-api",
            "eu-west-stage",
            "Needs Review",
            SableTone::Warning,
            false,
            "8h",
            480,
        ),
        (
            "PR-433",
            "refactor/worker-shutdown",
            "Drain in-flight tasks before SIGTERM exit",
            "queue-worker",
            "us-east-prod",
            "Ready",
            SableTone::Success,
            true,
            "9h",
            540,
        ),
        (
            "PR-434",
            "fix/session-revocation",
            "Broadcast token revocation across regional caches",
            "auth-edge",
            "us-east-prod",
            "Failing CI",
            SableTone::Danger,
            false,
            "11h",
            660,
        ),
        (
            "PR-435",
            "ops/vacuum-freeze",
            "Tune autovacuum freeze min age for ledger shards",
            "ledger-db",
            "us-east-prod",
            "Ready",
            SableTone::Success,
            true,
            "12h",
            720,
        ),
        (
            "PR-436",
            "perf/bloom-negative",
            "Add Bloom filter for negative cache lookups",
            "cache-cluster",
            "us-east-prod",
            "Needs Review",
            SableTone::Info,
            false,
            "14h",
            840,
        ),
        (
            "PR-437",
            "feat/schema-registry",
            "Validate Avro envelope versions on publish",
            "event-bus",
            "eu-west-stage",
            "Needs Review",
            SableTone::Warning,
            false,
            "16h",
            960,
        ),
        (
            "PR-438",
            "fix/tls-ocsp-staple",
            "Retry OCSP stapling refresh on transient 503",
            "gateway-api",
            "us-east-prod",
            "Ready",
            SableTone::Success,
            true,
            "18h",
            1080,
        ),
        (
            "PR-439",
            "ops/canary-budget",
            "Tighten canary error budget threshold to 0.15%",
            "queue-worker",
            "eu-west-stage",
            "Needs Review",
            SableTone::Info,
            false,
            "20h",
            1200,
        ),
        (
            "PR-440",
            "fix/clock-skew-leeway",
            "Allow 5s clock-skew leeway on short-lived tokens",
            "auth-edge",
            "eu-west-stage",
            "Ready",
            SableTone::Success,
            true,
            "22h",
            1320,
        ),
        (
            "PR-441",
            "perf/batch-upsert",
            "Merge sequential ledger writes into COPY batches",
            "ledger-db",
            "us-east-prod",
            "Needs Review",
            SableTone::Warning,
            false,
            "1d",
            1440,
        ),
        (
            "PR-442",
            "fix/consumer-lag-gauge",
            "Reset consumer lag metric when partition rebalances",
            "event-bus",
            "us-east-prod",
            "Failing CI",
            SableTone::Danger,
            false,
            "1d",
            1560,
        ),
    ];

    for &(id, branch, title, service, cluster, status, tone, approved, age, age_mins) in extra {
        let diff = format!(
            "--- a/services/{service}/src/lib.rs\n+++ b/services/{service}/src/lib.rs\n@@ -12,2 +12,4 @@\n // {title}\n+pub const ENABLED: bool = true;\n+tracing::info!(pr = \"{id}\", \"{branch}\");"
        );
        let spec = json!({
            "id": id,
            "service": service,
            "cluster": cluster,
            "branch": branch,
            "status": status,
            "approved": approved
        });
        items.push(mk_pr(
            id, branch, title, service, cluster, status, tone, approved, age, age_mins, &diff, spec,
        ));
    }

    items
}

pub fn initial_env_vars() -> Vec<EnvVarRow> {
    vec![
        EnvVarRow {
            key: "RUST_LOG".into(),
            value: "info,gateway=debug".into(),
        },
        EnvVarRow {
            key: "UPSTREAM_ENDPOINT".into(),
            value: "https://api.example.com".into(),
        },
        EnvVarRow {
            key: "MAX_CONCURRENCY".into(),
            value: "256".into(),
        },
    ]
}

pub fn initial_service_cards() -> Vec<ServiceNodeCard> {
    vec![
        ServiceNodeCard {
            id: "gateway",
            name: "gateway-api",
            status: "Healthy",
            tone: SableTone::Success,
            latency_ms: vec![11.0, 12.0, 14.0, 13.0, 12.0, 15.0, 13.0, 12.0],
            cpu_pct: 34.0,
            replicas: "4/4",
            restarts: 0,
        },
        ServiceNodeCard {
            id: "worker",
            name: "queue-worker",
            status: "Degraded",
            tone: SableTone::Warning,
            latency_ms: vec![28.0, 35.0, 49.0, 64.0, 82.0, 77.0, 91.0, 88.0],
            cpu_pct: 84.0,
            replicas: "5/6",
            restarts: 2,
        },
        ServiceNodeCard {
            id: "postgres",
            name: "ledger-db",
            status: "Healthy",
            tone: SableTone::Success,
            latency_ms: vec![4.0, 5.0, 4.0, 6.0, 5.0, 5.0, 4.0, 5.0],
            cpu_pct: 41.0,
            replicas: "2/2",
            restarts: 0,
        },
        ServiceNodeCard {
            id: "cache",
            name: "cache-cluster",
            status: "Failing",
            tone: SableTone::Danger,
            latency_ms: vec![2.0, 3.0, 18.0, 44.0, 120.0, 95.0, 140.0, 132.0],
            cpu_pct: 93.0,
            replicas: "2/3",
            restarts: 5,
        },
        ServiceNodeCard {
            id: "auth",
            name: "auth-edge",
            status: "Healthy",
            tone: SableTone::Success,
            latency_ms: vec![8.0, 9.0, 8.0, 7.0, 9.0, 8.0, 8.0, 7.0],
            cpu_pct: 22.0,
            replicas: "3/3",
            restarts: 0,
        },
        ServiceNodeCard {
            id: "events",
            name: "event-bus",
            status: "Healthy",
            tone: SableTone::Info,
            latency_ms: vec![15.0, 17.0, 16.0, 19.0, 18.0, 16.0, 17.0, 16.0],
            cpu_pct: 52.0,
            replicas: "3/3",
            restarts: 0,
        },
    ]
}

pub fn initial_obs_logs() -> Vec<ObsLogRow> {
    let mut rows = vec![
        ObsLogRow {
            id: "log-1".into(),
            time: "19:01:02",
            level: LogLevel::Info,
            service: "gateway-api",
            message: "tls listener ready on 0.0.0.0:8443".into(),
        },
        ObsLogRow {
            id: "log-2".into(),
            time: "19:01:14",
            level: LogLevel::Warn,
            service: "queue-worker",
            message: "batch checkpoint took 812ms (budget 500ms)".into(),
        },
        ObsLogRow {
            id: "log-3".into(),
            time: "19:01:19",
            level: LogLevel::Error,
            service: "cache-cluster",
            message: "shard-2 connection reset during eviction sweep".into(),
        },
        ObsLogRow {
            id: "log-4".into(),
            time: "19:01:25",
            level: LogLevel::Info,
            service: "auth-edge",
            message: "prefetched jwks keyset kid=2026-12-rot".into(),
        },
        ObsLogRow {
            id: "log-5".into(),
            time: "19:01:31",
            level: LogLevel::Error,
            service: "cache-cluster",
            message: "quorum read timeout on key prefix session:v2".into(),
        },
        ObsLogRow {
            id: "log-6".into(),
            time: "19:01:39",
            level: LogLevel::Warn,
            service: "queue-worker",
            message: "retrying dead-letter delivery attempt=2".into(),
        },
    ];

    let extra: &[(&str, &'static str, LogLevel, &'static str, &str)] = &[
        (
            "log-7",
            "19:01:44",
            LogLevel::Info,
            "ledger-db",
            "checkpoint complete: wrote 412 buffers (1.4%)",
        ),
        (
            "log-8",
            "19:01:50",
            LogLevel::Info,
            "event-bus",
            "consumer group billing-v3 committed offset 884120",
        ),
        (
            "log-9",
            "19:01:58",
            LogLevel::Warn,
            "gateway-api",
            "upstream pool saturation 78% for auth-edge",
        ),
        (
            "log-10",
            "19:02:05",
            LogLevel::Error,
            "cache-cluster",
            "eviction watermark 96% exceeded on shard-1",
        ),
        (
            "log-11",
            "19:02:11",
            LogLevel::Info,
            "auth-edge",
            "verified 4,210 tokens in 10s window (p99=2.1ms)",
        ),
        (
            "log-12",
            "19:02:19",
            LogLevel::Warn,
            "queue-worker",
            "lease extension approaching deadline on job=9182",
        ),
        (
            "log-13",
            "19:02:27",
            LogLevel::Info,
            "gateway-api",
            "hot-reloaded route table revision 418",
        ),
        (
            "log-14",
            "19:02:33",
            LogLevel::Error,
            "event-bus",
            "partition-4 leader election took 1.9s",
        ),
        (
            "log-15",
            "19:02:41",
            LogLevel::Info,
            "ledger-db",
            "replica lag 0.4ms on us-east-1b",
        ),
        (
            "log-16",
            "19:02:48",
            LogLevel::Warn,
            "cache-cluster",
            "slot migration stalled waiting for ack",
        ),
        (
            "log-17",
            "19:02:55",
            LogLevel::Info,
            "gateway-api",
            "rate-limit token bucket refilled for 28 tenants",
        ),
        (
            "log-18",
            "19:03:02",
            LogLevel::Error,
            "queue-worker",
            "job=9182 exceeded max retries, routed to dlq",
        ),
        (
            "log-19",
            "19:03:09",
            LogLevel::Info,
            "auth-edge",
            "mTLS certificate rotation verified (valid 89d)",
        ),
        (
            "log-20",
            "19:03:17",
            LogLevel::Warn,
            "ledger-db",
            "slow query 640ms: SELECT sum(amount) FROM ledger",
        ),
        (
            "log-21",
            "19:03:24",
            LogLevel::Info,
            "event-bus",
            "compacted topic audit.events reclaimed 142 MiB",
        ),
        (
            "log-22",
            "19:03:31",
            LogLevel::Error,
            "cache-cluster",
            "replica-3 heartbeat missed 3 consecutive probes",
        ),
        (
            "log-23",
            "19:03:38",
            LogLevel::Info,
            "gateway-api",
            "canary shift 25% holding error rate 0.02%",
        ),
        (
            "log-24",
            "19:03:45",
            LogLevel::Warn,
            "queue-worker",
            "memory RSS 1.42 GiB (soft limit 1.50 GiB)",
        ),
    ];

    for &(id, time, level, service, message) in extra {
        rows.push(ObsLogRow {
            id: id.into(),
            time,
            level,
            service,
            message: message.into(),
        });
    }

    rows
}

impl ModalItem for TriageItem {
    type Key = String;

    fn item_key(&self) -> String {
        self.id.clone()
    }

    fn yank_item(&self) -> YankPayload {
        YankPayload::line(format!(
            "{} [{}] {} ({}) - {}",
            self.id, self.service, self.title, self.branch, self.status
        ))
    }

    fn search_haystack(&self) -> String {
        format!(
            "{} {} {} {} {} {}",
            self.id, self.title, self.branch, self.service, self.cluster, self.status
        )
        .to_lowercase()
    }
}

fn log_level_str(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Debug => "DEBUG",
        LogLevel::Info => "INFO",
        LogLevel::Warn => "WARN",
        LogLevel::Error => "ERROR",
    }
}

impl ModalItem for ObsLogRow {
    type Key = String;

    fn item_key(&self) -> String {
        self.id.clone()
    }

    fn yank_item(&self) -> YankPayload {
        YankPayload::line(format!(
            "{} [{}] {}: {}",
            self.time,
            log_level_str(self.level),
            self.service,
            self.message
        ))
    }

    fn search_haystack(&self) -> String {
        format!(
            "{} {} {} {}",
            self.time,
            log_level_str(self.level),
            self.service,
            self.message
        )
        .to_lowercase()
    }
}
