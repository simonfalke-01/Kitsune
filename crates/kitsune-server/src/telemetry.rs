use std::{fmt::Write as _, net::SocketAddr, time::Duration};

use anyhow::{Context, Result};
use axum::{Router, extract::State, http::header, routing::get};
use kitsune_core::instances::Provider;
use kitsune_db::{
    PostgresStore,
    runtime::{PoolScalingSnapshot, RuntimePressure, RuntimeRepository},
};
use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle, PrometheusRecorder};
use tokio::{net::TcpListener, task::JoinHandle};

const BUCKETS_SECONDS: &[f64] = &[
    0.005, 0.010, 0.025, 0.050, 0.075, 0.100, 0.150, 0.250, 0.500, 0.750, 1.0, 2.5, 5.0, 10.0,
];

#[derive(Clone)]
struct Metrics {
    handle: PrometheusHandle,
    store: PostgresStore,
}

pub(crate) async fn start(
    address: SocketAddr,
    store: PostgresStore,
) -> Result<(PrometheusRecorder, JoinHandle<()>)> {
    let listener = TcpListener::bind(address)
        .await
        .with_context(|| format!("bind Prometheus listener at {address}"))?;
    let recorder = PrometheusBuilder::new()
        .set_buckets(BUCKETS_SECONDS)?
        .build_recorder();
    let handle = recorder.handle();
    let router = Router::new()
        .route("/metrics", get(scrape))
        .with_state(Metrics {
            handle: handle.clone(),
            store,
        });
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

async fn scrape(State(metrics): State<Metrics>) -> impl axum::response::IntoResponse {
    let mut output = metrics.handle.render();
    let runtime = RuntimeRepository::new(metrics.store.pool());
    let timeout = Duration::from_secs(2);
    let (pressure, scaling) = tokio::join!(
        tokio::time::timeout(timeout, runtime.pressure()),
        tokio::time::timeout(timeout, runtime.scaling_signals())
    );
    let available = if let Ok(Ok(pressure)) = pressure {
        append_runtime_pressure(&mut output, &pressure);
        1
    } else {
        0
    };
    output.push_str("# HELP kitsune_runtime_metrics_available Whether PostgreSQL returned a runtime snapshot.\n");
    output.push_str("# TYPE kitsune_runtime_metrics_available gauge\n");
    writeln!(output, "kitsune_runtime_metrics_available {available}")
        .expect("write runtime metrics");
    let scaling_available = if let Ok(Ok(scaling)) = scaling {
        append_pool_signals(&mut output, &scaling);
        1
    } else {
        0
    };
    output.push_str("# HELP kitsune_runtime_pool_metrics_available Whether PostgreSQL returned a pool scaling snapshot.\n");
    output.push_str("# TYPE kitsune_runtime_pool_metrics_available gauge\n");
    writeln!(
        output,
        "kitsune_runtime_pool_metrics_available {scaling_available}"
    )
    .expect("write pool metrics");
    (
        [
            (
                header::CONTENT_TYPE,
                "text/plain; version=0.0.4; charset=utf-8",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        output,
    )
}

fn append_pool_signals(output: &mut String, pools: &[PoolScalingSnapshot]) {
    type Gauge = (
        &'static str,
        &'static str,
        fn(&PoolScalingSnapshot) -> Option<i64>,
    );
    let gauges: [Gauge; 6] = [
        (
            "reserved_slots",
            "Slots still occupied including pending cleanup.",
            |pool| Some(pool.reserved),
        ),
        (
            "queued_requests",
            "Unexpired demand waiting to be allocated.",
            |pool| Some(pool.queued),
        ),
        (
            "warm_target_slots",
            "Standby slots eligible for the current opening window.",
            |pool| Some(pool.warm_target),
        ),
        (
            "effective_max_slots",
            "Tighter of configured and release capacity ceilings.",
            |pool| pool.effective_max_slots,
        ),
        (
            "recommended_slots",
            "Bounded demand signal. Missing when a safe size cannot be recommended.",
            |pool| pool.recommended_slots,
        ),
        (
            "observed_timestamp_seconds",
            "Epoch time of the most recent database observation.",
            |pool| Some(pool.observed_at.timestamp()),
        ),
    ];
    output.push_str("# HELP kitsune_runtime_pool_signal_available Whether the selected pool can safely recommend a size.\n");
    output.push_str("# TYPE kitsune_runtime_pool_signal_available gauge\n");
    for pool in pools {
        writeln!(
            output,
            "kitsune_runtime_pool_signal_available{{event_id=\"{}\",pool_id=\"{}\"}} {}",
            pool.event,
            pool.pool,
            u8::from(pool.recommended_slots.is_some())
        )
        .expect("write pool metrics");
    }
    for (metric, help, value) in gauges {
        let name = format!("kitsune_runtime_pool_{metric}");
        writeln!(output, "# HELP {name} {help}\n# TYPE {name} gauge").expect("write pool metrics");
        for pool in pools {
            if let (Some(provider), Some(value)) = (&pool.provider, value(pool)) {
                writeln!(
                    output,
                    "{name}{{event_id=\"{}\",pool_id=\"{}\",provider=\"{provider}\"}} {value}",
                    pool.event, pool.pool
                )
                .expect("write pool metrics");
            }
        }
    }
}

fn append_runtime_pressure(output: &mut String, pressure: &[RuntimePressure]) {
    type Gauge = (&'static str, &'static str, fn(&RuntimePressure) -> i64);
    let providers = [
        Provider::Docker,
        Provider::Podman,
        Provider::Kubernetes,
        Provider::Nomad,
    ];
    let gauges: [Gauge; 5] = [
        (
            "queued",
            "Unexpired managed requests awaiting a provider claim.",
            |row| row.queued,
        ),
        (
            "reserved",
            "Managed instances occupying capacity until cleanup completes.",
            |row| row.reserved,
        ),
        (
            "stopping",
            "Managed instances awaiting provider cleanup.",
            |row| row.stopping,
        ),
        (
            "warm_ready",
            "Ready managed standbys without a scoring identity.",
            |row| row.warm_ready,
        ),
        (
            "warm_starting",
            "Managed standbys still starting without a scoring identity.",
            |row| row.warm_starting,
        ),
    ];
    for (metric, help, value) in gauges {
        let name = format!("kitsune_runtime_{metric}_instances");
        writeln!(output, "# HELP {name} {help}\n# TYPE {name} gauge")
            .expect("write runtime metrics");
        for provider in providers {
            let provider = provider.as_str();
            let count = pressure
                .iter()
                .find(|row| row.provider == provider)
                .map_or(0, value);
            writeln!(output, "{name}{{provider=\"{provider}\"}} {count}")
                .expect("write runtime metrics");
        }
    }
}

async fn aggregate_histograms(handle: PrometheusHandle) {
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        handle.run_upkeep();
    }
}
