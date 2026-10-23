use crate::{Error, Result};
use serde::{Deserialize, Deserializer, Serialize};
use std::{fmt, str::FromStr};

fn slug(value: &str) -> bool {
    !value.is_empty()
        && !value.contains("--")
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value.as_bytes()[value.len() - 1].is_ascii_alphanumeric()
}

fn execution_id(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && value.as_bytes()[0].is_ascii_alphanumeric()
}

fn hex(value: &str) -> bool {
    value
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn digest(value: &str) -> bool {
    value
        .strip_prefix("sha256:")
        .is_some_and(|s| s.len() == 64 && hex(s))
}

fn git_oid(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && hex(value)
}

fn relative_path(value: &str) -> bool {
    !value.is_empty()
        && !value.contains(['\\', ':'])
        && !value.chars().any(char::is_control)
        && value
            .split('/')
            .all(|part| !matches!(part, "" | "." | ".."))
}

macro_rules! identity {
    ($name:ident, $validate:ident) => {
        #[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl FromStr for $name {
            type Err = Error;
            fn from_str(value: &str) -> Result<Self> {
                if $validate(value) {
                    Ok(Self(value.to_owned()))
                } else {
                    Err(Error {
                        kind: stringify!($name),
                        value: value.to_owned(),
                    })
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(&self.0)
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                self.as_str()
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(
                deserializer: D,
            ) -> std::result::Result<Self, D::Error> {
                let value = String::deserialize(deserializer)?;
                value.parse().map_err(serde::de::Error::custom)
            }
        }
    };
}

identity!(PackId, slug);
identity!(StageId, slug);
identity!(RunId, execution_id);
identity!(SubmissionId, execution_id);
identity!(PackDigest, digest);
identity!(CandidateDigest, digest);
identity!(ArtifactDigest, digest);
identity!(GitObjectId, git_oid);
identity!(RelativePath, relative_path);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_reject_aliases_and_cross_platform_escapes() {
        for value in [
            "", "/root", "a/", "a//b", ".", "..", "a/../b", "a/./b", "a\\b", "C:/a", "a\0b",
        ] {
            assert!(value.parse::<RelativePath>().is_err(), "{value:?}");
        }
        assert!("src/naïve.rs".parse::<RelativePath>().is_ok());
    }

    #[test]
    fn deserialize_cannot_bypass_validation() {
        assert!(serde_json::from_str::<PackId>("\"../other\"").is_err());
        assert!(serde_json::from_str::<RelativePath>("\"a/../b\"").is_err());
        assert!(serde_json::from_str::<PackDigest>("\"sha256:abc\"").is_err());
    }

    #[test]
    fn identities_have_canonical_hash_spelling() {
        assert!(
            format!("sha256:{}", "a".repeat(64))
                .parse::<PackDigest>()
                .is_ok()
        );
        assert!(
            format!("sha256:{}", "A".repeat(64))
                .parse::<PackDigest>()
                .is_err()
        );
        assert!("a".repeat(40).parse::<GitObjectId>().is_ok());
        assert!("0".repeat(64).parse::<GitObjectId>().is_ok());
        assert!("0".repeat(41).parse::<GitObjectId>().is_err());
        assert!("binary-cli".parse::<PackId>().is_ok());
        assert!("-binary".parse::<StageId>().is_err());
        assert!("binary--cli".parse::<PackId>().is_err());
        assert!(serde_json::from_str::<StageId>("\"stage--one\"").is_err());
    }
}
