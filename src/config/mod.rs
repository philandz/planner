//! Typed config from env vars.

#[derive(Debug, Clone)]
pub struct PlannerConfig {
    pub database_url: String,
    pub grpc_host: String,
    pub grpc_port: u16,
    pub http_host: String,
    pub http_port: u16,
    pub identity_grpc_url: String,
    /// Hour (Asia/Ho_Chi_Minh) of the daily reminder sweep.
    pub reminder_hour: u32,
    /// Days owners have to hand over what a member who left held (ADR-0001 §5).
    pub orphan_grace_days: i64,
}

fn var(name: &str, default: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| default.to_string())
}

impl PlannerConfig {
    pub fn from_env() -> anyhow::Result<Self> {
        let database_url =
            std::env::var("DATABASE_URL").map_err(|_| anyhow::anyhow!("DATABASE_URL not set"))?;
        Ok(Self {
            database_url,
            grpc_host: var("GRPC_HOST", "127.0.0.1"),
            grpc_port: var("GRPC_PORT", "50110").parse()?,
            http_host: var("HTTP_HOST", "127.0.0.1"),
            http_port: var("HTTP_PORT", "9110").parse()?,
            identity_grpc_url: var("IDENTITY_GRPC_URL", "http://127.0.0.1:50101"),
            reminder_hour: var("PLANNER_REMINDER_HOUR", "7")
                .parse::<u32>()
                .ok()
                .filter(|h| *h < 24)
                .unwrap_or(7),
            orphan_grace_days: var("PLANNER_ORPHAN_GRACE_DAYS", "30")
                .parse::<i64>()
                .ok()
                .filter(|d| *d >= 1)
                .unwrap_or(30),
        })
    }
}
