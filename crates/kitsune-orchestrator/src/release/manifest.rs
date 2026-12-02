use chrono::{DateTime, Utc};
use kitsune_core::{challenge::Hint, scoring::ScoringRule};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use yaml_rust2::{
    Yaml, YamlLoader,
    parser::{Event, Parser},
};

use super::ReleaseError;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Docker,
    Podman,
    Kubernetes,
    Nomad,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct EventManifest {
    pub version: u32,
    pub opens_at: Option<DateTime<Utc>>,
    pub retires_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub pools: Vec<Pool>,
    pub challenges: Vec<Membership>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Pool {
    pub id: String,
    pub provider: Provider,
    pub enabled: bool,
    pub max_active: u32,
    pub max_queued: u32,
    #[serde(default)]
    pub warm_capacity: u32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Membership {
    pub manifest: String,
    pub opens_at: Option<DateTime<Utc>>,
    pub retires_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ChallengeManifest {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    #[serde(default)]
    pub attachments: Vec<String>,
    #[serde(default)]
    pub hints: Vec<Hint>,
    pub scoring: ScoringRule,
    pub verification: Verification,
    pub delivery: Delivery,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Verification {
    Secret { secret: String },
    InstanceFlag {},
    Manual {},
}

#[derive(Debug, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Delivery {
    Content {},
    External { connection: String },
    Shared(Managed),
    OnDemand(Managed),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Managed {
    pub provider: Provider,
    pub workload: String,
    pub service: String,
    pub port: u16,
    pub readiness: Readiness,
    #[serde(default)]
    pub builds: Vec<ImageBuild>,
    #[serde(default)]
    pub secrets: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Readiness {
    Tcp {},
    Http { path: String },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct ImageBuild {
    pub image: String,
    pub context: String,
    pub dockerfile: String,
}

pub(super) fn decode<T: DeserializeOwned>(path: &str, contents: &str) -> Result<T, ReleaseError> {
    // Reject aliases before loading the tree. Expanding nested aliases can use
    // far more memory than the Git blob that contains them.
    let mut parser = Parser::new_from_str(contents);
    let mut depth = 0_u32;
    loop {
        let (event, mark) = parser
            .next_token()
            .map_err(|error| yaml_error(path, &error))?;
        match event {
            Event::StreamEnd => break,
            Event::MappingStart(0, None) | Event::SequenceStart(0, None) => depth += 1,
            Event::MappingEnd | Event::SequenceEnd => depth -= 1,
            Event::Alias(_)
            | Event::Scalar(_, _, 1.., _)
            | Event::Scalar(_, _, _, Some(_))
            | Event::MappingStart(..)
            | Event::SequenceStart(..) => {
                return Err(ReleaseError::at(
                    path,
                    "",
                    format!(
                        "YAML anchors, aliases, and explicit tags are unsupported at line {}",
                        mark.line(),
                    ),
                ));
            }
            _ => {}
        }
        if depth > 32 {
            return Err(ReleaseError::at(
                path,
                "",
                "YAML exceeds the maximum nesting depth",
            ));
        }
    }
    let documents =
        YamlLoader::load_from_str(contents).map_err(|error| yaml_error(path, &error))?;
    let [Yaml::Hash(_)] = documents.as_slice() else {
        return Err(ReleaseError::at(path, "", "expected one YAML mapping"));
    };
    let value = json(
        path,
        documents
            .into_iter()
            .next()
            .expect("one validated document"),
    )?;
    serde_path_to_error::deserialize(value).map_err(|error| {
        let field = error.path().to_string();
        let field = if field == "." { "" } else { &field };
        // Deserialization errors can contain the submitted value. Keep the
        // field location without echoing Git content into diagnostics.
        ReleaseError::at(path, field, "unknown or missing field, or invalid value")
    })
}

fn json(path: &str, yaml: Yaml) -> Result<Value, ReleaseError> {
    match yaml {
        Yaml::String(string) => Ok(Value::String(string)),
        Yaml::Integer(number) => Ok(Value::from(number)),
        Yaml::Boolean(boolean) => Ok(Value::Bool(boolean)),
        Yaml::Null => Ok(Value::Null),
        Yaml::Array(items) => items.into_iter().map(|item| json(path, item)).collect(),
        Yaml::Hash(entries) => entries
            .into_iter()
            .map(|(key, value)| {
                let Yaml::String(key) = key else {
                    return Err(ReleaseError::at(
                        path,
                        "",
                        "YAML mapping keys must be strings",
                    ));
                };
                Ok((key, json(path, value)?))
            })
            .collect::<Result<Map<_, _>, _>>()
            .map(Value::Object),
        _ => Err(ReleaseError::at(path, "", "unsupported YAML value")),
    }
}

pub(super) fn yaml_error(path: &str, error: &yaml_rust2::scanner::ScanError) -> ReleaseError {
    let mark = error.marker();
    ReleaseError::at(
        path,
        "",
        format!(
            "invalid YAML at line {}, column {}",
            mark.line(),
            mark.col() + 1
        ),
    )
}
