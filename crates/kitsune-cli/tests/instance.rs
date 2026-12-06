use std::{
    fs,
    io::Write as _,
    path::PathBuf,
    process::{Command, Output, Stdio},
};

use uuid::Uuid;

struct Instance(PathBuf);

impl Instance {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("kitsune test {}", Uuid::new_v4())))
    }

    fn init(&self, api_image: &str) -> Output {
        self.init_with(env!("CARGO_BIN_EXE_kit").as_ref(), api_image)
    }

    fn init_with(&self, kit: &std::ffi::OsStr, api_image: &str) -> Output {
        Command::new(kit)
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
    let files = [
        "kit.toml",
        "compose.yaml",
        ".env",
        ".gitignore",
        ".challenge.env",
    ];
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
    assert!(before[3].contains("/.challenge.env\n"));
    assert!(before[4].is_empty());
    assert!(!instance.0.join("compose.scale.yaml").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        for file in [".env", ".challenge.env"] {
            let metadata = fs::metadata(instance.0.join(file)).unwrap();
            assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        }
    }

    let second = instance.init("another-api:0.2.0");
    assert!(!second.status.success());
    assert_eq!(before, files.map(read));
}

#[test]
fn profile_can_be_changed_between_lean_and_scale() {
    let instance = Instance::new();
    assert!(instance.init("kitsune-api:0.1.0").status.success());
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_kit"))
            .arg("profile")
            .args(args)
            .arg("--directory")
            .arg(&instance.0)
            .output()
            .unwrap()
    };
    let status = || {
        let output = run(&["status"]);
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap()
    };
    let environment = fs::read(instance.0.join(".env")).unwrap();
    assert_eq!(status(), "lean\n");
    assert!(run(&["set", "scale"]).status.success());
    let overlay = instance.0.join("compose.scale.yaml");
    let original = fs::read(&overlay).unwrap();
    assert_eq!(status(), "scale\n");
    assert!(run(&["set", "scale"]).status.success());
    assert_eq!(fs::read(&overlay).unwrap(), original);
    assert!(run(&["set", "lean"]).status.success());
    assert!(!overlay.exists());
    assert_eq!(status(), "lean\n");
    assert!(run(&["set", "lean"]).status.success());
    assert!(run(&["set", "scale"]).status.success());
    assert_eq!(fs::read(overlay).unwrap(), original);
    assert_eq!(fs::read(instance.0.join(".env")).unwrap(), environment);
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
            "--metrics-port",
            "53101",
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
    let metrics = fs::read_to_string(instance.0.join("compose.metrics.yaml")).unwrap();
    assert!(metrics.contains("127.0.0.1:53101:9090"));
    assert!(metrics.contains("KITSUNE__METRICS_LISTEN: 0.0.0.0:9090"));

    let metrics_command = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_kit"))
            .args(["metrics", args[0], "--directory"])
            .arg(&instance.0)
            .args(&args[1..])
            .output()
            .unwrap()
    };
    assert!(!metrics_command(&["set", "--port", "3000"]).status.success());
    assert_eq!(
        fs::read_to_string(instance.0.join("compose.metrics.yaml")).unwrap(),
        metrics
    );
    assert!(
        metrics_command(&["set", "--port", "53102"])
            .status
            .success()
    );
    assert!(
        fs::read_to_string(instance.0.join("compose.metrics.yaml"))
            .unwrap()
            .contains("127.0.0.1:53102:9090")
    );
    assert!(metrics_command(&["disable"]).status.success());
    assert!(metrics_command(&["disable"]).status.success());
    assert!(!instance.0.join("compose.metrics.yaml").exists());
}

#[test]
fn init_rejects_invalid_image_without_creating_files() {
    let instance = Instance::new();
    let result = instance.init("kitsune-api:0.1.0\nOTHER=unsafe");
    assert!(!result.status.success());
    assert!(!instance.0.exists());
}

#[test]
fn restore_rejects_corrupt_data_before_creating_an_instance() {
    let backup = Instance::new();
    let destination = Instance::new();
    fs::create_dir_all(backup.0.join("data")).unwrap();
    fs::write(backup.0.join("data/database.dump"), "damaged dump").unwrap();
    let manifest = serde_json::json!({
        "format": 1,
        "kitsune_version": env!("CARGO_PKG_VERSION"),
        "api_image": "example.test/kitsune-api:0.1.0",
        "web_image": "example.test/kitsune-web:0.1.0",
        "profile": "lean",
        "sha256": {},
    });
    fs::write(backup.0.join("manifest.json"), manifest.to_string()).unwrap();

    let result = Command::new(env!("CARGO_BIN_EXE_kit"))
        .arg("restore")
        .arg(&backup.0)
        .arg("--directory")
        .arg(&destination.0)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("checksums do not match"));
    assert!(!destination.0.exists());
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
    let (repository, first) = release_repository();
    let event = Uuid::new_v4().to_string();
    let source = |operation: &str, arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_kit"))
            .args(["orchestrate", "source", operation, "--directory"])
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
    git(
        &repository,
        &["commit", "--quiet", "--allow-empty", "-m", "Update release"],
    );
    let second = git(&repository, &["rev-parse", "HEAD"]);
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

#[cfg(unix)]
#[test]
fn connects_a_separate_publisher_to_a_remote_source_and_api() {
    use std::{
        io::{BufRead as _, BufReader, Read as _},
        net::TcpListener,
        os::unix::fs::PermissionsExt as _,
        time::Duration,
    };

    let kit = std::env::var_os("KIT_TEST_RELEASE_BINARY")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_kit").into());
    let instance = Instance::new();
    assert!(
        instance
            .init_with(&kit, "kitsune-api:0.1.0")
            .status
            .success()
    );
    let (repository, first) = release_repository();
    let commands = Instance::new();
    fs::create_dir(&commands.0).unwrap();
    let ssh = commands.0.join("ssh");
    fs::write(
        &ssh,
        "#!/bin/sh\ncase \"$*\" in\n  *'git@fixture.example.test git-upload-pack'*) exec git upload-pack \"$KIT_TEST_REMOTE_REPOSITORY\" ;;\n  *'agent@challenge.example.test env '* ) shift 5; XDG_CONFIG_HOME=\"$KIT_TEST_REMOTE_CONFIG_DIR\" exec sh -c \"$1\" ;;\n  *'agent@challenge.example.test kit orchestrate bandwidth '*|*'agent@challenge.example.test kit orchestrate secret '*|*'operator@platform.example.test kit orchestrate source '*) shift 5; exec sh -c \"$1\" ;;\n  *) exit 1 ;;\nesac\n",
    )
    .unwrap();
    let remote_kit = commands.0.join("kit");
    std::os::unix::fs::symlink(fs::canonicalize(&kit).unwrap(), remote_kit).unwrap();
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o700)).unwrap();
    let mut paths = vec![commands.0.clone()];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let path = std::env::join_paths(paths).unwrap();
    let event = Uuid::new_v4().to_string();
    let config = commands.0.join("config");
    let remote_config = commands.0.join("remote-config");
    let command = || {
        let mut command = Command::new(&kit);
        command
            .current_dir(&commands.0)
            .env("PATH", &path)
            .env("XDG_CONFIG_HOME", &config)
            .env("KIT_TEST_REMOTE_CONFIG_DIR", &remote_config)
            .env("KIT_TEST_REMOTE_REPOSITORY", &repository.0);
        command
    };
    let source = |operation: &str, arguments: &[&str]| {
        let result = command()
            .args(["orchestrate", "source", operation, "--directory"])
            .arg(&instance.0)
            .args(["--event", &event])
            .args(arguments)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        result.stdout
    };
    source(
        "link",
        &[
            "--remote",
            "ssh://git@fixture.example.test/release.git",
            "--branch",
            "release",
        ],
    );
    let revision = || serde_json::from_slice::<serde_json::Value>(&source("check", &[])).unwrap();
    assert_eq!(revision()["commit"], first);
    git(
        &repository,
        &["commit", "--allow-empty", "-m", "Remote update"],
    );
    let second = git(&repository, &["rev-parse", "HEAD"]);
    source("refresh", &["--ssh", "operator@platform.example.test"]);
    assert_eq!(revision()["commit"], second);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let publisher = Instance::new();
    let init = || {
        command()
            .args(["orchestrate", "init"])
            .arg(&publisher.0)
            .args([
                "--event",
                &event,
                "--remote",
                "ssh://git@fixture.example.test/release.git",
                "--branch",
                "release",
                "--runtime-provider",
                "docker",
                "--relay-origin",
                "https://relay.example.test",
                "--bandwidth-kib-per-second",
                "32",
            ])
            .output()
            .unwrap()
    };
    let missing = init();
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("kit config set-origin"));
    assert!(!publisher.0.exists());
    let set_origin = |origin: &str| {
        command()
            .args(["config", "set-origin", origin])
            .output()
            .unwrap()
    };
    assert!(set_origin(&format!("{origin}/")).status.success());
    assert!(!set_origin("http://kitsune.example.test").status.success());
    assert_eq!(
        fs::read_to_string(config.join("kitsune/kit.toml")).unwrap(),
        format!("api_origin = \"{origin}\"\n")
    );
    let initialized = init();
    assert!(
        initialized.status.success(),
        "{}",
        String::from_utf8_lossy(&initialized.stderr)
    );
    assert!(!publisher.0.join("compose.yaml").exists());
    assert!(publisher.0.join("mirror.git").is_dir());
    assert!(!init().status.success());

    let remote_publisher = commands.0.join("challenge host's publisher");
    let initialized = command()
        .args(["orchestrate", "init"])
        .arg(&remote_publisher)
        .args([
            "--ssh",
            "agent@challenge.example.test",
            "--event",
            &event,
            "--remote",
            "ssh://git@fixture.example.test/release.git",
            "--branch",
            "release",
            "--runtime-provider",
            "docker",
            "--agent-name",
            "East host",
            "--relay-origin",
            "https://relay.example.test",
            "--relay-listen",
            "127.0.0.1:33102",
            "--browser-origin",
            "https://play.challenge.test",
            "--browser-listen",
            "127.0.0.1:33103",
            "--bandwidth-kib-per-second",
            "128",
            "--build-builder",
            "test-builder",
            "--build-registry",
            "registry.example.test/challenges",
        ])
        .output()
        .unwrap();
    assert!(
        initialized.status.success(),
        "{}",
        String::from_utf8_lossy(&initialized.stderr)
    );
    let connection: serde_json::Value =
        serde_json::from_slice(&fs::read(remote_publisher.join("publisher.json")).unwrap())
            .unwrap();
    assert_eq!(connection["api_origin"], origin);
    assert_eq!(connection["event"], event);
    assert_eq!(connection["agent_name"], "East host");
    assert_eq!(connection["relay"]["listen"], "127.0.0.1:33102");
    assert_eq!(connection["relay"]["browser"]["listen"], "127.0.0.1:33103");
    assert_eq!(connection["builds"]["builder"], "test-builder");
    assert_eq!(
        fs::read_to_string(remote_publisher.join("bandwidth-kib-per-second")).unwrap(),
        "128\n"
    );
    assert!(remote_publisher.join("mirror.git").is_dir());
    assert!(!remote_config.exists());

    assert!(set_origin("https://unused.example.test").status.success());

    let bandwidth = |args: &[&str]| {
        let result = command()
            .args(["orchestrate", "bandwidth", "--directory"])
            .arg(&publisher.0)
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap()
    };
    assert!(bandwidth(&[]).starts_with("32 KiB/s"));
    assert!(
        bandwidth(&[
            "--ssh",
            "agent@challenge.example.test",
            "--kib-per-second",
            "64",
        ])
        .starts_with("64 KiB/s")
    );
    assert!(bandwidth(&[]).starts_with("64 KiB/s"));
    assert!(bandwidth(&["--unlimited"]).starts_with("Unlimited bandwidth"));

    let secret = |action: &str, arguments: &[&str], input: Option<&[u8]>| {
        let mut command = command();
        command
            .args(["orchestrate", "secret", action, "--directory"])
            .arg(&publisher.0)
            .args(["--challenge", "relay"])
            .args(arguments)
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        if let Some(input) = input {
            child.stdin.take().unwrap().write_all(input).unwrap();
        }
        let result = child.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap()
    };
    secret(
        "set",
        &["--name", "WORKLOAD_KEY"],
        Some(b"private fixture\n"),
    );
    secret(
        "set",
        &[
            "--ssh",
            "agent@challenge.example.test",
            "--preview",
            "--name",
            "WORKLOAD_KEY",
        ],
        Some(b"preview fixture\n"),
    );
    assert_eq!(secret("list", &[], None), "WORKLOAD_KEY\n");
    assert_eq!(secret("list", &["--preview"], None), "WORKLOAD_KEY\n");
    assert_eq!(
        fs::read(
            publisher
                .0
                .join("workload-secrets/relay/preview/WORKLOAD_KEY")
        )
        .unwrap(),
        b"preview fixture"
    );
    secret("remove", &["--name", "WORKLOAD_KEY"], None);
    assert!(secret("list", &[], None).is_empty());
    assert_eq!(secret("list", &["--preview"], None), "WORKLOAD_KEY\n");

    let environment = instance.0.join(".env");
    let contents = fs::read_to_string(&environment).unwrap();
    assert!(contents.contains("KIT_INSTANCE_PUBLIC_ORIGIN=http://localhost:53100"));
    fs::write(
        &environment,
        contents.replace("http://localhost:53100", &origin),
    )
    .unwrap();
    let challenge = Uuid::new_v4();
    let managed = Uuid::new_v4();
    let failed_job = Uuid::new_v4();
    let api_event = event.clone();
    let reviewed = second.clone();
    let api = std::thread::spawn(move || {
        let event = api_event;
        let inventory =
            format!("GET /api/v1/events/{event}/challenges/{challenge}/instances HTTP/1.1");
        let statistics =
            format!("GET /api/v1/events/{event}/challenges/{challenge}/runtime-stats HTTP/1.1");
        let logs = format!(
            "POST /api/v1/events/{event}/challenges/{challenge}/instances/{managed}/logs HTTP/1.1"
        );
        let shared = format!("/api/v1/events/{event}/challenges/{challenge}/shared-instance");
        let replicas = format!("/api/v1/events/{event}/challenges/{challenge}/shared-replicas");
        let pool = format!("/api/v1/events/{event}/runtime/pools/runner");
        let scaling = format!("{pool}/autoscale");
        let agents = format!("/api/v1/events/{event}/runtime/agents");
        let expected = [
            (
                format!("GET /api/v1/events/{event}/challenge-import HTTP/1.1"),
                "200 OK",
                serde_json::json!({"branch":"release", "commit":second}).to_string(),
            ),
            (
                format!(
                    "POST /api/v1/events/{event}/challenge-source/publication-jobs/claim HTTP/1.1"
                ),
                "204 No Content",
                String::new(),
            ),
            (
                format!("GET /api/v1/events/{event}/challenge-source/releases/relay HTTP/1.1"),
                "200 OK",
                r#"{"source_commit":"pinned"}"#.into(),
            ),
            (
                format!("GET /api/v1/events/{event}/challenge-source/publication-jobs HTTP/1.1"),
                "200 OK",
                "[]".into(),
            ),
            (
                format!("GET /api/v1/events/{event}/challenge-source/publication-jobs/{failed_job} HTTP/1.1"),
                "200 OK",
                serde_json::json!({"id":failed_job,"failure":"preview_failed"}).to_string(),
            ),
            (
                format!("POST /api/v1/events/{event}/challenge-source/publication-jobs/{failed_job}/retry HTTP/1.1"),
                "200 OK",
                serde_json::json!({"retry_of":failed_job,"attempts":0}).to_string(),
            ),
            (
                format!("GET /api/v1/events/{event}/challenge-import HTTP/1.1"),
                "200 OK",
                serde_json::json!({"branch":"release","commit":second,"challenges":[{"status":"ready_to_publish"}]}).to_string(),
            ),
            (
                format!("POST /api/v1/events/{event}/challenge-import HTTP/1.1"),
                "200 OK",
                r#"{"imported":0,"published_drafts":1,"skipped":0}"#.into(),
            ),
            (inventory.clone(), "200 OK", r#"{"instances":[]}"#.into()),
            (statistics.clone(), "200 OK", r#"{"pools":[]}"#.into()),
            (
                logs.clone(),
                "200 OK",
                r#"{"output":"ready","truncated":false}"#.into(),
            ),
            (
                format!("POST {shared} HTTP/1.1"),
                "200 OK",
                r#"{"state":"requested"}"#.into(),
            ),
            (
                format!("DELETE {shared} HTTP/1.1"),
                "204 No Content",
                String::new(),
            ),
            (inventory, "200 OK", r#"{"instances":[]}"#.into()),
            (statistics, "200 OK", r#"{"pools":[]}"#.into()),
            (
                logs,
                "200 OK",
                r#"{"output":"ready","truncated":false}"#.into(),
            ),
            (
                format!("POST {shared} HTTP/1.1"),
                "200 OK",
                r#"{"state":"requested"}"#.into(),
            ),
            (
                format!("DELETE {shared} HTTP/1.1"),
                "204 No Content",
                String::new(),
            ),
            (
                format!("GET /api/v1/events/{event}/challenges/{challenge}/instance HTTP/1.1"),
                "204 No Content",
                String::new(),
            ),
            (
                format!("PUT {pool} HTTP/1.1"),
                "200 OK",
                r#"{"pool_id":"runner","operator_limits":{"max_active":2,"max_queued":1,"warm_capacity":1}}"#.into(),
            ),
            (
                format!("GET {pool} HTTP/1.1"),
                "200 OK",
                r#"{"pool_id":"runner","operator_limits":{"max_active":2,"max_queued":1,"warm_capacity":1}}"#.into(),
            ),
            (
                format!("DELETE {pool} HTTP/1.1"),
                "200 OK",
                r#"{"pool_id":"runner","operator_limits":null}"#.into(),
            ),
            (
                format!("PUT {replicas} HTTP/1.1"),
                "200 OK",
                r#"{"desired":2,"maximum":2,"ready":1,"serving":1,"serving_release_id":null}"#
                    .into(),
            ),
            (format!("PUT {scaling} HTTP/1.1"), "200 OK", r#"{"state":"available","recommended_slots":2}"#.into()),
            (format!("GET {scaling} HTTP/1.1"), "200 OK", r#"{"state":"available","recommended_slots":2}"#.into()),
            (format!("DELETE {scaling} HTTP/1.1"), "200 OK", r#"{"state":"disabled","recommended_slots":null}"#.into()),
            (format!("GET {agents} HTTP/1.1"), "200 OK", r#"{"agents":[{"name":"Challenge host","availability":"connected"}],"next_before":null}"#.into()),
        ];
        for (request, status, body) in expected {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim_end(), request);
            let mut authorized = false;
            let mut length = 0;
            loop {
                line.clear();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                authorized |= line
                    .trim_end()
                    .eq_ignore_ascii_case("authorization: Bearer fixture-token");
                if let Some(value) = line.trim_end().strip_prefix("content-length: ") {
                    length = value.parse::<usize>().unwrap();
                }
            }
            assert!(authorized);
            if request.starts_with("PUT ")
                || request.starts_with("POST ") && request.contains("/challenge-import ")
            {
                let mut data = vec![0; length];
                reader.read_exact(&mut data).unwrap();
                let json: serde_json::Value = serde_json::from_slice(&data).unwrap();
                let expected = if request.contains("/challenge-import ") {
                    serde_json::json!({"commit":second,"publish":true})
                } else if request.contains("/shared-replicas ") {
                    serde_json::json!({"replicas":2})
                } else if request.contains("/autoscale ") {
                    serde_json::json!({"min_slots":1,"max_slots":4})
                } else {
                    serde_json::json!({"max_active":2, "max_queued":1, "warm_capacity":1})
                };
                assert_eq!(json, expected);
            }
            write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let with_token = |mut command: Command| {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"fixture-token\n")
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        result.stdout
    };
    for (name, flags) in [("doctor", &[][..]), ("run", &["--once"][..])] {
        let mut entry = command();
        entry
            .args(["orchestrate", name, "--directory"])
            .arg(&publisher.0)
            .args(flags);
        with_token(entry);
    }
    let mut entry = command();
    entry.current_dir(&publisher.0).args([
        "orchestrate",
        "release",
        "status",
        "--event",
        &event,
        "--challenge",
        "relay",
    ]);
    let response: serde_json::Value = serde_json::from_slice(&with_token(entry)).unwrap();
    assert_eq!(response["source_commit"], "pinned");
    let mut entry = command();
    entry
        .args([
            "orchestrate",
            "publication",
            "list",
            "--event",
            &event,
            "--directory",
        ])
        .arg(&instance.0);
    let response: serde_json::Value = serde_json::from_slice(&with_token(entry)).unwrap();
    assert_eq!(response, serde_json::json!([]));
    for (operation, working_directory, field, value) in [
        (
            "status",
            &instance.0,
            "failure",
            serde_json::json!("preview_failed"),
        ),
        (
            "retry",
            &publisher.0,
            "retry_of",
            serde_json::json!(failed_job),
        ),
    ] {
        let mut entry = command();
        entry.current_dir(working_directory).args([
            "orchestrate",
            "publication",
            operation,
            "--event",
            &event,
            "--job",
            &failed_job.to_string(),
        ]);
        let response: serde_json::Value = serde_json::from_slice(&with_token(entry)).unwrap();
        assert_eq!(response[field], value);
    }
    let mut entry = command();
    entry
        .current_dir(&instance.0)
        .args(["orchestrate", "import", "--event", &event]);
    let preview: serde_json::Value = serde_json::from_slice(&with_token(entry)).unwrap();
    assert_eq!(preview["commit"], reviewed);
    assert_eq!(preview["challenges"][0]["status"], "ready_to_publish");
    let mut entry = command();
    entry.current_dir(&publisher.0).args([
        "orchestrate",
        "import",
        "--event",
        &event,
        "--commit",
        &reviewed,
        "--publish",
    ]);
    let result: serde_json::Value = serde_json::from_slice(&with_token(entry)).unwrap();
    assert_eq!(result["published_drafts"], 1);
    for directory in [&instance.0, &publisher.0] {
        for (action, field) in [("instances", "instances"), ("stats", "pools")] {
            let mut entry = command();
            entry
                .current_dir(directory)
                .args([
                    "orchestrate",
                    "challenge",
                    action,
                    "--event",
                    &event,
                    "--challenge",
                ])
                .arg(challenge.to_string());
            let response: serde_json::Value = serde_json::from_slice(&with_token(entry)).unwrap();
            assert_eq!(response[field], serde_json::json!([]));
        }
        let mut entry = command();
        entry
            .current_dir(directory)
            .args([
                "orchestrate",
                "challenge",
                "logs",
                "--event",
                &event,
                "--challenge",
            ])
            .arg(challenge.to_string())
            .arg("--instance")
            .arg(managed.to_string());
        let response: serde_json::Value = serde_json::from_slice(&with_token(entry)).unwrap();
        assert_eq!(
            response,
            serde_json::json!({"output":"ready","truncated":false})
        );
        for (action, expected) in [
            ("start", "{\n  \"state\": \"requested\"\n}"),
            ("stop", "Stop requested"),
        ] {
            let mut entry = command();
            entry
                .current_dir(directory)
                .args([
                    "orchestrate",
                    "challenge",
                    action,
                    "--event",
                    &event,
                    "--challenge",
                ])
                .arg(challenge.to_string());
            assert_eq!(
                String::from_utf8(with_token(entry)).unwrap().trim(),
                expected
            );
        }
    }
    assert!(set_origin(&origin).status.success());
    let mut entry = command();
    entry
        .args([
            "orchestrate",
            "instance",
            "status",
            "--event",
            &event,
            "--challenge",
        ])
        .arg(challenge.to_string());
    assert_eq!(with_token(entry), b"null\n");
    for (directory, action) in [
        (&instance.0, "set"),
        (&publisher.0, "limits"),
        (&commands.0, "reset"),
    ] {
        let mut entry = command();
        entry.current_dir(directory).args([
            "orchestrate",
            "pool",
            action,
            "--event",
            &event,
            "--pool",
            "runner",
        ]);
        if action == "set" {
            entry.args([
                "--max-active",
                "2",
                "--max-queued",
                "1",
                "--warm-capacity",
                "1",
            ]);
        }
        let response: serde_json::Value = serde_json::from_slice(&with_token(entry)).unwrap();
        assert_eq!(response["pool_id"], "runner");
        assert_eq!(response["operator_limits"].is_null(), action == "reset");
        if action != "reset" {
            assert_eq!(response["operator_limits"]["warm_capacity"], 1);
        }
    }
    let mut entry = command();
    entry
        .current_dir(&publisher.0)
        .args([
            "orchestrate",
            "challenge",
            "replicas",
            "--event",
            &event,
            "--challenge",
        ])
        .arg(challenge.to_string())
        .args(["--count", "2"]);
    let response: serde_json::Value = serde_json::from_slice(&with_token(entry)).unwrap();
    assert_eq!(response["desired"], 2);
    for (directory, action) in [
        (&instance.0, "set"),
        (&publisher.0, "status"),
        (&commands.0, "disable"),
    ] {
        let mut entry = command();
        entry.current_dir(directory).args([
            "orchestrate",
            "pool",
            "autoscale",
            action,
            "--event",
            &event,
            "--pool",
            "runner",
        ]);
        if action == "set" {
            entry.args(["--min-slots", "1", "--max-slots", "4"]);
        }
        let response: serde_json::Value = serde_json::from_slice(&with_token(entry)).unwrap();
        assert_eq!(
            response["state"],
            if action == "disable" {
                "disabled"
            } else {
                "available"
            }
        );
    }
    let mut entry = command();
    entry
        .args(["orchestrate", "agents", "--event", &event, "--directory"])
        .arg(&publisher.0);
    let response: serde_json::Value = serde_json::from_slice(&with_token(entry)).unwrap();
    assert_eq!(response["agents"][0]["availability"], "connected");
    api.join().unwrap();

    let systemctl = commands.0.join("systemctl");
    let calls = commands.0.join("service-calls");
    fs::write(
        &systemctl,
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$KIT_TEST_UNIT_CALLS\"\n",
    )
    .unwrap();
    fs::set_permissions(&systemctl, fs::Permissions::from_mode(0o700)).unwrap();
    let service = |action| {
        let mut entry = command();
        entry
            .args(["orchestrate", action, "--directory"])
            .arg(&publisher.0)
            .env("KIT_TEST_UNIT_CALLS", &calls);
        entry
    };
    let before_setup = service("restart").output().unwrap();
    assert!(!before_setup.status.success());
    assert!(String::from_utf8_lossy(&before_setup.stderr).contains("kit orchestrate up first"));
    let mut up = service("up")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    up.stdin
        .take()
        .unwrap()
        .write_all(b"fixture-token\n")
        .unwrap();
    assert!(up.wait_with_output().unwrap().status.success());
    let token = publisher.0.join("api-token");
    assert_eq!(
        fs::metadata(&token).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let unit = fs::read_dir(config.join("systemd/user"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    let unit_text = fs::read_to_string(unit.path()).unwrap();
    assert!(unit_text.contains("orchestrate run --directory"));
    assert!(!unit_text.contains("fixture-token"));
    assert!(
        service("restart")
            .stdin(Stdio::null())
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(fs::read(&token).unwrap(), b"fixture-token");
    assert!(service("down").output().unwrap().status.success());
    let name = unit.file_name();
    let name = name.to_str().unwrap();
    assert_eq!(
        fs::read_to_string(&calls).unwrap(),
        format!(
            "--user daemon-reload\n--user enable {name}\n--user restart {name}\n--user is-failed --quiet {name}\n--user reset-failed {name}\n--user restart {name}\n--user disable --now {name}\n"
        )
    );

    let journalctl = commands.0.join("journalctl");
    fs::write(&journalctl, "#!/bin/sh\nprintf '%s\\n' \"$*\"\n").unwrap();
    fs::set_permissions(journalctl, fs::Permissions::from_mode(0o700)).unwrap();
    let logs = service("logs").args(["--lines", "25"]).output().unwrap();
    assert!(logs.status.success());
    assert_eq!(
        String::from_utf8(logs.stdout).unwrap(),
        format!("--user --unit {name} --lines 25 --no-pager\n")
    );

    fs::write(ssh, "#!/bin/sh\nprintf '%s\\n' \"$@\"\n").unwrap();
    for action in ["down", "restart", "doctor", "logs"] {
        let mut remote = command();
        remote.args([
            "orchestrate",
            action,
            "--ssh",
            "kit@challenge.example.test",
            "--directory",
            "/srv/kitsune/event's agent",
        ]);
        let suffix = if action == "logs" {
            remote.args(["--lines", "25"]);
            " '--lines' '25'"
        } else {
            ""
        };
        let result = remote.output().unwrap();
        assert!(result.status.success());
        assert!(String::from_utf8(result.stdout).unwrap().ends_with(&format!(
            "kit orchestrate {action} --directory '/srv/kitsune/event'\\''s agent'{suffix}\n"
        )));
    }
}

#[test]
fn source_settings_are_private_and_updates_preserve_each_other() {
    let instance = Instance::new();
    assert!(instance.init("kitsune-api:0.1.0").status.success());
    let (repository, _) = release_repository();
    let event = Uuid::new_v4();
    let second_event = Uuid::new_v4();
    let source = |operation: &str, event: Uuid| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_kit"));
        command
            .args(["orchestrate", "source", operation, "--directory"])
            .arg(&instance.0)
            .arg("--event")
            .arg(event.to_string());
        command
    };
    for event in [event, second_event] {
        assert!(
            source("link", event)
                .arg("--repository")
                .arg(&repository.0)
                .args(["--branch", "release"])
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    let run = |operation: &str, event, args: &[&str], input: &str| {
        let mut child = source(operation, event)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child
    };
    let sign = "a-long-literal-$github=push#secret";
    let answer = "  answer$with\\punctuation=\"quotes\" # ☃  ";
    let answer_args = ["--name", "PAPER_TRAIL_FLAG"];
    let signed = run("webhook", event, &["--repository-id", "12345"], sign);
    let answered = run("answer", event, &answer_args, &format!("{answer}\r\n"));
    for (child, value) in [(signed, sign), (answered, answer)] {
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "setting command failed");
        assert!(output.stderr.is_empty());
        assert!(!String::from_utf8_lossy(&output.stdout).contains(value));
    }
    let path = instance.0.join(".challenge.env");
    let contents = fs::read_to_string(&path).unwrap();
    let event_key = event.simple().to_string().to_ascii_uppercase();
    assert!(contents.contains(&format!("KITSUNE_GIT_WEBHOOK_{event_key}={sign}\n")));
    assert!(contents.contains(&format!(
        "KITSUNE_IMPORT_{event_key}_PAPER_TRAIL_FLAG={answer}\n"
    )));
    assert!(contents.contains(&format!(
        "KITSUNE__CHALLENGE_SOURCES__{event}__GITHUB_REPOSITORY_ID=12345\n"
    )));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    for invalid in [
        run("webhook", second_event, &["--repository-id", "67890"], sign),
        run("answer", event, &answer_args, "another\nSECRET=value\n"),
        run("answer", Uuid::new_v4(), &answer_args, answer),
    ] {
        let output = invalid.wait_with_output().unwrap();
        assert!(!output.status.success());
        assert!(!String::from_utf8_lossy(&output.stderr).contains(sign));
        assert!(!String::from_utf8_lossy(&output.stderr).contains(answer));
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), contents);
}

fn release_repository() -> (Instance, String) {
    let repository = Instance::new();
    fs::create_dir(&repository.0).unwrap();
    git(
        &repository,
        &["init", "--quiet", "--initial-branch=release"],
    );
    fs::write(
        repository.0.join("event.yml"),
        "version: 1\nchallenges: []\n",
    )
    .unwrap();
    git(&repository, &["add", "event.yml"]);
    git(
        &repository,
        &["commit", "--quiet", "-m", "Add event catalog"],
    );
    let commit = git(&repository, &["rev-parse", "HEAD"]);
    (repository, commit)
}

fn git(repository: &Instance, arguments: &[&str]) -> String {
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
}
