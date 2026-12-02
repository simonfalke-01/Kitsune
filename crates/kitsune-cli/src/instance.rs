//! Local instance scaffolding and Compose lifecycle.

use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::Write,
    num::NonZeroU16,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use reqwest::Client;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::database::parse_dotenv_content;

const COMPOSE: &str = include_str!("instance/compose.yaml");
const CONFIG: &str = "profile = \"lean\"\nlisten = \"0.0.0.0:3001\"\ndata_dir = \"/data\"\n";
const VARIABLES: &[&str] = &[
    "KIT_INSTANCE_ID",
    "KIT_INSTANCE_DATABASE_PASSWORD",
    "KIT_INSTANCE_API_IMAGE",
    "KIT_INSTANCE_WEB_IMAGE",
    "KIT_INSTANCE_PORT",
    "KIT_INSTANCE_PUBLIC_ORIGIN",
    "KIT_INSTANCE_SECURE_COOKIES",
    "COMPOSE_PROJECT_NAME",
];

pub(crate) fn init(
    directory: &Path,
    api_image: &str,
    web_image: &str,
    port: NonZeroU16,
    public_origin: Option<&str>,
    skip_pull: bool,
) -> Result<()> {
    validate_image(api_image)?;
    validate_image(web_image)?;
    let secure_cookies = public_origin.is_some();
    let origin = match public_origin {
        Some(origin) => https_origin(origin)?,
        None => format!("http://localhost:{port}"),
    };
    match fs::symlink_metadata(directory) {
        Ok(_) => anyhow::bail!("instance directory {} already exists", directory.display()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("check the instance directory"),
    }
    let parent = directory
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    ensure!(
        parent.is_dir(),
        "the parent of the instance directory must exist"
    );
    if !skip_pull {
        pull_image(api_image)?;
        if web_image != api_image {
            pull_image(web_image)?;
        }
    }
    let id = Uuid::new_v4().simple().to_string();
    let password = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let environment = format!(
        "KIT_INSTANCE_ID={id}\nKIT_INSTANCE_DATABASE_PASSWORD={password}\n\
         KIT_INSTANCE_API_IMAGE={api_image}\nKIT_INSTANCE_WEB_IMAGE={web_image}\nKIT_INSTANCE_PORT={port}\n\
         KIT_INSTANCE_PUBLIC_ORIGIN={origin}\nKIT_INSTANCE_SECURE_COOKIES={secure_cookies}\n"
    );

    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder
        .create(directory)
        .with_context(|| format!("create a new instance directory at {}", directory.display()))?;

    let files = [
        (".gitignore", ".env\n/sources/\n/.kit-config.lock\n", 0o644),
        ("kit.toml", CONFIG, 0o644),
        (".env", environment.as_str(), 0o600),
        ("compose.yaml", COMPOSE, 0o644),
        (
            "git-sources.conf",
            "[safe]\n\tdirectory = /challenge-sources/*\n",
            0o644,
        ),
    ];
    let mut created = Vec::new();
    let result: Result<()> = (|| {
        fs::create_dir(directory.join("sources")).context("create the Git source directory")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(directory.join("sources"), fs::Permissions::from_mode(0o755))?;
        }
        for (name, contents, mode) in files {
            let path = directory.join(name);
            let mut options = OpenOptions::new();
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                options.mode(mode);
            }
            #[cfg(not(unix))]
            let _ = mode;
            let mut file = options
                .open(&path)
                .with_context(|| format!("create {}", path.display()))?;
            created.push(path);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                file.set_permissions(fs::Permissions::from_mode(mode))?;
            }
            file.write_all(contents.as_bytes())
                .with_context(|| format!("write {name}"))?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        for path in created {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_dir(directory.join("sources"));
        let _ = fs::remove_dir(directory);
        return Err(error);
    }
    println!(
        "Created Kitsune instance at {} for {origin}",
        directory.display()
    );
    if secure_cookies {
        println!("Host reverse proxy upstream is http://127.0.0.1:{port}");
    }
    Ok(())
}

fn https_origin(origin: &str) -> Result<String> {
    let url = reqwest::Url::parse(origin).context("parse the public HTTPS origin")?;
    ensure!(
        url.scheme() == "https"
            && url.domain().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none(),
        "provide a public HTTPS origin with a hostname and optional port"
    );
    Ok(url.origin().ascii_serialization())
}

fn validate_image(image: &str) -> Result<()> {
    ensure!(
        image
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
            && image.len() <= 512
            && image.bytes().all(|character| {
                character.is_ascii_alphanumeric()
                    || matches!(character, b'.' | b'/' | b':' | b'_' | b'-' | b'@')
            }),
        "provide an OCI image name with an optional tag or digest"
    );
    Ok(())
}

fn pull_image(image: &str) -> Result<()> {
    let status = Command::new("docker")
        .args(["image", "pull", "--", image])
        .status()
        .context("run Docker image pull. Install Docker and start its engine.")?;
    ensure!(
        status.success(),
        "could not pull {image} ({status}). Sign in to the registry if the image is private, then retry."
    );
    Ok(())
}

pub(crate) fn up(directory: &Path, wait_seconds: u32) -> Result<()> {
    let directory = instance_directory(directory)?;
    let configuration =
        fs::read(directory.join("kit.toml")).context("read the instance configuration")?;
    let mut command = Command::new("docker");
    for key in VARIABLES {
        command.env_remove(key);
    }
    let status = command
        .env(
            "KIT_INSTANCE_CONFIG_SHA",
            hex::encode(Sha256::digest(configuration)),
        )
        .current_dir(&directory)
        .args(["compose", "--project-directory"])
        .arg(&directory)
        .args([
            "--file",
            "compose.yaml",
            "--env-file",
            ".env",
            "up",
            "--detach",
            "--wait",
            "--wait-timeout",
        ])
        .arg(wait_seconds.to_string())
        .status()
        .context(
            "run Docker Compose. Install Docker with the Compose plugin and start its engine.",
        )?;
    ensure!(
        status.success(),
        "Docker Compose could not start the Kitsune instance ({status})"
    );
    Ok(())
}

pub(crate) fn instance_directory(directory: &Path) -> Result<PathBuf> {
    let directory = fs::canonicalize(directory).context("find the instance directory")?;
    ensure!(
        directory.join("compose.yaml").is_file()
            && directory.join("kit.toml").is_file()
            && directory.join(".env").is_file(),
        "expected an instance directory created by kit init"
    );
    Ok(directory)
}

pub(crate) fn origin(directory: &Path) -> Result<String> {
    let environment = fs::read_to_string(instance_directory(directory)?.join(".env"))
        .context("read the instance environment")?;
    let values = parse_dotenv_content(&environment);
    let port: NonZeroU16 = values
        .get("KIT_INSTANCE_PORT")
        .context("the instance environment is missing KIT_INSTANCE_PORT")?
        .parse()
        .context("the instance web port must be an integer from 1 to 65535")?;
    Ok(format!("http://localhost:{port}"))
}

pub(crate) fn client() -> Result<Client> {
    Ok(Client::builder()
        .timeout(Duration::from_secs(15))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

pub(crate) async fn doctor(directory: &Path) -> Result<()> {
    let origin = origin(directory)?;
    let client = client()?;
    let ready = client
        .get(format!("{origin}/ready"))
        .send()
        .await
        .context("reach the local Kitsune instance. Start it with kit up.")?;
    ensure!(
        ready.status().is_success(),
        "Kitsune readiness check returned HTTP {}. Check the API and PostgreSQL containers.",
        ready.status()
    );
    let ready: serde_json::Value = ready.json().await.context("read the readiness report")?;
    ensure!(
        ready["status"] == "ready" && ready["postgres"] == "ready",
        "Kitsune readiness did not confirm PostgreSQL is ready."
    );
    println!("Kitsune API and PostgreSQL are ready at {origin}");
    let setup = client
        .get(format!("{origin}/api/v1/setup"))
        .send()
        .await?
        .error_for_status()?;
    let setup: serde_json::Value = setup.json().await.context("read first-run setup status")?;
    let required = setup["required"]
        .as_bool()
        .context("invalid first-run setup status")?;
    if required {
        println!("First-run setup is required. Run kit admin create.");
    } else {
        println!("First-run setup is complete.");
    }
    Ok(())
}
