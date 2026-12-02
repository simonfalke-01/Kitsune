//! Opt-in API metrics with bounded label values.

use std::{sync::Arc, time::Instant};

use axum::{
    extract::{MatchedPath, Request, State},
    http::Method,
    middleware::Next,
    response::Response,
};
use chrono::{DateTime, Utc};
use metrics::{Counter, Gauge, Histogram};

pub(crate) type Recorder = Arc<dyn metrics::Recorder + Send + Sync>;

pub(crate) fn describe(recorder: &dyn metrics::Recorder) {
    metrics::with_local_recorder(recorder, || {
        metrics::describe_counter!(
            "kitsune_http_requests_total",
            "HTTP responses by route template, operation and status class."
        );
        metrics::describe_histogram!(
            "kitsune_http_response_seconds",
            "API response header latency by operation in seconds."
        );
        metrics::describe_counter!(
            "kitsune_submissions_total",
            "New answer receipts by outcome."
        );
        metrics::describe_gauge!(
            "kitsune_realtime_connections",
            "Active authorized realtime connections by transport."
        );
        metrics::describe_counter!(
            "kitsune_realtime_dispatched_events_total",
            "Realtime events written or yielded by the server."
        );
        metrics::describe_histogram!(
            "kitsune_realtime_dispatch_seconds",
            "Time from event creation to server dispatch in seconds."
        );
    });
}

pub(crate) async fn http(
    State(recorder): State<Recorder>,
    request: Request,
    next: Next,
) -> Response {
    let start = Instant::now();
    let route = request.extensions().get::<MatchedPath>().cloned();
    let method = match *request.method() {
        Method::GET | Method::HEAD => "read",
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE => "write",
        _ => "other",
    };
    let response = next.run(request).await;
    let status = match response.status().as_u16() / 100 {
        1 => "1xx",
        2 => "2xx",
        3 => "3xx",
        4 => "4xx",
        5 => "5xx",
        _ => "other",
    };
    metrics::with_local_recorder(&*recorder, || {
        let route = route.map_or_else(|| "unmatched".into(), |pattern| pattern.as_str().to_owned());
        let is_api_operation =
            route.starts_with("/api/v1/") && !route.starts_with("/api/v1/realtime/");
        metrics::counter!("kitsune_http_requests_total", "route" => route, "kind" => method, "status" => status).increment(1);
        if is_api_operation && method != "other" {
            metrics::histogram!("kitsune_http_response_seconds", "kind" => method)
                .record(start.elapsed());
        }
    });
    response
}

pub(crate) fn submission(recorder: &Recorder, outcome: &str) {
    let outcome = match outcome {
        "correct" => "correct",
        "incorrect" => "incorrect",
        "pending" => "pending",
        "partial" => "partial",
        "discarded" => "discarded",
        "rate_limited" => "rate_limited",
        "own_flag" => "own_flag",
        "duplicate" => "duplicate",
        "expired" => "expired",
        _ => "other",
    };
    metrics::with_local_recorder(&**recorder, || {
        metrics::counter!("kitsune_submissions_total", "outcome" => outcome).increment(1);
    });
}

#[derive(Clone, Copy)]
pub(crate) enum Transport {
    WebSocket,
    Sse,
}

pub(crate) struct StreamObservation {
    active: Gauge,
    events: Counter,
    delay: Histogram,
}

impl StreamObservation {
    pub(crate) fn start(recorder: &Recorder, transport: Transport) -> Self {
        let transport = match transport {
            Transport::WebSocket => "websocket",
            Transport::Sse => "sse",
        };
        metrics::with_local_recorder(&**recorder, || {
            let active = metrics::gauge!("kitsune_realtime_connections", "transport" => transport);
            active.increment(1.0);
            Self {
                active,
                events: metrics::counter!("kitsune_realtime_dispatched_events_total", "transport" => transport),
                delay: metrics::histogram!("kitsune_realtime_dispatch_seconds", "transport" => transport),
            }
        })
    }

    pub(crate) fn dispatched(&self, occurred_at: DateTime<Utc>) {
        self.events.increment(1);
        if let Ok(elapsed) = (Utc::now() - occurred_at).to_std() {
            self.delay.record(elapsed);
        }
    }
}

impl Drop for StreamObservation {
    fn drop(&mut self) {
        self.active.decrement(1.0);
    }
}
