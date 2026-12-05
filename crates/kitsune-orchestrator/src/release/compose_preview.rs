//! Compile a pinned Compose workload into a disposable preview definition.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use chrono::{DateTime, Utc};
use kitsune_core::instances::RuntimePool;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest as _, Sha256};

use super::{
    DeliveryMode, MAX_WORKLOAD_BYTES, Provider, Readiness, ReleaseError, ReleaseSource,
    git::GitRevision, identifier, manifest, resolve,
};

const SERVICE_FIELDS: &[&str] = &[
    "image",
    "command",
    "entrypoint",
    "environment",
    "depends_on",
    "healthcheck",
    "volumes",
    "user",
    "working_dir",
    "init",
    "stop_grace_period",
    "expose",
    "secrets",
];

#[derive(Deserialize, Serialize)]
pub struct ComposePreview {
    pub source_commit: String,
    pub challenge_id: String,
    pub delivery: DeliveryMode,
    pub provider: Provider,
    pub eligible_pools: Vec<String>,
    pub pools: Vec<RuntimePool>,
    pub opens_at: Option<DateTime<Utc>>,
    pub retires_at: Option<DateTime<Utc>>,
    pub service: String,
    pub port: u16,
    pub readiness: Readiness,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub browser: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<String>,
    pub workload: Value,
}

impl ComposePreview {
    /// Resolve the named challenge and workload from an exact Git commit.
    pub fn load(repository: &Path, commit: &str, challenge: &str) -> Result<Self, ReleaseError> {
        Self::load_with_images(repository, commit, challenge, &BTreeMap::new())
    }

    /// Resolve declared build aliases against immutable image references from the publisher.
    pub fn load_with_images(
        repository: &Path,
        commit: &str,
        challenge: &str,
        images: &BTreeMap<String, String>,
    ) -> Result<Self, ReleaseError> {
        let release = ReleaseSource::validate(repository, commit)?;
        let source = release.challenges.get(challenge).ok_or_else(|| {
            ReleaseError::at(
                "event.yml",
                "challenges",
                "challenge is absent from this commit",
            )
        })?;
        let runtime = source.managed.as_ref().ok_or_else(|| {
            ReleaseError::at(
                &source.manifest,
                "delivery",
                "select a managed challenge to preview",
            )
        })?;
        if !matches!(runtime.provider, Provider::Docker | Provider::Podman) {
            return Err(ReleaseError::at(
                &source.manifest,
                "delivery.provider",
                "this preview command requires a Compose provider",
            ));
        }
        if images.len() != runtime.builds.len()
            || !runtime.builds.iter().all(|build| {
                images
                    .get(&build.image)
                    .is_some_and(|image| pinned_image(image))
            })
        {
            return Err(ReleaseError::at(
                &source.manifest,
                "delivery.builds",
                "supply a pinned image digest for every declared build",
            ));
        }
        let path = resolve(&source.manifest, "delivery.workload", &runtime.workload)?;
        let revision = GitRevision::open(repository, &release.commit)?;
        let (contents, _) = revision.read_text(&path, MAX_WORKLOAD_BYTES)?;
        let workload = compile(&path, &contents, &runtime.service, images, &runtime.secrets)?;
        Ok(Self {
            source_commit: release.commit,
            challenge_id: challenge.into(),
            delivery: source.delivery,
            provider: runtime.provider,
            eligible_pools: source.eligible_pools.clone(),
            pools: source.pool_policy.clone(),
            opens_at: source.opens_at,
            retires_at: source.retires_at,
            service: runtime.service.clone(),
            port: runtime.port,
            readiness: runtime.readiness.clone(),
            browser: runtime.browser,
            secrets: runtime.secrets.clone(),
            workload,
        })
    }

    /// Identify the exact validated artifact, including the route and pinned workload.
    pub fn digest(&self) -> Result<String, serde_json::Error> {
        let mut canonical = serde_json::to_value(self)?;
        canonical.sort_all_objects();
        Ok(hex::encode(Sha256::digest(serde_json::to_vec(&canonical)?)))
    }
}

fn compile(
    path: &str,
    source: &str,
    gateway: &str,
    images: &BTreeMap<String, String>,
    secret_names: &[String],
) -> Result<Value, ReleaseError> {
    let mut document: Map<String, Value> = manifest::decode(path, source)?;
    if document
        .keys()
        .any(|key| !matches!(key.as_str(), "services" | "volumes"))
    {
        return Err(ReleaseError::at(
            path,
            "",
            "preview supports only services and project-local volumes",
        ));
    }
    let volumes = document.remove("volumes").unwrap_or_else(|| json!({}));
    let volumes = volumes
        .as_object()
        .ok_or_else(|| ReleaseError::at(path, "volumes", "expected project-local named volumes"))?;
    if volumes.iter().any(|(name, volume)| {
        !identifier(name) || !(volume.is_null() || volume.as_object().is_some_and(Map::is_empty))
    }) {
        return Err(ReleaseError::at(
            path,
            "volumes",
            "use empty declarations for project-local named volumes",
        ));
    }
    let services = document
        .get_mut("services")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| ReleaseError::at(path, "services", "expected a service map"))?;
    if !(1..=8).contains(&services.len()) || !services.contains_key(gateway) {
        return Err(ReleaseError::at(
            path,
            "services",
            "include the player-facing service in a stack of at most eight services",
        ));
    }
    let mut used_images = BTreeSet::new();
    let mut mounted_secrets = BTreeSet::new();
    for (name, definition) in services.iter_mut() {
        if !identifier(name) {
            return Err(ReleaseError::at(
                path,
                "services",
                "expected lowercase service identifiers",
            ));
        }
        let field = format!("services.{name}");
        let service = definition
            .as_object_mut()
            .ok_or_else(|| ReleaseError::at(path, &field, "expected a service mapping"))?;
        if let Some(alias) = service.get("image").and_then(Value::as_str)
            && let Some(reference) = images.get(alias)
        {
            used_images.insert(alias.to_owned());
            service.insert("image".into(), json!(reference));
        }
        validate_service(path, &field, service, volumes)?;
        if let Some(mounts) = service.get("secrets") {
            validate_secrets(path, &field, mounts, secret_names, &mut mounted_secrets)?;
        }
        for value in service.values_mut() {
            escape_interpolation(value);
        }
        service.insert("cap_drop".into(), json!(["ALL"]));
        service.insert(
            "cap_add".into(),
            json!([
                "CHOWN",
                "DAC_OVERRIDE",
                "FOWNER",
                "SETGID",
                "SETUID",
                "NET_BIND_SERVICE"
            ]),
        );
        service.insert("security_opt".into(), json!(["no-new-privileges:true"]));
        service.insert("mem_limit".into(), json!("512m"));
        service.insert("pids_limit".into(), json!(128));
        service.insert("cpus".into(), json!(1));
    }
    if used_images.len() != images.len() {
        return Err(ReleaseError::at(
            path,
            "services",
            "each build must be used as a service image",
        ));
    }
    if let Some(name) = secret_names
        .iter()
        .find(|name| !mounted_secrets.contains(*name))
    {
        return Err(ReleaseError::at(
            path,
            "services",
            format!("mount the declared secret {name} in at least one service"),
        ));
    }
    let mut workload = json!({
        "services": services, "volumes": volumes, "networks": {"default": {"internal": true}}
    });
    if !secret_names.is_empty() {
        workload["secrets"] = Value::Object(
            secret_names
                .iter()
                .map(|name| (name.clone(), json!({"file": format!("./secrets/{name}")})))
                .collect(),
        );
    }
    Ok(workload)
}

fn validate_secrets(
    path: &str,
    service: &str,
    mounts: &Value,
    declared: &[String],
    used: &mut BTreeSet<String>,
) -> Result<(), ReleaseError> {
    let error = || {
        ReleaseError::at(
            path,
            &format!("{service}.secrets"),
            "list unique secret names declared in delivery.secrets",
        )
    };
    let mut names = BTreeSet::new();
    for mount in mounts.as_array().ok_or_else(error)? {
        let name = mount.as_str().ok_or_else(error)?;
        if !declared.iter().any(|declared| declared == name) || !names.insert(name) {
            return Err(error());
        }
        used.insert(name.to_owned());
    }
    Ok(())
}

fn validate_service(
    path: &str,
    field: &str,
    service: &Map<String, Value>,
    volumes: &Map<String, Value>,
) -> Result<(), ReleaseError> {
    if let Some(key) = service
        .keys()
        .find(|key| !SERVICE_FIELDS.contains(&key.as_str()))
    {
        return Err(ReleaseError::at(
            path,
            &format!("{field}.{key}"),
            "field is unsupported in an isolated preview",
        ));
    }
    if !service
        .get("image")
        .and_then(Value::as_str)
        .is_some_and(pinned_image)
    {
        return Err(ReleaseError::at(
            path,
            &format!("{field}.image"),
            "pin the image with a sha256 digest",
        ));
    }
    if let Some(environment) = service.get("environment")
        && !environment.as_object().is_some_and(|values| {
            values
                .values()
                .all(|value| value.is_string() || value.is_number() || value.is_boolean())
        })
    {
        return Err(ReleaseError::at(
            path,
            &format!("{field}.environment"),
            "use explicit environment values in a mapping",
        ));
    }
    if let Some(mounts) = service.get("volumes")
        && !mounts
            .as_array()
            .is_some_and(|mounts| mounts.iter().all(|mount| named_mount(mount, volumes)))
    {
        return Err(ReleaseError::at(
            path,
            &format!("{field}.volumes"),
            "mount only a declared named volume into an absolute container directory",
        ));
    }
    Ok(())
}

fn pinned_image(value: &str) -> bool {
    let Some((name, digest)) = value.split_once("@sha256:") else {
        return false;
    };
    name.starts_with(|character: char| character.is_ascii_alphanumeric())
        && name.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'-' | b'_' | b':')
        })
        && digest.len() == 64
        && digest
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn named_mount(mount: &Value, volumes: &Map<String, Value>) -> bool {
    let Some(mount) = mount.as_str() else {
        return false;
    };
    let mut parts = mount.split(':');
    let (Some(volume), Some(target)) = (parts.next(), parts.next()) else {
        return false;
    };
    volumes.contains_key(volume)
        && target.starts_with('/')
        && target[1..].split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && !part
                    .chars()
                    .any(|value| value.is_control() || matches!(value, '$' | '\\'))
        })
        && matches!(parts.next(), None | Some("ro" | "rw"))
        && parts.next().is_none()
}

fn escape_interpolation(value: &mut Value) {
    match value {
        Value::String(value) if value.contains('$') => *value = value.replace('$', "$$"),
        Value::Array(values) => values.iter_mut().for_each(escape_interpolation),
        Value::Object(values) => values.values_mut().for_each(escape_interpolation),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: &str = "example.test/service@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn compile(path: &str, source: &str, gateway: &str) -> Result<Value, ReleaseError> {
        super::compile(path, source, gateway, &BTreeMap::new(), &[])
    }

    #[test]
    fn keeps_gateway_and_data_inside_the_project() {
        let source = format!(
            "services:\n  gateway:\n    image: {IMAGE}\n  data:\n    image: {IMAGE}\n    environment: {{PASSWORD: '$HOST_SECRET'}}\n    volumes: ['state:/var/lib/state']\nvolumes:\n  state: {{}}\n"
        );
        let compiled = compile("compose.yml", &source, "gateway").unwrap();
        let services = &compiled["services"];
        assert!(services["gateway"].get("ports").is_none());
        assert!(services["data"].get("ports").is_none());
        assert_eq!(services["data"]["environment"]["PASSWORD"], "$$HOST_SECRET");
        assert_eq!(services["data"]["cap_drop"], json!(["ALL"]));
        assert_eq!(services["data"]["pids_limit"], 128);
        assert_eq!(compiled["networks"]["default"]["internal"], true);
        assert_eq!(compiled["volumes"]["state"], json!({}));
    }

    #[test]
    fn substitutes_only_used_digest_pinned_build_images() {
        let source = "services:\n  gateway:\n    image: built-gateway\n";
        let images = BTreeMap::from([("built-gateway".into(), IMAGE.into())]);
        let workload = super::compile("compose.yml", source, "gateway", &images, &[]).unwrap();
        assert_eq!(workload["services"]["gateway"]["image"], IMAGE);
        assert!(
            super::compile(
                "compose.yml",
                source,
                "gateway",
                &BTreeMap::from([("built-gateway".into(), "bad:latest".into())]),
                &[],
            )
            .is_err()
        );
        assert!(
            super::compile(
                "compose.yml",
                &source.replace("built-gateway", IMAGE),
                "gateway",
                &images,
                &[],
            )
            .is_err()
        );
    }

    #[test]
    fn compiles_only_service_mounts_of_declared_secret_files() {
        let source = format!(
            "services:\n  gateway:\n    image: {IMAGE}\n    secrets: [WORKLOAD_KEY]\n  data:\n    image: {IMAGE}\n"
        );
        let declared = ["WORKLOAD_KEY".into()];
        let artifact = super::compile(
            "compose.yml",
            &source,
            "gateway",
            &BTreeMap::new(),
            &declared,
        )
        .unwrap();
        assert_eq!(
            artifact["secrets"]["WORKLOAD_KEY"]["file"],
            "./secrets/WORKLOAD_KEY"
        );
        assert_eq!(
            artifact["services"]["gateway"]["secrets"],
            json!(["WORKLOAD_KEY"])
        );
        assert!(artifact["services"]["data"].get("secrets").is_none());
        for mounts in [
            "[]",
            "[OTHER_KEY]",
            "[WORKLOAD_KEY, WORKLOAD_KEY]",
            "[{source: WORKLOAD_KEY, target: /var/run/key}]",
        ] {
            let invalid = source.replace("[WORKLOAD_KEY]", mounts);
            assert!(
                super::compile(
                    "compose.yml",
                    &invalid,
                    "gateway",
                    &BTreeMap::new(),
                    &declared
                )
                .is_err()
            );
        }
        let host_file = format!("{source}secrets: {{WORKLOAD_KEY: {{file: /var/run/key}}}}\n");
        assert!(
            super::compile(
                "compose.yml",
                &host_file,
                "gateway",
                &BTreeMap::new(),
                &declared
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_fields_that_escape_the_preview_boundary() {
        let base = format!("services:\n  gateway:\n    image: {IMAGE}\n");
        for field in [
            "privileged: true",
            "devices: ['/dev/sda:/dev/sda']",
            "network_mode: host",
            "volumes: ['/var/run/docker.sock:/var/run/docker.sock']",
            "env_file: /etc/environment",
            "environment: {PASSWORD: null}",
            "extends: {file: /etc/compose.yml, service: privileged}",
        ] {
            assert!(
                compile("compose.yml", &format!("{base}    {field}\n"), "gateway").is_err(),
                "{field}"
            );
        }
        assert!(
            compile(
                "compose.yml",
                &base.replace(IMAGE, "example.test/service:latest"),
                "gateway"
            )
            .is_err()
        );
        assert!(
            compile(
                "compose.yml",
                &format!("{base}include: ['/etc/compose.yml']\n"),
                "gateway"
            )
            .is_err()
        );
        assert!(
            compile(
                "compose.yml",
                &format!("{base}volumes:\n  state: {{external: true}}\n"),
                "gateway"
            )
            .is_err()
        );
    }
}
