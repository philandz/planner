use std::{net::SocketAddr, sync::Arc};

use axum::{routing::get, Json, Router};
use planner::config::PlannerConfig;
use planner::handler::PlannerHandler;
use planner::manager::biz::lunar::LunarCalendar;
use planner::manager::biz::{reminders, PlannerBiz};
use planner::manager::client::notification::GrpcNotificationSink;
use planner::manager::client::IdentityClient;
use planner::manager::repository::PlannerRepository;
use planner::pb::service::planner::planner_service_server::PlannerServiceServer;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    let rust_log = std::env::var("RUST_LOG").ok();
    philand_logging::init("planner", rust_log.as_deref().or(Some("planner=debug")));
    let app_info = philand_application::from_env_with_prefix("PLANNER_APP");
    tracing::info!("starting {}", app_info.user_agent());

    let config = PlannerConfig::from_env()?;
    let repo = PlannerRepository::new(&config.database_url)
        .await
        .map_err(|e| anyhow::anyhow!("Failed to init repository: {e}"))?;

    // Another replica may still be seeding the table: retry a few times before giving up.
    let mut attempt = 0;
    let cal = loop {
        attempt += 1;
        match LunarCalendar::from_months(repo.load_lunar_months().await?) {
            Ok(c) => break Arc::new(c),
            Err(e) if attempt < 10 => {
                tracing::warn!("lunar table not ready ({e}), retrying");
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            }
            Err(e) => return Err(e.into()),
        }
    };
    let (first, last) = cal.range();
    tracing::info!("lunar table loaded: {first} .. {last}");

    let identity = Arc::new(IdentityClient::connect_lazy(&config.identity_grpc_url)?);
    let biz = Arc::new(
        PlannerBiz::new(repo.clone(), identity, cal)
            .with_orphan_grace_days(config.orphan_grace_days),
    );
    // Members who left (ADR-0001 §5): mark what they held ownerless, delete it after the grace period.
    tokio::spawn(planner::manager::biz::orphans::run_daily(
        biz.clone(),
        config.reminder_hour,
    ));

    // Reminders (ADR-0003 §5): off unless NOTIFY_PUBLISH_ENABLED, like the other producers.
    let (_shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let notify_cfg = philand_configs::NotifyPublisherConfig::from_env()
        .map_err(|e| anyhow::anyhow!("Failed to load notification publisher config: {e}"))?;
    if notify_cfg.enabled {
        let outbox = philand_event::MySqlOutbox::new(repo.pool().clone(), "planner_notify_outbox")?;
        let sink = Arc::new(GrpcNotificationSink::new(
            &notify_cfg.notification_grpc_url,
            &notify_cfg.internal_token,
        )?);
        tokio::spawn(philand_event::run_outbox_drainer(
            Arc::new(outbox.clone()),
            sink,
            philand_event::DrainerConfig::from_env(),
            shutdown_rx,
        ));
        tokio::spawn(reminders::run_daily(
            biz.clone(),
            outbox,
            config.reminder_hour,
        ));
        tracing::info!(
            "reminders enabled (daily at {:02}:00 Asia/Ho_Chi_Minh)",
            config.reminder_hour
        );
    }

    let grpc_addr: SocketAddr = format!("{}:{}", config.grpc_host, config.grpc_port).parse()?;
    let grpc_server = tonic::transport::Server::builder()
        .add_service(PlannerServiceServer::new(PlannerHandler::new(biz)))
        .serve(grpc_addr);
    tracing::info!("gRPC server listening on {}", grpc_addr);

    let http_addr: SocketAddr = format!("{}:{}", config.http_host, config.http_port).parse()?;
    let http_app = Router::new().route("/health", get(health_check));
    let http_listener = tokio::net::TcpListener::bind(http_addr).await?;
    tracing::info!("HTTP server listening on {}", http_addr);

    tokio::select! {
        res = grpc_server => { if let Err(e) = res { tracing::error!("gRPC error: {}", e); } }
        res = axum::serve(http_listener, http_app) => { if let Err(e) = res { tracing::error!("HTTP error: {}", e); } }
    }
    Ok(())
}

async fn health_check() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok", "service": "planner" }))
}
