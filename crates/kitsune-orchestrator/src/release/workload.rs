use std::collections::BTreeSet;

use yaml_rust2::parser::{Event, Parser};

use super::{Provider, ReleaseError, manifest::yaml_error};

pub(super) fn validate(path: &str, provider: Provider, text: &str) -> Result<(), ReleaseError> {
    if text.trim().is_empty() {
        return Err(ReleaseError::at(path, "", "workload file is empty"));
    }
    let keys: &[&str] = match provider {
        Provider::Docker | Provider::Podman => &["services"],
        Provider::Kubernetes => &["apiVersion", "kind"],
        // Full Nomad jobspec validation belongs at the provider boundary.
        Provider::Nomad => return Ok(()),
    };

    // Inspect only top-level keys. Native Compose supports aliases and merge
    // keys, and validating the source must not expand those aliases or load
    // includes from paths outside the pinned Git tree.
    let mut parser = Parser::new_from_str(text);
    let mut depth = 0_u32;
    let mut documents = 0_u32;
    let mut fields = BTreeSet::new();
    let mut expecting_key = true;
    let mut root_mapping = false;
    loop {
        let (event, mark) = parser
            .next_token()
            .map_err(|error| yaml_error(path, &error))?;
        match &event {
            Event::DocumentStart => {
                fields.clear();
                root_mapping = false;
                expecting_key = true;
                documents += 1;
            }
            Event::DocumentEnd
                if !root_mapping || keys.iter().any(|key| !fields.contains(*key)) =>
            {
                return Err(ReleaseError::at(
                    path,
                    "",
                    format!(
                        "workload document {documents} must declare {}",
                        keys.join(" and "),
                    ),
                ));
            }
            Event::StreamEnd => break,
            _ => {}
        }
        if depth == 1
            && matches!(
                event,
                Event::Scalar(..)
                    | Event::Alias(_)
                    | Event::MappingStart(..)
                    | Event::SequenceStart(..)
            )
        {
            if expecting_key
                && let Event::Scalar(key, ..) = &event
                && !fields.insert(key.clone())
            {
                return Err(ReleaseError::at(
                    path,
                    "",
                    format!("duplicate workload key at line {}", mark.line()),
                ));
            }
            expecting_key = !expecting_key;
        }
        match event {
            Event::MappingStart(..) if depth == 0 => {
                root_mapping = true;
                depth += 1;
            }
            Event::MappingStart(..) | Event::SequenceStart(..) => depth += 1,
            Event::MappingEnd | Event::SequenceEnd => depth -= 1,
            _ => {}
        }
    }
    if documents == 0 || (documents > 1 && matches!(provider, Provider::Docker | Provider::Podman))
    {
        return Err(ReleaseError::at(
            path,
            "",
            "unexpected number of workload documents",
        ));
    }
    Ok(())
}
