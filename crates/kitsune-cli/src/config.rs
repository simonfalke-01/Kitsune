//! User defaults for commands that connect to a platform.

use std::{
    env, fs,
    io::{ErrorKind, Write as _},
    path::PathBuf,
};

use anyhow::{Context, Result, ensure};
use toml_edit::{DocumentMut, value};
use uuid::Uuid;

const ORIGIN: &str = "api_origin";

pub(crate) fn user_directory() -> Result<PathBuf> {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| env::home_dir().map(|home| home.join(".config")))
        .context("find the user configuration directory")
}

fn path() -> Result<PathBuf> {
    Ok(user_directory()?.join("kitsune/kit.toml"))
}

pub(crate) fn default_origin() -> Result<Option<String>> {
    let path = path()?;
    let contents = match fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
    };
    let document = contents
        .parse::<DocumentMut>()
        .with_context(|| format!("parse {}", path.display()))?;
    let origin = document
        .get(ORIGIN)
        .and_then(toml_edit::Item::as_str)
        .with_context(|| {
            format!(
                "set api_origin in {} with kit config set-origin",
                path.display()
            )
        })?;
    api_origin(origin)
        .map(Some)
        .with_context(|| format!("validate api_origin in {}", path.display()))
}

pub(crate) fn set_origin(origin: &str) -> Result<()> {
    let origin = api_origin(origin)?;
    let path = path()?;
    let directory = path
        .parent()
        .context("find the kit configuration directory")?;
    fs::create_dir_all(directory).context("create the kit configuration directory")?;

    let mut document = DocumentMut::new();
    document[ORIGIN] = value(&origin);
    let staging = directory.join(format!(".kit-{}.toml", Uuid::new_v4()));
    let mut file = fs::File::create_new(&staging).context("stage the kit configuration")?;
    let result = (|| {
        file.write_all(document.to_string().as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&staging, &path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&staging);
    }
    result.with_context(|| format!("save {}", path.display()))?;
    println!("Saved {origin} in {}", path.display());
    Ok(())
}

pub(crate) fn api_origin(input: &str) -> Result<String> {
    let url = reqwest::Url::parse(input).context("parse the Kitsune API origin")?;
    let local = url.host_str().is_some_and(|host| {
        host == "localhost"
            || host
                .trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    });
    ensure!(
        url.host().is_some()
            && (url.scheme() == "https" || url.scheme() == "http" && local)
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none(),
        "provide an HTTPS origin without credentials or a path. HTTP is available on loopback for development"
    );
    Ok(url.origin().ascii_serialization())
}
