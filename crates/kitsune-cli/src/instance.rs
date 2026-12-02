//! Local instance scaffolding and Compose lifecycle.

use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::Write,
    num::NonZeroU16,
    path::Path,
    process::Command,
};

use anyhow::{Context, Result, ensure};
use uuid::Uuid;

const COMPOSE: &str = include_str!("instance/compose.yaml");
const CONFIG: &str = "profile = \"lean\"\nlisten = \"0.0.0.0:3001\"\ndata_dir = \"/data\"\n";
const VARIABLES: &[&str] = &[
    "KIT_INSTANCE_ID",
    "KIT_INSTANCE_DATABASE_PASSWORD",
    "KIT_INSTANCE_API_IMAGE",
    "KIT_INSTANCE_WEB_IMAGE",
    "KIT_INSTANCE_PORT",
    "COMPOSE_PROJECT_NAME",
];

pub(crate) fn init(
    directory: &Path,
    api_image: &str,
    web_image: &str,
    port: NonZeroU16,
) -> Result<()> {
    validate_image(api_image)?;
    validate_image(web_image)?;
    let id = Uuid::new_v4().simple().to_string();
    let password = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let environment = format!(
        "KIT_INSTANCE_ID={id}\nKIT_INSTANCE_DATABASE_PASSWORD={password}\n\
         KIT_INSTANCE_API_IMAGE={api_image}\nKIT_INSTANCE_WEB_IMAGE={web_image}\nKIT_INSTANCE_PORT={port}\n"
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
        (".gitignore", ".env\n", 0o644),
        ("kit.toml", CONFIG, 0o644),
        (".env", environment.as_str(), 0o600),
        ("compose.yaml", COMPOSE, 0o644),
    ];
    let mut created = Vec::new();
    let result: Result<()> = (|| {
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
            file.write_all(contents.as_bytes())
                .with_context(|| format!("write {name}"))?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        for path in created {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_dir(directory);
        return Err(error);
    }
    println!(
        "Created Kitsune instance at {} for http://localhost:{port}",
        directory.display()
    );
    Ok(())
}

fn validate_image(image: &str) -> Result<()> {
    ensure!(
        !image.is_empty()
            && image.len() <= 512
            && image.bytes().all(|character| {
                character.is_ascii_alphanumeric()
                    || matches!(character, b'.' | b'/' | b':' | b'_' | b'-' | b'@')
            }),
        "provide an OCI image name with an optional tag or digest"
    );
    Ok(())
}

pub(crate) fn up(directory: &Path, wait_seconds: u32) -> Result<()> {
    let directory = fs::canonicalize(directory).context("find the instance directory")?;
    ensure!(
        directory.join("compose.yaml").is_file()
            && directory.join("kit.toml").is_file()
            && directory.join(".env").is_file(),
        "expected an instance directory created by kit init"
    );
    let mut command = Command::new("docker");
    for key in VARIABLES {
        command.env_remove(key);
    }
    let status = command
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
