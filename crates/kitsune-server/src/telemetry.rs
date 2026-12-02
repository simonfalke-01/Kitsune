use std::{net::SocketAddr, time::Duration};

use anyhow::{Context, Result};
use axum::{Router, extract::State, http::header, routing::get};
use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle, PrometheusRecorder};
use tokio::{net::TcpListener, task::JoinHandle};

const BUCKETS_SECONDS: &[f64] = &[
    0.005, 0.010, 0.025, 0.050, 0.075, 0.100, 0.150, 0.250, 0.500, 0.750, 1.0, 2.5, 5.0, 10.0,
];

pub(crate) async fn start(address: SocketAddr) -> Result<(PrometheusRecorder, JoinHandle<()>)> {
    let listener = TcpListener::bind(address)
        .await
        .with_context(|| format!("bind Prometheus listener at {address}"))?;
    let recorder = PrometheusBuilder::new()
        .set_buckets(BUCKETS_SECONDS)?
        .build_recorder();
    let handle = recorder.handle();
    let router = Router::new()
        .route("/metrics", get(scrape))
        .with_state(handle.clone());
    tracing::info!(address = %listener.local_addr()?, "Prometheus listener is ready");
    let server = tokio::spawn(async move {
        tokio::select! {
            result = axum::serve(listener, router) => {
                if let Err(error) = result {
                    tracing::error!(%error, "Prometheus listener stopped");
                }
            }
            () = aggregate_histograms(handle) => {}
        }
    });
    Ok((recorder, server))
}

async fn scrape(State(handle): State<PrometheusHandle>) -> impl axum::response::IntoResponse {
    (
        [
            (
                header::CONTENT_TYPE,
                "text/plain; version=0.0.4; charset=utf-8",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        handle.render(),
    )
}

async fn aggregate_histograms(handle: PrometheusHandle) {
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        handle.run_upkeep();
    }
}
