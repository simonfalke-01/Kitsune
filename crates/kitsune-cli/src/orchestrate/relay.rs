//! Owner-authorized TCP forwarding to a pinned Compose gateway.

mod browser;
#[cfg(unix)]
mod docker;

use std::{
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use axum::{
    Router,
    body::Bytes,
    extract::{Path as RoutePath, State, WebSocketUpgrade, ws},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse as _, Response},
    routing::get,
};
use futures::{Sink, SinkExt as _, Stream, StreamExt as _, future::ready};
use kitsune_orchestrator::browser::BrowserOrigin;
use secrecy::{ExposeSecret as _, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::{
    io::{self, AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _},
    net::{TcpListener, TcpStream},
    sync::{Semaphore, watch},
    time,
};
use tokio_tungstenite::tungstenite::{
    Message, client::IntoClientRequest as _, protocol::WebSocketConfig,
};
use uuid::Uuid;

use crate::{config::api_origin, instance};

use super::{
    PreviewStack, bandwidth, checked_response, publisher::Connection, runtime::ComposeEngine,
};

const CHUNK: usize = 16 * 1024;
const MAX_CONNECTIONS: usize = 64;
const CHECK_INTERVAL: Duration = Duration::from_secs(2);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Deserialize, Serialize)]
pub(super) struct Settings {
    pub origin: String,
    pub listen: SocketAddr,
    pub browser: Option<browser::Settings>,
}

impl Settings {
    pub(super) fn new(
        origin: &str,
        listen: Option<SocketAddr>,
        browser_origin: Option<&str>,
        browser_listen: Option<SocketAddr>,
        platform: &str,
    ) -> Result<Self> {
        let origin = api_origin(origin).context("validate the challenge relay origin")?;
        let listen = listen.unwrap_or_else(|| SocketAddr::from((Ipv4Addr::LOCALHOST, 3400)));
        ensure!(
            listen.ip().is_loopback() && listen.port() != 0,
            "the relay listener must use a loopback address and a fixed port"
        );
        let browser = if let Some(base) = browser_origin {
            let base = BrowserOrigin::new(base, &reqwest::Url::parse(platform)?)?;
            let browser_listen =
                browser_listen.unwrap_or_else(|| SocketAddr::from((Ipv4Addr::LOCALHOST, 3401)));
            ensure!(
                browser_listen.ip().is_loopback()
                    && browser_listen.port() != 0
                    && browser_listen != listen,
                "the browser listener needs its own fixed loopback address and port"
            );
            Some(browser::Settings {
                base: base.origin(),
                listen: browser_listen,
            })
        } else {
            None
        };
        Ok(Self {
            origin,
            listen,
            browser,
        })
    }
}

struct Gateway {
    api_origin: String,
    event: Uuid,
    agent: Uuid,
    token: SecretString,
    directory: PathBuf,
    client: reqwest::Client,
    engine: ComposeEngine,
    #[cfg(unix)]
    docker: Option<docker::GatewayLookup>,
    connections: Arc<Semaphore>,
    shutdown: watch::Receiver<bool>,
}

#[derive(Deserialize)]
struct AuthorizedService {
    provider: String,
    service: String,
    port: u16,
}

pub(super) async fn serve(
    settings: &Settings,
    connection: &Connection,
    token: &SecretString,
    directory: &Path,
    client: reqwest::Client,
    engine: ComposeEngine,
    mut shutdown: watch::Receiver<bool>,
) -> Result<()> {
    let listener = TcpListener::bind(settings.listen)
        .await
        .context("bind the challenge relay listener")?;
    #[cfg(unix)]
    let docker = if matches!(engine, ComposeEngine::Docker) {
        docker::GatewayLookup::discover().await
    } else {
        None
    };
    let gateway = Arc::new(Gateway {
        api_origin: connection.api_origin.clone(),
        event: connection.event,
        agent: connection.agent_id,
        token: token.clone(),
        directory: directory.into(),
        client,
        engine,
        #[cfg(unix)]
        docker,
        connections: Arc::new(Semaphore::new(MAX_CONNECTIONS)),
        shutdown: shutdown.clone(),
    });
    let router = Router::new()
        .route("/relay/{instance}", get(upgrade))
        .with_state(Arc::clone(&gateway));
    let tcp = axum::serve(listener, router).with_graceful_shutdown(async move {
        let _ = shutdown.wait_for(|requested| *requested).await;
    });
    if let Some(config) = &settings.browser {
        let ((), ()) = tokio::try_join!(
            async { tcp.await.context("serve the private challenge relay") },
            browser::serve(config, gateway),
        )?;
        Ok(())
    } else {
        tcp.await.context("serve the private challenge relay")
    }
}

async fn upgrade(
    State(gateway): State<Arc<Gateway>>,
    RoutePath(instance): RoutePath<Uuid>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let Some(ticket) = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|authorization| authorization.strip_prefix("Bearer "))
    else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if ticket.len() > 160 || headers.contains_key(header::ORIGIN) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(permit) = Arc::clone(&gateway.connections).try_acquire_owned() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    let Ok(target) = gateway.authorize(instance, ticket, false).await else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let Ok(stream) = gateway.open(&target, instance).await else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    let ticket = SecretString::from(ticket.to_owned());
    upgrade
        .max_message_size(CHUNK)
        .max_frame_size(CHUNK)
        .on_upgrade(move |socket| async move {
            let _permit = permit;
            let (outgoing, incoming) = socket.split();
            let outgoing = outgoing
                .with(|bytes| ready(Ok::<_, axum::Error>(ws::Message::Binary(bytes))))
                .sink_map_err(anyhow::Error::from);
            let incoming = incoming.filter_map(|frame| {
                ready(match frame {
                    Ok(ws::Message::Binary(bytes)) => Some(Ok(bytes)),
                    Err(error) => Some(Err(error.into())),
                    _ => None,
                })
            });
            let mut shutdown = gateway.shutdown.clone();
            tokio::select! {
                _ = forward(stream, outgoing, incoming) => (),
                () = gateway.watch_access(instance, ticket.expose_secret(), false) => (),
                _ = shutdown.wait_for(|requested| *requested) => (),
            }
        })
        .into_response()
}

impl Gateway {
    async fn authorize(
        &self,
        instance: Uuid,
        ticket: &str,
        browser: bool,
    ) -> Result<AuthorizedService> {
        let response = self
            .client
            .post(format!(
                "{}/api/v1/events/{}/runtime/{instance}/relay-authorize",
                self.api_origin, self.event
            ))
            .bearer_auth(self.token.expose_secret())
            .json(&json!({"agent":self.agent,"ticket":ticket,"browser":browser}))
            .timeout(CONNECT_TIMEOUT)
            .send()
            .await?;
        Ok(checked_response(response).await?.json().await?)
    }

    async fn open(
        &self,
        target: &AuthorizedService,
        instance: Uuid,
    ) -> Result<bandwidth::Stream<TcpStream>> {
        let provider = self.engine.provider().as_str();
        ensure!(
            target.provider == provider
                && target.port != 0
                && !target.service.is_empty()
                && target
                    .service
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
                && !target.service.starts_with('-'),
            "invalid assigned relay destination"
        );
        let project = super::runtime::instance_project(instance);
        time::timeout(CONNECT_TIMEOUT, async {
            let (address, limit) = tokio::try_join!(
                self.gateway_address(&project, target),
                bandwidth::load(&self.directory),
            )?;
            Ok(bandwidth::Stream::new(
                TcpStream::connect(address).await?,
                limit,
            ))
        })
        .await
        .context("connect to the assigned challenge gateway")?
    }

    async fn gateway_address(
        &self,
        project: &str,
        target: &AuthorizedService,
    ) -> Result<SocketAddr> {
        #[cfg(unix)]
        if let Some(docker) = &self.docker {
            return docker.address(project, &target.service, target.port).await;
        }
        let stack = PreviewStack {
            directory: self.directory.join(project),
            project: project.into(),
            program: self.engine.provider().as_str(),
        };
        stack.endpoint(&target.service, target.port).await
    }

    async fn watch_access(&self, instance: Uuid, ticket: &str, browser: bool) {
        loop {
            time::sleep(CHECK_INTERVAL).await;
            if self.authorize(instance, ticket, browser).await.is_err() {
                return;
            }
        }
    }
}

#[derive(Deserialize)]
struct Access {
    relay_url: String,
    ticket: String,
}

pub(super) async fn connect(instance_url: &str, port: u16, token: SecretString) -> Result<()> {
    let client = instance::client()?;
    let access_url = format!("{instance_url}/access");
    let _ = access(&client, &access_url, &token).await?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .context("bind a local loopback port")?;
    println!(
        "Forwarding {} to your challenge instance. Press Ctrl+C to stop.",
        listener.local_addr()?
    );
    let connections = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let stream = tokio::select! {
            result = listener.accept() => result?.0,
            result = tokio::signal::ctrl_c() => return Ok(result?),
        };
        let Ok(permit) = Arc::clone(&connections).try_acquire_owned() else {
            continue;
        };
        let client = client.clone();
        let access_url = access_url.clone();
        let token = token.clone();
        tokio::spawn(async move {
            let _permit = permit;
            if let Err(error) = connect_stream(stream, &client, &access_url, &token).await {
                eprintln!("Challenge connection closed. {error:#}");
            }
        });
    }
}

async fn access(client: &reqwest::Client, url: &str, token: &SecretString) -> Result<Access> {
    let response = client
        .post(url)
        .bearer_auth(token.expose_secret())
        .send()
        .await
        .context("request access to the ready challenge instance")?;
    Ok(checked_response(response).await?.json().await?)
}

async fn connect_stream(
    stream: TcpStream,
    client: &reqwest::Client,
    url: &str,
    token: &SecretString,
) -> Result<()> {
    let access = access(client, url, token).await?;
    let parsed = reqwest::Url::parse(&access.relay_url)?;
    let origin = parsed.origin().ascii_serialization();
    let secure = match parsed.scheme() {
        "wss" => true,
        "ws" => false,
        _ => anyhow::bail!("invalid relay URL"),
    };
    if !secure {
        api_origin(&origin.replacen("ws://", "http://", 1))?;
    }
    ensure!(
        parsed.host().is_some()
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && parsed.query().is_none()
            && parsed.fragment().is_none(),
        "invalid relay URL"
    );
    let mut request = access.relay_url.into_client_request()?;
    let mut authorization =
        format!("Bearer {}", access.ticket).parse::<axum::http::HeaderValue>()?;
    authorization.set_sensitive(true);
    request
        .headers_mut()
        .insert(header::AUTHORIZATION, authorization);
    let config = WebSocketConfig::default()
        .max_message_size(Some(CHUNK))
        .max_frame_size(Some(CHUNK));
    let (socket, _) = time::timeout(
        CONNECT_TIMEOUT,
        tokio_tungstenite::connect_async_with_config(request, Some(config), false),
    )
    .await
    .context("connect to the challenge relay")??;
    let (outgoing, incoming) = socket.split();
    let outgoing = outgoing
        .with(|bytes| {
            ready(Ok::<_, tokio_tungstenite::tungstenite::Error>(
                Message::Binary(bytes),
            ))
        })
        .sink_map_err(anyhow::Error::from);
    let incoming = incoming.filter_map(|frame| {
        ready(match frame {
            Ok(Message::Binary(bytes)) => Some(Ok(bytes)),
            Err(error) => Some(Err(error.into())),
            _ => None,
        })
    });
    forward(stream, outgoing, incoming).await
}

async fn forward(
    stream: impl AsyncRead + AsyncWrite + Unpin,
    outgoing: impl Sink<Bytes, Error = anyhow::Error>,
    incoming: impl Stream<Item = Result<Bytes>>,
) -> Result<()> {
    let (mut reader, mut writer) = io::split(stream);
    let mut outgoing = std::pin::pin!(outgoing);
    let mut incoming = std::pin::pin!(incoming);
    let upload = async {
        let mut buffer = vec![0; CHUNK];
        loop {
            let available = reader.read(&mut buffer).await?;
            // An empty binary frame carries TCP half-close without closing the other direction.
            outgoing
                .send(Bytes::copy_from_slice(&buffer[..available]))
                .await?;
            if available == 0 {
                return Ok::<_, anyhow::Error>(());
            }
        }
    };
    let download = async {
        while let Some(frame) = incoming.next().await {
            let bytes = frame?;
            if bytes.is_empty() {
                writer.shutdown().await?;
                return Ok::<_, anyhow::Error>(());
            }
            writer.write_all(&bytes).await?;
        }
        anyhow::bail!("the WebSocket closed before the upstream TCP stream ended");
    };
    tokio::try_join!(upload, download)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::channel::mpsc;

    #[tokio::test]
    async fn preserves_half_close_in_both_directions() {
        time::timeout(Duration::from_secs(5), async {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let mut peer = TcpStream::connect(listener.local_addr().unwrap())
                .await
                .unwrap();
            let (stream, _) = listener.accept().await.unwrap();
            let (upstream, mut uploaded) = mpsc::unbounded::<Bytes>();
            let (downstream, inbound) = mpsc::unbounded::<Bytes>();
            let task = tokio::spawn(forward(
                stream,
                upstream.sink_map_err(anyhow::Error::from),
                inbound.map(Ok),
            ));
            peer.write_all(b"request").await.unwrap();
            peer.shutdown().await.unwrap();
            let mut request = Vec::new();
            while let Some(bytes) = uploaded.next().await {
                if bytes.is_empty() {
                    break;
                }
                request.extend_from_slice(&bytes);
            }
            assert_eq!(request, b"request");
            downstream
                .unbounded_send(Bytes::from_static(b"response"))
                .unwrap();
            downstream.unbounded_send(Bytes::new()).unwrap();
            let mut response = Vec::new();
            peer.read_to_end(&mut response).await.unwrap();
            assert_eq!(response, b"response");
            task.await.unwrap().unwrap();
        })
        .await
        .unwrap();
    }
}
