use crate::{MAX_EVIDENCE_BYTES, Result, require};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::BTreeMap;
use temper_core::{ByteOffset, ByteSpan, StageId};

macro_rules! wire_enum {
    ($name:ident { $($variant:ident => $text:literal),+ }) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
        pub enum $name { $(#[serde(rename = $text)] $variant),+ }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(match self { $(Self::$variant => $text),+ })
            }
        }
    };
}
wire_enum!(Severity { Error => "error", Warning => "warning", Info => "info" });
wire_enum!(Encoding { Utf8 => "utf8", Base64 => "base64" });
wire_enum!(LabelRole { Primary => "primary", Secondary => "secondary" });

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Diagnostic {
    pub code: String,
    pub severity: Severity,
    pub title: String,
    pub explanation: String,
    pub sources: Vec<Evidence>,
    pub labels: Vec<Label>,
    pub help: Vec<String>,
    pub lesson: Lesson,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub id: String,
    pub name: String,
    pub encoding: Encoding,
    pub content: String,
    pub sha256: String,
}
impl Evidence {
    pub fn decoded(&self) -> Result<Vec<u8>> {
        Ok(self.bytes()?.into_owned())
    }
    fn bytes(&self) -> Result<Cow<'_, [u8]>> {
        match self.encoding {
            Encoding::Utf8 => {
                require(
                    self.content.len() <= MAX_EVIDENCE_BYTES,
                    "evidence exceeds 64 KiB",
                )?;
                Ok(Cow::Borrowed(self.content.as_bytes()))
            }
            Encoding::Base64 => {
                require(
                    self.content.len() <= MAX_EVIDENCE_BYTES.div_ceil(3) * 4,
                    "encoded evidence exceeds limit",
                )?;
                let bytes = STANDARD.decode(&self.content)?;
                require(bytes.len() <= MAX_EVIDENCE_BYTES, "evidence exceeds 64 KiB")?;
                Ok(Cow::Owned(bytes))
            }
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Label {
    pub source_id: String,
    pub start: usize,
    pub end: usize,
    pub role: LabelRole,
    pub message: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lesson {
    pub stage_id: StageId,
    pub anchor: String,
}

pub fn validate_diagnostic(diagnostic: &Diagnostic, stage: &StageId) -> Result<()> {
    require(
        diagnostic.code.len() <= 256 && valid_code(&diagnostic.code),
        "invalid namespaced diagnostic code",
    )?;
    for text in [&diagnostic.title, &diagnostic.explanation] {
        text_bound(text)?;
    }
    require(
        (1..=32).contains(&diagnostic.help.len()),
        "expected 1–32 help entries",
    )?;
    for help in &diagnostic.help {
        text_bound(help)?;
    }
    let anchor = &diagnostic.lesson.anchor;
    require(
        diagnostic.lesson.stage_id == *stage && valid_anchor(anchor),
        "diagnostic lesson does not identify its stage concept",
    )?;
    require(
        (1..=16).contains(&diagnostic.sources.len()),
        "expected 1–16 evidence sources",
    )?;
    require(
        (1..=64).contains(&diagnostic.labels.len()),
        "expected 1–64 evidence labels",
    )?;
    let mut sources = BTreeMap::new();
    for source in &diagnostic.sources {
        text_bound(&source.id)?;
        text_bound(&source.name)?;
        let bytes = source.bytes()?;
        require(
            source.sha256.len() == 64
                && source
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "invalid evidence SHA-256",
        )?;
        require(
            hex::encode(Sha256::digest(&bytes)) == source.sha256,
            "evidence digest mismatch",
        )?;
        require(
            sources
                .insert(source.id.as_str(), (source, bytes.len()))
                .is_none(),
            "duplicate evidence source ID",
        )?;
    }
    let mut primary = false;
    for label in &diagnostic.labels {
        text_bound(&label.message)?;
        let (source, length) = sources
            .get(label.source_id.as_str())
            .ok_or_else(|| crate::Error::Invalid("label references unknown evidence".into()))?;
        let span = ByteSpan::new(
            ByteOffset::new(label.start),
            ByteOffset::new(label.end),
            *length,
        )
        .ok_or_else(|| crate::Error::Invalid("label span outside evidence".into()))?;
        if source.encoding == Encoding::Utf8 {
            require(
                source.content.is_char_boundary(span.start().get())
                    && source.content.is_char_boundary(span.end().get()),
                "span splits UTF-8 codepoint",
            )?;
        }
        primary |= label.role == LabelRole::Primary;
    }
    require(primary, "at least one primary label is required")
}

fn text_bound(text: &str) -> Result<()> {
    require(
        !text.trim().is_empty() && text.len() <= 16384,
        "empty or oversized diagnostic text",
    )
}
fn valid_code(code: &str) -> bool {
    let mut parts = code.split("::");
    let Some(first) = parts.next() else {
        return false;
    };
    let valid = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    first.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && valid(first)
        && parts.clone().next().is_some()
        && parts.all(valid)
}
fn valid_anchor(anchor: &str) -> bool {
    anchor.len() <= 256
        && anchor
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        && anchor
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
