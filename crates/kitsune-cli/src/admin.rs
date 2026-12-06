//! First-run administration and account credentials through the platform API.

pub(crate) mod token;

use std::{
    io::{self, IsTerminal as _, Read as _},
    path::Path,
};

use anyhow::{Context, Result, bail, ensure};
use reqwest::StatusCode;
use secrecy::{ExposeSecret, SecretString};

use crate::instance;

pub(crate) async fn create(
    directory: &Path,
    organization_name: &str,
    organization_slug: &str,
    display_name: &str,
    email: &str,
) -> Result<()> {
    let origin = instance::origin(directory)?;
    let password = read_password()?;
    let client = instance::client()?;
    let response = client
        .post(format!("{origin}/api/v1/setup"))
        .json(&serde_json::json!({
            "organization_name": organization_name,
            "organization_slug": organization_slug,
            "display_name": display_name,
            "email": email,
            "password": password.expose_secret(),
        }))
        .send()
        .await
        .context("reach the local Kitsune setup endpoint. Start the instance with kit up.")?;
    match response.status() {
        StatusCode::CREATED => {
            println!("Created the first administrator for {organization_slug} at {origin}");
            Ok(())
        }
        StatusCode::CONFLICT => bail!("This instance already has an administrator."),
        StatusCode::UNPROCESSABLE_ENTITY => {
            let error: serde_json::Value = response
                .json()
                .await
                .context("read the setup validation error")?;
            let message = error["message"]
                .as_str()
                .unwrap_or("Check the organization, account, and password fields.");
            bail!("Setup rejected the supplied fields. {message}");
        }
        status => bail!("Kitsune setup returned HTTP {status}. Check instance health and retry."),
    }
}

fn read_password() -> Result<SecretString> {
    let input = io::stdin();
    ensure!(
        !input.is_terminal(),
        "Pipe the administrator password to kit on standard input."
    );
    let mut password = String::new();
    input
        .take(4099)
        .read_to_string(&mut password)
        .context("read the administrator password from standard input")?;
    if password.ends_with('\n') {
        password.pop();
        if password.ends_with('\r') {
            password.pop();
        }
    }
    ensure!(
        !password.is_empty() && password.len() <= 4096 && !password.contains(['\r', '\n']),
        "Provide a single password of 1 to 4096 bytes on standard input."
    );
    Ok(password.into())
}
