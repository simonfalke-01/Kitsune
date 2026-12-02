//! Shared database selection for operator commands.

use std::collections::BTreeMap;

use anyhow::{Result, bail};

/// Resolves the database URL from the environment, falling back to a manually
/// parsed repo-root `.env` file (which `just` dotenv-loads for recipes).
pub(crate) fn resolve_database_url() -> Result<String> {
    for key in ["KITSUNE__DATABASE_URL", "DATABASE_URL"] {
        if let Ok(value) = std::env::var(key)
            && !value.is_empty()
        {
            return Ok(value);
        }
    }
    let values = parse_dotenv(".env");
    for key in ["KITSUNE__DATABASE_URL", "DATABASE_URL"] {
        if let Some(value) = values.get(key)
            && !value.is_empty()
        {
            return Ok(value.clone());
        }
    }
    bail!(
        "no database URL configured: set KITSUNE__DATABASE_URL or DATABASE_URL, or provide a repo-root .env"
    )
}

/// Parses a dotenv file without overriding variables that are already set.
fn parse_dotenv(path: &str) -> BTreeMap<String, String> {
    let Ok(content) = std::fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    parse_dotenv_content(&content)
}

/// Parses dotenv file content into key/value pairs.
pub(crate) fn parse_dotenv_content(content: &str) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|stripped| stripped.strip_suffix('"'))
            .unwrap_or(value);
        let value = value
            .strip_prefix('\'')
            .and_then(|stripped| stripped.strip_suffix('\''))
            .unwrap_or(value);
        if !key.is_empty() {
            values.insert(key.to_owned(), value.to_owned());
        }
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotenv_parser_handles_comments_quotes_and_exports() {
        let values = parse_dotenv_content(
            "# comment\nDATABASE_URL=postgres://example\nKITSUNE__DATABASE_URL=\"postgres://preferred\"\nexport OTHER='x'\n\nbroken line\n",
        );
        assert_eq!(
            values.get("DATABASE_URL").map(String::as_str),
            Some("postgres://example")
        );
        assert_eq!(
            values.get("KITSUNE__DATABASE_URL").map(String::as_str),
            Some("postgres://preferred")
        );
        assert_eq!(values.get("OTHER").map(String::as_str), Some("x"));
        assert!(!values.contains_key("broken line"));
    }
}
