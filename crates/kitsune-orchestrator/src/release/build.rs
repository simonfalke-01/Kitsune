//! Build inputs resolved from an immutable release revision.

use std::{fs::File, path::Path};

use super::{ReleaseError, ReleaseSource, git::GitRevision, parent, resolve};

pub struct ImageBuildPlan {
    pub commit: String,
    pub challenge: String,
    pub inputs: Vec<ImageBuildInput>,
}

pub struct ImageBuildInput {
    pub image: String,
    pub dockerfile: String,
    context: String,
}

impl ImageBuildPlan {
    pub fn load(repository: &Path, commit: &str, challenge: &str) -> Result<Self, ReleaseError> {
        let release = ReleaseSource::validate(repository, commit)?;
        let source = release.challenges.get(challenge).ok_or_else(|| {
            ReleaseError::at(
                "event.yml",
                "challenges",
                "challenge is absent from this commit",
            )
        })?;
        let mut inputs = Vec::new();
        if let Some(managed) = &source.managed {
            for build in &managed.builds {
                let context = if build.context == "." {
                    parent(&source.manifest).to_owned()
                } else {
                    resolve(&source.manifest, "delivery.builds.context", &build.context)?
                };
                inputs.push(ImageBuildInput {
                    image: build.image.clone(),
                    dockerfile: build.dockerfile.clone(),
                    context,
                });
            }
        }
        Ok(Self {
            commit: release.commit,
            challenge: challenge.into(),
            inputs,
        })
    }
}

impl ImageBuildInput {
    /// Export only the committed context. The caller supplies a private archive file.
    pub fn archive(
        &self,
        repository: &Path,
        commit: &str,
        output: File,
    ) -> Result<(), ReleaseError> {
        GitRevision::open(repository, commit)?.archive(&self.context, output)
    }
}
