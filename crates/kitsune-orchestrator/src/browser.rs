//! Dedicated HTTPS origins for browser access to managed workloads.

use kitsune_core::DomainError;
use url::Url;
use uuid::Uuid;

pub const BROWSER_LAUNCH_PATH: &str = "/_kitsune/launch";

#[derive(Clone, Debug)]
pub struct BrowserOrigin(Url);

impl BrowserOrigin {
    pub fn new(value: &str, platform: &Url) -> Result<Self, DomainError> {
        let invalid = || {
            DomainError::Validation(
            "Use a dedicated HTTPS domain for browser workloads, on a different site from Kitsune.".into(),
        )
        };
        let url = Url::parse(value).map_err(|_| invalid())?;
        let domain = url.domain().ok_or_else(invalid)?;
        let site = psl::domain_str(domain).ok_or_else(invalid)?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
            || domain.len() > 220
            || domain.ends_with('.')
            || domain.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            })
            || platform
                .domain()
                .and_then(|host| psl::domain_str(host.trim_end_matches('.')))
                == Some(site)
        {
            return Err(invalid());
        }
        Ok(Self(url))
    }

    pub fn origin(&self) -> String {
        self.0.origin().ascii_serialization()
    }

    pub fn instance(&self, instance: Uuid) -> Url {
        let mut url = self.0.clone();
        let host = self.0.host_str().expect("validated browser host");
        url.set_host(Some(&format!("{}.{host}", instance.simple())))
            .expect("validated browser labels form a host");
        url
    }

    pub fn match_authority(&self, authority: &str) -> Option<Uuid> {
        let (label, _) = authority.split_once('.')?;
        let instance = Uuid::parse_str(label).ok()?;
        let expected = self.instance(instance);
        (label.len() == 32 && authority.eq_ignore_ascii_case(expected.authority()))
            .then_some(instance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_isolate_the_platform_and_bind_the_exact_instance_host() {
        let platform = Url::parse("https://ctf.example.co.uk").unwrap();
        for origin in [
            "https://play.example.co.uk",
            "https://play.example.co.uk.",
            "https://co.uk",
            "https://127.0.0.1",
            "https://u:p@relay.example.net",
            "https://relay.example.net/workload",
        ] {
            assert!(BrowserOrigin::new(origin, &platform).is_err(), "{origin}");
        }
        let origin = BrowserOrigin::new("https://play.example.net:8443", &platform).unwrap();
        let id = Uuid::nil();
        let url = origin.instance(id);
        assert_eq!(
            url.authority(),
            "00000000000000000000000000000000.play.example.net:8443"
        );
        assert_eq!(origin.match_authority(url.authority()), Some(id));
        assert_eq!(origin.match_authority("play.example.net:8443"), None);
        assert_eq!(origin.match_authority(url.host_str().unwrap()), None);
    }
}
