//! Manage API tokens with a short-lived local-account login.

use std::{
    fs::{self, OpenOptions},
    io::{self, BufRead as _, IsTerminal as _, Read as _, Write as _},
    path::PathBuf,
};

use anyhow::{Context, Result, ensure};
use reqwest::{Client, Method, RequestBuilder, header};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::{
    instance,
    orchestrate::{checked_response, platform_origin},
};

#[derive(Debug, clap::Subcommand)]
pub(crate) enum Command {
    /// Issue a token and save it in a new private file.
    Create(CreateOptions),
    /// List token IDs, scopes, and expiry without revealing their values.
    List(Login),
    /// Revoke a token by ID.
    Revoke {
        #[command(flatten)]
        login: Login,
        /// Token ID from token create or token list.
        #[arg(long)]
        id: Uuid,
    },
}

#[derive(Debug, clap::Args)]
pub(crate) struct Login {
    /// Use the platform URL saved in this Kitsune directory.
    #[arg(long)]
    directory: Option<PathBuf>,
    /// Organization slug for the local account.
    #[arg(long)]
    organization: String,
    /// Local account email. Pipe the password and optional MFA code on separate lines.
    #[arg(long)]
    email: String,
}

#[derive(Debug, clap::Args)]
pub(crate) struct CreateOptions {
    #[command(flatten)]
    login: Login,
    /// Display name for the token.
    #[arg(long)]
    name: String,
    /// Permission to grant. Repeat to add more permissions.
    #[arg(long = "scope", required = true)]
    scopes: Vec<String>,
    /// Restrict the token to an event. Repeat to allow more events. Omit for organization-wide access.
    #[arg(long = "event")]
    events: Vec<Uuid>,
    /// Token lifetime in days.
    #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u16).range(1..=365))]
    expires_in_days: u16,
    /// New file for the token. An existing file is never overwritten.
    #[arg(long)]
    output: PathBuf,
}

struct Session {
    client: Client,
    origin: String,
    cookie: header::HeaderValue,
    csrf: header::HeaderValue,
}

#[derive(Deserialize)]
struct LoginResponse {
    csrf_token: SecretString,
}

#[derive(Deserialize)]
struct IssuedToken {
    id: Uuid,
    token: SecretString,
}

pub(crate) async fn run(command: Command) -> Result<()> {
    let login = match &command {
        Command::Create(options) => &options.login,
        Command::List(login) | Command::Revoke { login, .. } => login,
    };
    let session = Session::login(login).await?;
    let result = match command {
        Command::Create(options) => create(&session, options).await,
        Command::List(_) => list(&session).await,
        Command::Revoke { id, .. } => revoke(&session, id)
            .await
            .map(|()| println!("Revoked token {id}")),
    };
    let logout = session.request(Method::POST, "logout").send().await;
    if !logout.is_ok_and(|response| response.status().is_success()) {
        eprintln!(
            "Could not close the temporary login. Check active sessions under Account security."
        );
    }
    result
}

impl Session {
    async fn login(options: &Login) -> Result<Self> {
        let origin = platform_origin(options.directory.as_deref())?;
        let client = instance::client()?;
        let (password, mfa_code) = credentials()?;
        let response = checked_response(
            client
                .post(format!("{origin}/api/v1/auth/login"))
                .json(&json!({
                    "organization": options.organization,
                    "email": options.email,
                    "password": password.expose_secret(),
                    "mfa_code": mfa_code.as_ref().map(ExposeSecret::expose_secret),
                }))
                .send()
                .await
                .context("reach the Kitsune login endpoint")?,
        )
        .await?;
        let cookie = response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok()?.split(';').next())
            .find(|pair| pair.starts_with("kit_session="))
            .context("login did not return a Kitsune session cookie")?;
        let mut cookie = header::HeaderValue::from_str(cookie)?;
        cookie.set_sensitive(true);
        let data: LoginResponse = response
            .json()
            .await
            .context("read the Kitsune login response")?;
        let mut csrf = header::HeaderValue::from_str(data.csrf_token.expose_secret())?;
        csrf.set_sensitive(true);
        Ok(Self {
            client,
            origin,
            cookie,
            csrf,
        })
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client
            .request(method, format!("{}/api/v1/auth/{path}", self.origin))
            .header(header::COOKIE, self.cookie.clone())
            .header("x-csrf-token", self.csrf.clone())
    }
}

fn credentials() -> Result<(SecretString, Option<SecretString>)> {
    let input = io::stdin();
    ensure!(
        !input.is_terminal(),
        "Pipe the local-account password on standard input. Put the MFA code on a second line when required."
    );
    let mut lines = input.lock().take(8197).lines();
    let password = lines
        .next()
        .transpose()?
        .filter(|line| !line.is_empty() && line.len() <= 4096 && !line.contains(['\0', '\r']))
        .context("provide a password of 1 to 4096 bytes on the first line")?;
    let mfa = lines.next().transpose()?;
    ensure!(
        mfa.as_ref().is_none_or(|value| !value.is_empty()
            && value.len() <= 256
            && !value.contains(['\0', '\r']))
            && lines.next().is_none(),
        "provide only the password and an optional MFA code on separate lines"
    );
    Ok((password.into(), mfa.map(Into::into)))
}

async fn create(session: &Session, options: CreateOptions) -> Result<()> {
    let mut open = OpenOptions::new();
    open.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        open.mode(0o600);
    }
    let mut output = open
        .open(&options.output)
        .with_context(|| format!("create {}", options.output.display()))?;
    let result = async {
        let response = session
            .request(Method::POST, "tokens")
            .json(&json!({
                "name": options.name,
                "scopes": options.scopes,
                "event_ids": options.events,
                "expires_in_days": options.expires_in_days,
            }))
            .send()
            .await
            .context("reach the Kitsune token endpoint")?;
        let issued: IssuedToken = checked_response(response)
            .await?
            .json()
            .await
            .context("read the issued token")?;
        if let Err(error) =
            writeln!(output, "{}", issued.token.expose_secret()).and_then(|()| output.sync_all())
        {
            if revoke(session, issued.id).await.is_err() {
                eprintln!(
                    "Could not revoke token {} after the file write failed. Revoke it with kit admin token revoke.",
                    issued.id
                );
            }
            return Err(error).context("save the issued token");
        }
        println!("Saved token {} to {}", issued.id, options.output.display());
        Ok(())
    }
    .await;
    drop(output);
    if result.is_err()
        && let Err(error) = fs::remove_file(&options.output)
    {
        eprintln!(
            "Could not remove {} after the operation failed. {error}",
            options.output.display()
        );
    }
    result
}

async fn list(session: &Session) -> Result<()> {
    let response = session
        .request(Method::GET, "tokens")
        .send()
        .await
        .context("reach the Kitsune token endpoint")?;
    let tokens: serde_json::Value = checked_response(response)
        .await?
        .json()
        .await
        .context("read the token list")?;
    println!("{}", serde_json::to_string_pretty(&tokens)?);
    Ok(())
}

async fn revoke(session: &Session, id: Uuid) -> Result<()> {
    let response = session
        .request(Method::DELETE, &format!("tokens/{id}"))
        .send()
        .await
        .context("reach the Kitsune token endpoint")?;
    checked_response(response).await?;
    Ok(())
}
