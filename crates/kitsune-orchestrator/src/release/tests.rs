use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use super::{DeliveryMode, ImageBuildPlan, Provider, ReleaseSource};

const EVENT: &str = "\
version: 1
opens_at: 2026-12-01T10:00:00Z
retires_at: 2026-12-01T15:00:00Z
pools:
  - id: compose-west
    provider: docker
    enabled: true
    max_active: 6
    max_queued: 10
    warm_capacity: 2
  - id: kube-north
    provider: kubernetes
    enabled: true
    max_active: 6
    max_queued: 10
  - id: podman-west
    provider: podman
    enabled: true
    max_active: 6
    max_queued: 10
  - id: nomad-north
    provider: nomad
    enabled: true
    max_active: 6
    max_queued: 10
challenges:
  - manifest: relay/challenge.yml
  - manifest: radio/challenge.yml
";

const RELAY: &str = "\
version: 1
id: relay
name: Relay
category: Web
description: Request a dedicated relay.
attachments: [relay.txt]
hints:
  - { id: 1, content: Start with the relay, cost: 0 }
scoring: { kind: static, points: 100 }
verification: { kind: instance_flag }
delivery:
  mode: on_demand
  provider: docker
  workload: compose.yaml
  service: gateway
  port: 8080
  readiness: { type: http, path: /health }
  builds:
    - { image: gateway, context: gateway, dockerfile: Dockerfile }
  secrets: [SAMPLE_KEY]
";

const RADIO: &str = "\
version: 1
id: radio
name: Radio
category: Puzzles
description: Tune the radio.
scoring: { kind: dynamic, initial: 500, minimum: 100, decay: 20 }
verification: { kind: secret, secret: RADIO_FLAG }
delivery:
  mode: shared
  provider: kubernetes
  workload: workload.yml
  service: radio
  port: 9090
  readiness: { type: tcp }
";

struct Repository(PathBuf);

impl Repository {
    fn new() -> Self {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "kitsune-release-{}-{nonce}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        let repository = Self(path);
        repository.git(&["init", "--object-format=sha1", "--quiet"]);
        repository.write("event.yml", EVENT);
        repository.write("relay/challenge.yml", RELAY);
        repository.write(
            "relay/compose.yaml",
            "x-common: &common\n  image: gateway\nservices:\n  gateway:\n    <<: *common\n",
        );
        repository.write("relay/relay.txt", "player attachment\n");
        repository.write(
            "relay/gateway/Dockerfile",
            "FROM scratch\nCOPY index.html /\n",
        );
        repository.write("relay/gateway/index.html", "hello\n");
        repository.write("radio/challenge.yml", RADIO);
        repository.write("radio/workload.yml", "apiVersion: v1\nkind: Service\nmetadata: { name: radio }\n---\napiVersion: apps/v1\nkind: Deployment\n");
        repository
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn git(&self, args: &[&str]) -> String {
        let result = Command::new("git")
            .current_dir(&self.0)
            .args([
                "-c",
                "user.name=Kitsune tests",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    }

    fn commit(&self) -> String {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "-m", "Release fixture"]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn validate(&self, commit: &str) -> ReleaseSource {
        ReleaseSource::validate(&self.0, commit).expect("valid Git source")
    }

    fn invalid(&self) -> String {
        ReleaseSource::validate(&self.0, &self.commit())
            .expect_err("invalid Git source")
            .to_string()
    }
}

impl Drop for Repository {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
#[test]
fn build_inputs_reject_symlinks_in_the_committed_tree() {
    let repository = Repository::new();
    let first = repository.commit();
    let build = ImageBuildPlan::load(&repository.0, &first, "relay").unwrap();
    assert_eq!(build.inputs[0].dockerfile, "Dockerfile");
    std::os::unix::fs::symlink("/etc/hosts", repository.0.join("relay/gateway/host.txt")).unwrap();
    let second = repository.commit();
    let output = repository.0.join("build.tar");
    build.inputs[0]
        .archive(&repository.0, &first, fs::File::create(&output).unwrap())
        .unwrap();
    assert!(fs::metadata(&output).unwrap().len() > 0);
    let error = build.inputs[0]
        .archive(&repository.0, &second, fs::File::create(&output).unwrap())
        .unwrap_err();
    assert!(error.to_string().contains("only regular committed files"));
    assert_eq!(fs::metadata(&output).unwrap().len(), 0);
}

#[test]
fn validates_mixed_providers_from_commit_objects_and_detects_release_inputs() {
    let repository = Repository::new();
    let first = repository.commit();
    let previous = repository.validate(&first);
    assert_eq!(
        previous.challenges["relay"].provider,
        Some(Provider::Docker)
    );
    assert_eq!(
        previous.challenges["relay"].eligible_pools,
        ["compose-west"]
    );
    assert_eq!(
        previous.challenges["radio"].provider,
        Some(Provider::Kubernetes)
    );
    assert_eq!(previous.challenges["radio"].delivery, DeliveryMode::Shared);
    assert_eq!(
        previous.changes_since(&previous).changed,
        Vec::<&str>::new()
    );

    repository.write("relay/gateway/index.html", "changed build input\n");
    repository.write("unrelated.txt", "unrelated\n");
    let second = repository.commit();
    repository.write("event.yml", "uncommitted and invalid\n");
    let current = repository.validate(&second);
    assert_eq!(current.changes_since(&previous).changed, ["relay"]);
    assert!(ReleaseSource::validate(&repository.0, "HEAD").is_err());
    assert!(ReleaseSource::validate(&repository.0, &first[..12]).is_err());
    let blob = repository.git(&["rev-parse", &format!("{first}:event.yml")]);
    assert!(
        ReleaseSource::validate(&repository.0, &blob)
            .unwrap_err()
            .to_string()
            .contains("must be a commit")
    );

    repository.write(
        "event.yml",
        &EVENT.replace(
            "max_active: 6\n    max_queued: 10\n    warm_capacity",
            "max_active: 7\n    max_queued: 10\n    warm_capacity",
        ),
    );
    let third = repository.validate(&repository.commit());
    assert_eq!(third.changes_since(&current).changed, ["relay"]);

    repository.write("relay/relay.txt", "updated attachment\n");
    let fourth = repository.validate(&repository.commit());
    assert_eq!(fourth.changes_since(&third).changed, ["relay"]);
}

#[test]
fn browser_delivery_requires_http_readiness() {
    let repository = Repository::new();
    let browser = RELAY.replace("  readiness:", "  browser: true\n  readiness:");
    repository.write("relay/challenge.yml", &browser);
    let source = repository.validate(&repository.commit());
    assert!(source.challenges["relay"].managed.as_ref().unwrap().browser);
    repository.write(
        "relay/challenge.yml",
        &browser.replace("{ type: http, path: /health }", "{ type: tcp }"),
    );
    assert!(repository.invalid().contains("delivery.browser"));
}

#[test]
fn reads_yaml_extension_and_keeps_content_out_of_cli_projection() {
    let repository = Repository::new();
    repository.write(
        "event.yml",
        &EVENT.replace("relay/challenge.yml", "relay/challenge.yaml"),
    );
    repository.write("relay/challenge.yaml", RELAY);
    let source = repository.validate(&repository.commit());
    assert_eq!(
        source.challenges["relay"].content.attachments,
        ["relay.txt"]
    );
    assert_eq!(source.challenges["relay"].content.name, "Relay");
    let report = serde_json::to_value(&source).expect("serialize report");
    assert!(report["challenges"]["relay"].get("content").is_none());
}

#[test]
fn resolves_only_the_named_local_branch_in_a_bare_repository() {
    let repository = Repository::new();
    let first = repository.commit();
    repository.git(&["branch", "release/stable", &first]);
    repository.git(&["tag", "release/latest", &first]);
    repository.write("relay/relay.txt", "change on the working branch\n");
    let second = repository.commit();
    repository.git(&["clone", "--quiet", "--bare", ".", "mirror.git"]);

    let mirror = repository.0.join("mirror.git");
    let stable = ReleaseSource::validate_branch(&mirror, "release/stable").unwrap();
    assert_eq!(stable.commit, first);
    assert_ne!(stable.commit, second);
    assert!(ReleaseSource::verify_branch_revision(&mirror, "release/stable", &second).is_err());
    let current_branch = repository.git(&["branch", "--show-current"]);
    ReleaseSource::verify_branch_revision(&mirror, &current_branch, &first).unwrap();
    ReleaseSource::verify_branch_revision(&mirror, &current_branch, &second).unwrap();
    assert!(ReleaseSource::validate_branch(&mirror, "release/latest").is_err());
    assert!(ReleaseSource::validate_branch(&mirror, "../release/stable").is_err());
    assert!(ReleaseSource::validate(&repository.0.join("relay"), &first).is_err());
}

#[test]
fn supports_external_content_podman_and_nomad_and_reports_retirement() {
    let repository = Repository::new();
    let previous = repository.validate(&repository.commit());
    repository.write("event.yml", &EVENT.replace("  - manifest: radio/challenge.yml", "  - manifest: antenna/challenge.yml\n  - manifest: beacon/challenge.yml\n  - manifest: switch/challenge.yml"));
    repository.write(
        "relay/challenge.yml",
        &RELAY.replace("provider: docker", "provider: podman"),
    );
    let catalog_content = RADIO.split_once("delivery:").unwrap().0;
    let antenna = catalog_content.replace("id: radio", "id: antenna");
    let beacon = catalog_content.replace("id: radio", "id: beacon");
    repository.write(
        "antenna/challenge.yml",
        &format!("{antenna}delivery: {{ mode: content }}\n"),
    );
    repository.write(
        "beacon/challenge.yml",
        &format!(
            "{beacon}delivery: {{ mode: external, connection: 'tcp://beacon.example:9090' }}\n"
        ),
    );
    repository.write(
        "switch/challenge.yml",
        &RADIO
            .replace("id: radio", "id: switch")
            .replace("provider: kubernetes", "provider: nomad")
            .replace("workload: workload.yml", "workload: nomad.hcl"),
    );
    repository.write("switch/nomad.hcl", "job \"switch\" {}\n");
    let current = repository.validate(&repository.commit());
    let changes = current.changes_since(&previous);
    assert_eq!(changes.changed, ["relay"]);
    assert_eq!(changes.added, ["antenna", "beacon", "switch"]);
    assert_eq!(changes.removed, ["radio"]);
    assert_eq!(
        current.challenges["antenna"].delivery,
        DeliveryMode::Content
    );
    assert_eq!(
        current.challenges["beacon"].delivery,
        DeliveryMode::External
    );
    assert!(current.challenges["beacon"].eligible_pools.is_empty());
    assert_eq!(current.challenges["switch"].provider, Some(Provider::Nomad));
    assert_eq!(current.challenges["relay"].provider, Some(Provider::Podman));
}

#[test]
fn reports_invalid_provider_delivery_and_source_files_at_the_declared_field() {
    let repository = Repository::new();
    repository.write(
        "relay/challenge.yml",
        &RELAY.replace("workload: compose.yaml", "workload: ../event.yml"),
    );
    assert!(
        repository
            .invalid()
            .contains("relay/challenge.yml:delivery.workload")
    );

    repository.write("relay/challenge.yml", RELAY);
    repository.write(
        "radio/challenge.yml",
        &RADIO.replace("kind: secret, secret: RADIO_FLAG", "kind: instance_flag"),
    );
    assert!(
        repository
            .invalid()
            .contains("radio/challenge.yml:verification.kind")
    );

    repository.write("radio/challenge.yml", RADIO);
    repository.write(
        "event.yml",
        &EVENT.replace(
            "provider: docker\n    enabled: true",
            "provider: docker\n    enabled: false",
        ),
    );
    assert!(
        repository
            .invalid()
            .contains("relay/challenge.yml:delivery.provider")
    );

    repository.write("event.yml", EVENT);
    repository.write("relay/compose.yaml", "apiVersion: v1\nkind: Service\n");
    assert!(repository.invalid().contains("must declare services"));

    repository.write("relay/compose.yaml", "services: [\n");
    assert!(repository.invalid().contains("invalid YAML"));

    let catalog_content = RADIO.split_once("delivery:").unwrap().0;
    repository.write(
        "radio/challenge.yml",
        &format!("{catalog_content}delivery: {{ mode: content, provider: kubernetes }}\n"),
    );
    repository.write("relay/compose.yaml", "services: {}\n");
    assert!(
        repository
            .invalid()
            .contains("radio/challenge.yml:delivery")
    );
}

#[cfg(unix)]
#[test]
fn refuses_symlink_attachments_in_the_git_tree() {
    let repository = Repository::new();
    let attachment = repository.0.join("relay/relay.txt");
    fs::remove_file(&attachment).unwrap();
    std::os::unix::fs::symlink("/dev/null", attachment).unwrap();
    let error = repository.invalid();
    assert!(error.contains("attachments[0]"));
    assert!(error.contains("expected a regular tracked file"));
}

#[test]
fn duplicate_and_expansion_sensitive_declarations_fail_without_echoing_values() {
    let repository = Repository::new();
    repository.write("event.yml", &format!("{EVENT}version: 1\n"));
    assert!(
        repository
            .invalid()
            .contains("event.yml: invalid YAML at line")
    );
    repository.write(
        "event.yml",
        &EVENT.replace("version: 1", "version: &version 1"),
    );
    assert!(
        repository
            .invalid()
            .contains("YAML anchors, aliases, and explicit tags")
    );
    repository.write("event.yml", EVENT);
    repository.write(
        "radio/challenge.yml",
        &RADIO.replace("kind: secret", "kind: any-inline-secret"),
    );
    let error = repository.invalid();
    assert!(error.contains("radio/challenge.yml:verification"));
    assert!(!error.contains("any-inline-secret"));
}
