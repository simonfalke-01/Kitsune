use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};

use uuid::Uuid;

struct Instance(PathBuf);

impl Instance {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("kitsune test {}", Uuid::new_v4())))
    }

    fn init(&self, api_image: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_kit"))
            .arg("init")
            .arg(&self.0)
            .args([
                "--api-image",
                api_image,
                "--web-image",
                "registry.example.test/kitsune-web:0.1.0",
                "--port",
                "53100",
                "--skip-pull",
            ])
            .output()
            .expect("run kit init")
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn init_writes_a_private_instance_and_preserves_existing_files() {
    let instance = Instance::new();
    let image = "registry.example.test/kitsune-api:0.1.0";
    let result = instance.init(image);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let files = ["kit.toml", "compose.yaml", ".env", ".gitignore"];
    let read = |name: &str| fs::read_to_string(instance.0.join(name)).expect("read instance file");
    let before = files.map(read);
    let environment = &before[2];
    let secret = environment
        .lines()
        .find_map(|line| line.strip_prefix("KIT_INSTANCE_DATABASE_PASSWORD="))
        .expect("generated secret");
    assert_eq!(secret.len(), 64);
    assert!(secret.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert!(!String::from_utf8_lossy(&result.stdout).contains(secret));
    assert!(environment.contains("KIT_INSTANCE_PORT=53100"));
    assert!(environment.contains(image));
    assert!(!instance.0.join("compose.scale.yaml").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let metadata = fs::metadata(instance.0.join(".env")).unwrap();
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
    }

    let second = instance.init("another-api:0.2.0");
    assert!(!second.status.success());
    assert_eq!(before, files.map(read));
}

#[test]
fn scripted_init_can_select_scale_without_prompting() {
    let instance = Instance::new();
    let output = Command::new(env!("CARGO_BIN_EXE_kit"))
        .arg("init")
        .arg(&instance.0)
        .args([
            "--yes",
            "--profile",
            "scale",
            "--skip-pull",
            "--api-image",
            "example.test/kitsune-api:0.1.0",
            "--web-image",
            "example.test/kitsune-web:0.1.0",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let overlay = fs::read_to_string(instance.0.join("compose.scale.yaml")).unwrap();
    assert!(overlay.contains("KITSUNE__REDIS_URL: redis://redis:6379"));
    assert!(overlay.contains("KITSUNE__NATS_URL: nats://nats:4222"));
    assert!(overlay.contains("--jetstream"));
}

#[test]
fn init_rejects_invalid_image_without_creating_files() {
    let instance = Instance::new();
    let result = instance.init("kitsune-api:0.1.0\nOTHER=unsafe");
    assert!(!result.status.success());
    assert!(!instance.0.exists());
}

#[cfg(unix)]
#[test]
fn init_pulls_selected_images_and_preserves_the_path_on_pull_failure() {
    use std::os::unix::fs::PermissionsExt as _;

    let tools = Instance::new();
    fs::create_dir(&tools.0).unwrap();
    let log = tools.0.join("pulls");
    let docker = tools.0.join("docker");
    fs::write(&docker, "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$KIT_TEST_PULL_LOG\"\nexit \"$KIT_TEST_PULL_RESULT\"\n").unwrap();
    fs::set_permissions(&docker, fs::Permissions::from_mode(0o700)).unwrap();

    let instance = Instance::new();
    let api = "ghcr.io/example/kitsune-api:v0.1.0";
    let web = "ghcr.io/example/kitsune-web:v0.1.0";
    let init = |result: &str| {
        Command::new(env!("CARGO_BIN_EXE_kit"))
            .arg("init")
            .arg(&instance.0)
            .args(["--api-image", api, "--web-image", web])
            .env("PATH", &tools.0)
            .env("KIT_TEST_PULL_LOG", &log)
            .env("KIT_TEST_PULL_RESULT", result)
            .output()
            .unwrap()
    };
    assert!(!init("1").status.success());
    assert!(!instance.0.exists());
    let result = init("0");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        fs::read_to_string(log).unwrap(),
        format!("image pull -- {api}\nimage pull -- {api}\nimage pull -- {web}\n")
    );
    assert!(instance.0.join("compose.yaml").is_file());
}

#[test]
fn source_link_and_refresh_read_only_committed_branch_objects() {
    let instance = Instance::new();
    assert!(instance.init("kitsune-api:0.1.0").status.success());
    let repository = Instance::new();
    fs::create_dir(&repository.0).unwrap();
    let git = |arguments: &[&str]| {
        let result = Command::new("git")
            .current_dir(&repository.0)
            .args([
                "-c",
                "user.name=Kitsune tests",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(arguments)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8_lossy(&result.stdout).trim().to_owned()
    };
    git(&["init", "--quiet", "--initial-branch=release"]);
    fs::write(
        repository.0.join("event.yml"),
        "version: 1\nchallenges: []\n",
    )
    .unwrap();
    git(&["add", "event.yml"]);
    git(&["commit", "--quiet", "-m", "Add event catalog"]);
    let first = git(&["rev-parse", "HEAD"]);
    let event = Uuid::new_v4().to_string();
    let source = |operation: &str, arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_kit"))
            .args(["challenge", "source", operation, "--directory"])
            .arg(&instance.0)
            .args(["--event", &event])
            .args(arguments)
            .output()
            .unwrap()
    };
    let repository_path = repository.0.to_str().unwrap();
    let invalid = source(
        "link",
        &["--repository", repository_path, "--branch", "missing"],
    );
    assert!(!invalid.status.success());
    assert!(!instance.0.join("sources").join(&event).exists());
    let linked = source(
        "link",
        &["--repository", repository_path, "--branch", "release"],
    );
    assert!(
        linked.status.success(),
        "{}",
        String::from_utf8_lossy(&linked.stderr)
    );
    assert!(
        fs::read_to_string(instance.0.join("kit.toml"))
            .unwrap()
            .contains(&format!("repository = \"/challenge-sources/{event}\""))
    );
    let before = source("check", &[]);
    let parsed: serde_json::Value = serde_json::from_slice(&before.stdout).unwrap();
    assert_eq!(parsed["commit"], first);
    git(&["commit", "--quiet", "--allow-empty", "-m", "Update release"]);
    let second = git(&["rev-parse", "HEAD"]);
    fs::write(repository.0.join("event.yml"), "invalid worktree text\n").unwrap();
    let fetched = source("refresh", &[]);
    assert!(
        fetched.status.success(),
        "{}",
        String::from_utf8_lossy(&fetched.stderr)
    );
    let after = source("check", &[]);
    let parsed: serde_json::Value = serde_json::from_slice(&after.stdout).unwrap();
    assert_eq!(parsed["commit"], second);
}
