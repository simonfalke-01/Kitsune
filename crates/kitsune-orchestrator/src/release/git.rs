use std::{path::Path, process::Command};

use super::ReleaseError;

pub(super) struct GitRevision<'a> {
    repository: &'a Path,
    commit: &'a str,
}

pub(super) fn branch_tip(repository: &Path, branch: &str) -> Result<String, ReleaseError> {
    check_repository(repository)?;
    let reference = format!("refs/heads/{branch}");
    read(repository, ["check-ref-format", &reference])
        .map_err(|_| ReleaseError::git("invalid release branch name"))?;
    let result = read(
        repository,
        ["show-ref", "--verify", "--hash", "--", &reference],
    )
    .map_err(|_| ReleaseError::git("release branch is missing from the repository"))?;
    Ok(String::from_utf8_lossy(&result).trim_end().to_owned())
}

impl<'a> GitRevision<'a> {
    pub fn open(repository: &'a Path, commit: &'a str) -> Result<Self, ReleaseError> {
        if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(ReleaseError::git("expected a full commit object ID"));
        }
        check_repository(repository)?;
        let revision = Self { repository, commit };
        let resolved = revision.read(["rev-parse", "--verify", commit])?;
        if !String::from_utf8_lossy(&resolved)
            .trim_end()
            .eq_ignore_ascii_case(commit)
        {
            return Err(ReleaseError::git("expected a full commit object ID"));
        }
        if revision.read(["cat-file", "-t", commit])? != b"commit\n" {
            return Err(ReleaseError::git("the object must be a commit"));
        }
        Ok(revision)
    }

    pub fn verify_ancestor_of(&self, tip: &str) -> Result<(), ReleaseError> {
        self.read(["merge-base", "--is-ancestor", self.commit, tip])
            .map(|_| ())
    }

    pub fn file(&self, path: &str) -> Result<String, ReleaseError> {
        self.object(path, false)
    }

    pub fn directory(&self, path: &str) -> Result<String, ReleaseError> {
        if path.is_empty() {
            let tree = self.read(["rev-parse", &format!("{}^{{tree}}", self.commit)])?;
            return Ok(String::from_utf8_lossy(&tree).trim_end().to_owned());
        }
        self.object(path, true)
    }

    pub fn read_text(
        &self,
        path: &str,
        maximum_bytes: usize,
    ) -> Result<(String, String), ReleaseError> {
        let blob = self.file(path)?;
        let size = self.read(["cat-file", "-s", &blob])?;
        let size = String::from_utf8_lossy(&size)
            .trim_end()
            .parse::<usize>()
            .unwrap_or(0);
        if !(1..=maximum_bytes).contains(&size) {
            return Err(ReleaseError::at(
                path,
                "",
                format!("expected 1 to {maximum_bytes} bytes"),
            ));
        }
        let contents = String::from_utf8(self.read(["cat-file", "blob", &blob])?)
            .map_err(|_| ReleaseError::at(path, "", "expected UTF-8 text"))?;
        Ok((contents, blob))
    }

    fn object(&self, path: &str, directory: bool) -> Result<String, ReleaseError> {
        let entry = self.read(["ls-tree", "-z", "--full-tree", self.commit, "--", path])?;
        let Some(separator) = entry.iter().position(|byte| *byte == b'\t') else {
            return Err(ReleaseError::at(
                path,
                "",
                "path is missing from the commit",
            ));
        };
        let metadata = String::from_utf8_lossy(&entry[..separator]);
        let (mode, object_id) = metadata
            .split_once(' ')
            .and_then(|(mode, rest)| rest.split_once(' ').map(|(_, id)| (mode, id.to_owned())))
            .ok_or_else(|| ReleaseError::at(path, "", "invalid Git tree entry"))?;
        let valid = if directory {
            mode == "040000"
        } else {
            matches!(mode, "100644" | "100755")
        };
        if !valid {
            return Err(ReleaseError::at(
                path,
                "",
                if directory {
                    "expected a tracked directory"
                } else {
                    "expected a regular tracked file"
                },
            ));
        }
        Ok(object_id)
    }

    fn read<const N: usize>(&self, args: [&str; N]) -> Result<Vec<u8>, ReleaseError> {
        read(self.repository, args)
    }
}

fn check_repository(repository: &Path) -> Result<(), ReleaseError> {
    if read(repository, ["rev-parse", "--show-prefix"])? != b"\n" {
        return Err(ReleaseError::git("expected the Git repository root"));
    }
    Ok(())
}

fn read<const N: usize>(repository: &Path, args: [&str; N]) -> Result<Vec<u8>, ReleaseError> {
    let mut command = Command::new("git");
    command.current_dir(repository);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    let result = command
        .args([
            "--no-replace-objects",
            "--no-lazy-fetch",
            "--literal-pathspecs",
        ])
        .args(args)
        .output()
        .map_err(|error| ReleaseError::git(format!("could not run Git: {error}")))?;
    if !result.status.success() {
        return Err(ReleaseError::git(format!("git {} failed", args[0])));
    }
    Ok(result.stdout)
}
