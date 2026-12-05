//! Session-authorized HTTP forwarding to the assigned Compose gateway.

use std::{net::SocketAddr, sync::Arc, time::Duration};

use anyhow::{Context, Result};
use axum::{
    Form, Router,
    body::Body,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Version, header},
    response::{Html, IntoResponse as _, Response},
    routing::post,
};
use futures::StreamExt as _;
use http_body_util::{BodyExt as _, Limited};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use kitsune_orchestrator::browser::{BROWSER_LAUNCH_PATH, BrowserOrigin};
use secrecy::{ExposeSecret as _, SecretString};
use serde::{Deserialize, Serialize};
use tokio::{io, net::TcpListener, task::AbortHandle, time};
use uuid::Uuid;

use super::{CONNECT_TIMEOUT, Gateway};

const ACCESS_COOKIE: &str = "__Host-kitsune-workload";
const MAX_REQUEST_BYTES: usize = 16 * 1024 * 1024;
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::orchestrate) struct Settings {
    pub base: String,
    pub listen: SocketAddr,
}

struct BrowserRelay {
    base: BrowserOrigin,
    gateway: Arc<Gateway>,
}

struct UpstreamTask(AbortHandle);

impl Drop for UpstreamTask {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(super) async fn serve(settings: &Settings, gateway: Arc<Gateway>) -> Result<()> {
    let platform = reqwest::Url::parse(&gateway.api_origin)?;
    let base = BrowserOrigin::new(&settings.base, &platform)?;
    let listener = TcpListener::bind(settings.listen)
        .await
        .context("bind the private browser relay")?;
    let mut shutdown = gateway.shutdown.clone();
    let router = Router::new()
        .route(
            BROWSER_LAUNCH_PATH,
            post(launch).layer(DefaultBodyLimit::max(512)),
        )
        .fallback(proxy)
        .with_state(Arc::new(BrowserRelay { base, gateway }));
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            let _ = shutdown.wait_for(|requested| *requested).await;
        })
        .await
        .context("serve the private browser relay")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LaunchForm {
    ticket: String,
}

async fn launch(
    State(relay): State<Arc<BrowserRelay>>,
    headers: HeaderMap,
    Form(form): Form<LaunchForm>,
) -> Response {
    let Some(instance) = relay.instance(&headers) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        != Some(relay.gateway.api_origin.as_str())
        || !valid_ticket(&form.ticket)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(_permit) = Arc::clone(&relay.gateway.connections).try_acquire_owned() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    if relay
        .gateway
        .authorize(instance, &form.ticket, true)
        .await
        .is_err()
    {
        return forbidden();
    }
    let mut cookie = HeaderValue::from_str(&format!(
        "{ACCESS_COOKIE}={}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=600",
        form.ticket,
    ))
    .expect("validated browser ticket");
    cookie.set_sensitive(true);
    let mut response = Html(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"0;url=/\"><title>Open challenge</title><a href=\"/\">Open challenge</a></html>"
    ).into_response();
    response.headers_mut().insert(header::SET_COOKIE, cookie);
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        ),
    );
    protect_headers(response.headers_mut());
    response
}

async fn proxy(State(relay): State<Arc<BrowserRelay>>, mut request: Request) -> Response {
    let Some(instance) = relay.instance(request.headers()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let origin = relay.base.instance(instance);
    let headers = request.headers();
    if request.method() == Method::CONNECT
        || request.uri().authority().is_some()
        || headers.contains_key("service-worker")
        || !same_origin(headers, &origin.origin().ascii_serialization())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(ticket) = browser_ticket(headers) else {
        return forbidden();
    };
    if headers
        .get(header::CONTENT_LENGTH)
        .and_then(|length| length.to_str().ok())
        .and_then(|length| length.parse::<usize>().ok())
        .is_some_and(|length| length > MAX_REQUEST_BYTES)
    {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    let Ok(permit) = Arc::clone(&relay.gateway.connections).try_acquire_owned() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    let Ok(target) = relay
        .gateway
        .authorize(instance, ticket.expose_secret(), true)
        .await
    else {
        return forbidden();
    };
    let websocket = request.method() == Method::GET && websocket_upgrade(request.headers());
    let downstream = websocket.then(|| hyper::upgrade::on(&mut request));
    let (parts, body) = request.into_parts();
    let body_bytes = axum::body::HttpBody::size_hint(&body)
        .upper()
        .unwrap_or(MAX_REQUEST_BYTES as u64)
        .min(MAX_REQUEST_BYTES as u64);
    let connected = async {
        let stream = relay.gateway.open(&target, instance).await?;
        let deadline = RESPONSE_TIMEOUT + stream.upload_allowance(body_bytes);
        let (sender, connection) = http1::handshake(TokioIo::new(stream)).await?;
        Ok::<_, anyhow::Error>((sender, connection, deadline))
    };
    let Ok(Ok((mut sender, connection, deadline))) =
        time::timeout(CONNECT_TIMEOUT, connected).await
    else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    let upstream_task = UpstreamTask(tokio::spawn(connection.with_upgrades()).abort_handle());

    let mut headers = parts.headers;
    scrub_hop_headers(&mut headers);
    remove_headers(&mut headers, |name| {
        name.as_str().starts_with("x-forwarded-")
            || name.as_str().starts_with("proxy-")
            || name == header::FORWARDED
    });
    strip_ticket_cookie(&mut headers);
    headers.insert(
        header::HOST,
        HeaderValue::from_str(origin.authority()).expect("validated authority"),
    );
    headers.insert("x-forwarded-proto", HeaderValue::from_static("https"));
    if websocket {
        set_upgrade_headers(&mut headers);
    } else {
        headers.insert(header::CONNECTION, HeaderValue::from_static("close"));
    }
    let mut upstream = Request::new(Body::new(Limited::new(body, MAX_REQUEST_BYTES)));
    *upstream.method_mut() = parts.method;
    *upstream.uri_mut() = parts.uri;
    *upstream.version_mut() = Version::HTTP_11;
    *upstream.headers_mut() = headers;
    let gateway = Arc::clone(&relay.gateway);
    let mut cancelled = Box::pin(async move {
        let _upstream_task = upstream_task;
        let _permit = permit;
        let mut shutdown = gateway.shutdown.clone();
        tokio::select! {
            () = gateway.watch_access(instance, ticket.expose_secret(), true) => (),
            _ = shutdown.wait_for(|requested| *requested) => (),
        }
    });
    let mut response = tokio::select! {
        () = &mut cancelled => return forbidden(),
        response = time::timeout(deadline, sender.send_request(upstream)) => {
            match response {
                Ok(Ok(response)) => response,
                _ => return StatusCode::BAD_GATEWAY.into_response(),
            }
        }
    };
    if response.status() == StatusCode::SWITCHING_PROTOCOLS {
        let Some(downstream) = downstream.filter(|_| websocket_upgrade(response.headers())) else {
            return StatusCode::BAD_GATEWAY.into_response();
        };
        let upstream = hyper::upgrade::on(&mut response);
        tokio::spawn(async move {
            tokio::select! {
                () = cancelled => (),
                result = async {
                    let (downstream, upstream) = tokio::try_join!(downstream, upstream)?;
                    io::copy_bidirectional(&mut TokioIo::new(downstream), &mut TokioIo::new(upstream)).await?;
                    Ok::<_, anyhow::Error>(())
                } => { let _ = result; }
            }
        });
        let mut response = response.map(|_| Body::empty());
        scrub_response_headers(response.headers_mut());
        set_upgrade_headers(response.headers_mut());
        return response;
    }
    let mut response =
        response.map(|body| Body::from_stream(body.into_data_stream().take_until(cancelled)));
    scrub_response_headers(response.headers_mut());
    response
}

impl BrowserRelay {
    fn instance(&self, headers: &HeaderMap) -> Option<Uuid> {
        let host = headers.get(header::HOST)?.to_str().ok()?;
        if headers.get_all(header::HOST).iter().count() != 1 {
            return None;
        }
        self.base.match_authority(host)
    }
}

fn forbidden() -> Response {
    (
        StatusCode::FORBIDDEN,
        [(header::CACHE_CONTROL, "private, no-store")],
        "Open the challenge again from Kitsune.",
    )
        .into_response()
}

fn same_origin(headers: &HeaderMap, expected: &str) -> bool {
    if headers
        .get_all(header::ORIGIN)
        .iter()
        .any(|value| value.as_bytes() != expected.as_bytes())
    {
        return false;
    }
    match headers
        .get("sec-fetch-site")
        .and_then(|site| site.to_str().ok())
    {
        Some("same-origin" | "none") => true,
        None => headers.contains_key(header::ORIGIN),
        _ => false,
    }
}

fn valid_ticket(value: &str) -> bool {
    value.len() == 139
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn browser_ticket(headers: &HeaderMap) -> Option<SecretString> {
    let mut tickets = cookie_pairs(headers)
        .filter(|(name, _)| name.eq_ignore_ascii_case(ACCESS_COOKIE))
        .map(|(_, value)| value);
    let value = tickets.next()?;
    (tickets.next().is_none() && valid_ticket(value)).then(|| SecretString::from(value.to_owned()))
}

fn cookie_pairs(headers: &HeaderMap) -> impl Iterator<Item = (&str, &str)> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
}

fn strip_ticket_cookie(headers: &mut HeaderMap) {
    let remaining = cookie_pairs(headers)
        .filter(|(name, _)| !name.trim().eq_ignore_ascii_case(ACCESS_COOKIE))
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("; ");
    headers.remove(header::COOKIE);
    if !remaining.is_empty()
        && let Ok(value) = HeaderValue::from_str(&remaining)
    {
        headers.insert(header::COOKIE, value);
    }
}

fn websocket_upgrade(headers: &HeaderMap) -> bool {
    headers
        .get(header::UPGRADE)
        .is_some_and(|value| value.as_bytes().eq_ignore_ascii_case(b"websocket"))
        && headers
            .get_all(header::CONNECTION)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .any(|value| value.trim().eq_ignore_ascii_case("upgrade"))
}

fn set_upgrade_headers(headers: &mut HeaderMap) {
    headers.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
    headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
}

fn scrub_hop_headers(headers: &mut HeaderMap) {
    let named = headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|name| HeaderName::from_bytes(name.trim().as_bytes()).ok())
        .collect::<Vec<_>>();
    for name in named {
        headers.remove(name);
    }
    for name in [
        header::CONNECTION,
        header::TE,
        header::TRAILER,
        header::TRANSFER_ENCODING,
        header::UPGRADE,
        header::PROXY_AUTHENTICATE,
        header::PROXY_AUTHORIZATION,
    ] {
        headers.remove(name);
    }
    headers.remove("proxy-connection");
    headers.remove("keep-alive");
}

fn remove_headers(headers: &mut HeaderMap, matches: impl Fn(&HeaderName) -> bool) {
    let names = headers
        .keys()
        .filter(|name| matches(name))
        .cloned()
        .collect::<Vec<_>>();
    for name in names {
        headers.remove(name);
    }
}

fn scrub_response_headers(headers: &mut HeaderMap) {
    scrub_hop_headers(headers);
    remove_headers(headers, |name| name.as_str().starts_with("access-control-"));
    headers.remove("clear-site-data");
    headers.remove("service-worker-allowed");
    let cookies = headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| {
            let mut fields = value.to_str().ok()?.split(';');
            let pair = fields.next()?;
            let (name, _) = pair.trim().split_once('=')?;
            if name.trim().eq_ignore_ascii_case(ACCESS_COOKIE) {
                return None;
            }
            let mut cookie = pair.to_owned();
            for field in fields {
                let attribute = field.split('=').next().unwrap_or_default();
                if !attribute.trim().eq_ignore_ascii_case("domain") {
                    cookie.push(';');
                    cookie.push_str(field);
                }
            }
            HeaderValue::from_str(&cookie).ok()
        })
        .collect::<Vec<_>>();
    headers.remove(header::SET_COOKIE);
    for value in cookies {
        headers.append(header::SET_COOKIE, value);
    }
    protect_headers(headers);
}

fn protect_headers(headers: &mut HeaderMap) {
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert("origin-agent-cluster", HeaderValue::from_static("?1"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_application_cookies_and_strips_the_lease_cookie() {
        let mut request = HeaderMap::new();
        let ticket = "k".repeat(139);
        request.append(
            header::COOKIE,
            format!("visit=1; {ACCESS_COOKIE}={ticket}")
                .parse()
                .unwrap(),
        );
        request.append(header::COOKIE, HeaderValue::from_static("session=2"));
        assert_eq!(browser_ticket(&request).unwrap().expose_secret(), &ticket);
        strip_ticket_cookie(&mut request);
        assert_eq!(request.get(header::COOKIE).unwrap(), "visit=1; session=2");

        let mut response = HeaderMap::new();
        response.append(
            header::SET_COOKIE,
            HeaderValue::from_static("visit=1; Domain=example.net; Path=/"),
        );
        response.append(
            header::SET_COOKIE,
            format!("{ACCESS_COOKIE}=overwrite; Path=/")
                .parse()
                .unwrap(),
        );
        response.insert("clear-site-data", HeaderValue::from_static("\"cookies\""));
        response.insert(header::CONNECTION, HeaderValue::from_static("x-hop"));
        response.insert("x-hop", HeaderValue::from_static("drop"));
        scrub_response_headers(&mut response);
        let cookies = response
            .get_all(header::SET_COOKIE)
            .iter()
            .collect::<Vec<_>>();
        assert_eq!(cookies, [HeaderValue::from_static("visit=1; Path=/")]);
        assert!(!response.contains_key("clear-site-data"));
        assert!(!response.contains_key("x-hop"));
    }

    #[test]
    fn rejects_requests_from_other_workload_origins() {
        let expected = "https://first.play.example.net";
        let mut headers = HeaderMap::new();
        headers.insert("sec-fetch-site", HeaderValue::from_static("same-site"));
        assert!(!same_origin(&headers, expected));
        headers.insert("sec-fetch-site", HeaderValue::from_static("same-origin"));
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://second.play.example.net"),
        );
        assert!(!same_origin(&headers, expected));
        headers.insert(header::ORIGIN, expected.parse().unwrap());
        assert!(same_origin(&headers, expected));
    }
}
