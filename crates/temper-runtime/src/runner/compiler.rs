//! Cargo/rustc JSON is untrusted evidence, never terminal layout. Only actual
//! compiler byte spans contained in the immutable snapshot become source labels.
use crate::{Error, Result, workspace::Workspace};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Component, Path, PathBuf},
};
use temper_core::StageId;
use temper_protocol::{Diagnostic, Encoding, Evidence, Label, LabelRole, Lesson, Severity};

const MAX_DIAGNOSTICS: usize = 16;
const SOURCE_LIMIT: u64 = 64 * 1024;

pub(super) fn extract(ws: &Workspace, stage: &StageId, run: &Path) -> Result<Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let mut anchor = None;
    let mut evidence_bytes = 0;
    for name in ["build.stdout.log", "build.stderr.log"] {
        let path = run.join(name);
        if !path.try_exists()? {
            continue;
        }
        let metadata = fs::symlink_metadata(&path)?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(Error::invalid(
                "temper::compiler_diagnostic",
                "compiler capture is not a regular file",
            ));
        }
        let mut bytes = Vec::new();
        fs::File::open(&path)?
            .take(crate::process::OUTPUT_LIMIT + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > crate::process::OUTPUT_LIMIT {
            return Err(Error::invalid(
                "temper::compiler_diagnostic",
                "compiler capture exceeds output budget",
            ));
        }
        for line in bytes.split(|byte| *byte == b'\n') {
            let Ok(record) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            let message = if record["reason"] == "compiler-message" {
                &record["message"]
            } else if record["$message_type"] == "diagnostic" {
                &record
            } else {
                continue;
            };
            if message["level"] != "error" {
                continue;
            }
            if anchor.is_none() {
                anchor = Some(lesson_anchor(ws, stage)?);
            }
            if let Some(anchor) = &anchor {
                let diagnostic = translate(message, &run.join("workspace"), stage, anchor)?;
                temper_protocol::validate_diagnostic(&diagnostic, stage)?;
                let size: usize = diagnostic
                    .sources
                    .iter()
                    .map(|source| source.content.len())
                    .sum();
                if evidence_bytes + size > temper_protocol::MAX_TOTAL_EVIDENCE_BYTES
                    || diagnostics.len() == MAX_DIAGNOSTICS
                {
                    crate::observability::event(
                        "compiler.diagnostics_truncated",
                        serde_json::json!({"count":diagnostics.len(),"evidence_bytes":evidence_bytes}),
                    );
                    return Ok(diagnostics);
                }
                evidence_bytes += size;
                diagnostics.push(diagnostic);
            }
        }
    }
    Ok(diagnostics)
}

fn translate(
    message: &Value,
    snapshot: &Path,
    stage: &StageId,
    anchor: &str,
) -> Result<Diagnostic> {
    let title = text(
        message["message"]
            .as_str()
            .unwrap_or("Rust compiler rejected the captured candidate"),
    );
    let compiler_code = message["code"]["code"]
        .as_str()
        .filter(|code| code.bytes().all(|byte| byte.is_ascii_alphanumeric()));
    let code = compiler_code.map_or_else(
        || "temper::rust::compile-error".into(),
        |code| format!("temper::rust::{}", code.to_ascii_lowercase()),
    );
    let mut sources = Vec::new();
    let mut labels = Vec::new();
    if let Some(spans) = message["spans"].as_array() {
        // Preserve primary labels first so the evidence budget cannot exclude them.
        for primary in [true, false] {
            for span in spans
                .iter()
                .filter(|span| span["is_primary"].as_bool() == Some(primary))
            {
                if sources.len() == 8 {
                    break;
                }
                if let Some((source, label)) =
                    source_span(snapshot, span, sources.len(), primary, &title)?
                {
                    sources.push(source);
                    labels.push(label);
                }
            }
        }
    }
    if !labels.iter().any(|label| label.role == LabelRole::Primary) {
        let id = "compiler-message".to_owned();
        labels.push(Label {
            source_id: id.clone(),
            start: 0,
            end: title.len(),
            role: LabelRole::Primary,
            message: "Observed Rust compiler error".into(),
        });
        sources.push(Evidence {
            id,
            name: "Captured Rust compiler diagnostic".into(),
            encoding: Encoding::Utf8,
            content: title.clone(),
            sha256: hex::encode(Sha256::digest(title.as_bytes())),
        });
    }
    let mut help = Vec::new();
    let mut explanations = vec![format!(
        "The Rust compiler could not build this captured candidate: {title}"
    )];
    if let Some(children) = message["children"].as_array() {
        for child in children.iter().take(8) {
            if let Some(message) = child["message"]
                .as_str()
                .filter(|message| !message.trim().is_empty())
            {
                if child["level"] == "help" {
                    help.push(text(message));
                } else {
                    explanations.push(text(message));
                }
            }
        }
    }
    if help.is_empty() {
        help.push("Correct the compiler-reported issue in your workspace, then rerun temper test; labels refer to the captured attempt, not later edits.".into());
    }
    Ok(Diagnostic {
        code,
        severity: Severity::Error,
        title,
        explanation: text(&explanations.join("\n")),
        sources,
        labels,
        help,
        lesson: Lesson {
            stage_id: stage.clone(),
            anchor: anchor.into(),
        },
    })
}

fn source_span(
    snapshot: &Path,
    span: &Value,
    index: usize,
    primary: bool,
    fallback: &str,
) -> Result<Option<(Evidence, Label)>> {
    let Some(name) = span["file_name"].as_str() else {
        return Ok(None);
    };
    let Some((relative, path)) = snapshot_path(snapshot, name) else {
        return Ok(None);
    };
    let (Some(start), Some(end)) = (span["byte_start"].as_u64(), span["byte_end"].as_u64()) else {
        return Ok(None);
    };
    let metadata = fs::metadata(&path)?;
    if !metadata.is_file() || start > end || end > metadata.len() || end - start > SOURCE_LIMIT {
        return Ok(None);
    }
    let mut offset = start.saturating_sub(1024);
    let mut limit = end.saturating_add(1024).min(metadata.len());
    if limit - offset > SOURCE_LIMIT {
        offset = start;
        limit = (start + SOURCE_LIMIT).min(metadata.len());
    }
    let mut file = fs::File::open(&path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::with_capacity((limit - offset) as usize);
    file.take(limit - offset).read_to_end(&mut bytes)?;
    let prefix = bytes
        .iter()
        .take(3)
        .take_while(|byte| (**byte & 0xc0) == 0x80)
        .count();
    let bytes = &bytes[prefix..];
    offset += prefix as u64;
    let content = match std::str::from_utf8(bytes) {
        Ok(content) => content,
        Err(error) if error.error_len().is_none() => {
            match std::str::from_utf8(&bytes[..error.valid_up_to()]) {
                Ok(content) => content,
                Err(_) => return Ok(None),
            }
        }
        Err(_) => return Ok(None),
    };
    if start < offset || end > offset + content.len() as u64 {
        return Ok(None);
    }
    let start = (start - offset) as usize;
    let end = (end - offset) as usize;
    if !content.is_char_boundary(start) || !content.is_char_boundary(end) {
        return Ok(None);
    }
    let id = format!("source-{index}");
    let source = Evidence {
        id: id.clone(),
        name: format!(
            "{} (captured bytes {}..{})",
            relative.display(),
            offset,
            offset + content.len() as u64
        ),
        encoding: Encoding::Utf8,
        content: content.into(),
        sha256: hex::encode(Sha256::digest(content.as_bytes())),
    };
    let label = Label {
        source_id: id,
        start,
        end,
        role: if primary {
            LabelRole::Primary
        } else {
            LabelRole::Secondary
        },
        message: text(
            span["label"]
                .as_str()
                .filter(|text| !text.trim().is_empty())
                .unwrap_or(fallback),
        ),
    };
    Ok(Some((source, label)))
}

fn snapshot_path<'a>(snapshot: &Path, name: &'a str) -> Option<(&'a Path, PathBuf)> {
    let path = Path::new(name);
    let relative = if path.is_absolute() {
        path.strip_prefix(snapshot).ok()?
    } else {
        path
    };
    // The Rust adapter remaps its real UTF-8 build copy to ".". Normalize
    // that prefix while continuing to reject parent traversal and symlinks.
    let relative = relative.strip_prefix(".").unwrap_or(relative);
    if relative
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let mut path = snapshot.to_path_buf();
    for part in relative.components() {
        path.push(part.as_os_str());
        match fs::symlink_metadata(&path) {
            Ok(metadata) if !metadata.file_type().is_symlink() => {}
            _ => return None,
        }
    }
    Some((relative, path))
}

fn text(value: &str) -> String {
    let mut end = value.len().min(8192);
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].to_owned()
}
fn lesson_anchor(ws: &Workspace, stage: &StageId) -> Result<String> {
    let stage = ws
        .pack
        .manifest
        .stages
        .iter()
        .find(|item| item.id == *stage)
        .ok_or_else(|| {
            Error::invalid(
                "temper::compiler_diagnostic",
                "stage missing from pinned pack",
            )
        })?;
    let page = fs::read_to_string(ws.pack.root.join(stage.page.as_str()))?;
    let document = scraper::Html::parse_document(&page);
    let selector = scraper::Selector::parse("[id]")
        .map_err(|error| Error::invalid("temper::compiler_diagnostic", error.to_string()))?;
    let mut first = None;
    for item in document.select(&selector) {
        if let Some(id) = item.value().attr("id").filter(|id| {
            id.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        }) {
            if id == "contract" {
                return Ok(id.into());
            }
            if first.is_none() {
                first = Some(id.to_owned());
            }
        }
    }
    first.ok_or_else(|| {
        Error::invalid(
            "temper::compiler_diagnostic",
            "lesson has no valid diagnostic anchor",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remapped_build_copy_labels_bind_native_snapshot() -> Result<()> {
        use std::os::unix::ffi::OsStringExt;
        let directory = tempfile::tempdir()?;
        let snapshot = directory
            .path()
            .join(std::ffi::OsString::from_vec(b"source-\xff".to_vec()));
        fs::create_dir(&snapshot)?;
        fs::write(snapshot.join("main.rs"), "fn main() { missing; }\n")?;
        let message = serde_json::json!({"message":"cannot find value","spans":[{
            "file_name":"./main.rs","byte_start":12,"byte_end":19,"is_primary":true
        }]});
        let stage: StageId = "s01".parse()?;
        let diagnostic = translate(&message, &snapshot, &stage, "contract")?;
        assert_eq!(
            &diagnostic.sources[0].content[diagnostic.labels[0].start..diagnostic.labels[0].end],
            "missing"
        );
        assert!(snapshot_path(&snapshot, "./../secret").is_none());
        temper_protocol::validate_diagnostic(&diagnostic, &stage)?;
        Ok(())
    }

    #[test]
    fn compiler_labels_bind_exact_captured_unicode_bytes() -> Result<()> {
        let directory = tempfile::tempdir()?;
        fs::write(
            directory.path().join("main.rs"),
            "fn main() { let é = missing; }\n",
        )?;
        let start = "fn main() { let é = ".len();
        let message = serde_json::json!({"message":"cannot find value `missing`","code":{"code":"E0425"},"spans":[{"file_name":"main.rs","byte_start":start,"byte_end":start+7,"is_primary":true,"label":"not found in this scope"}],"children":[{"level":"help","message":"declare the value before using it"}]});
        let stage: StageId = "s01"
            .parse()
            .map_err(|error: temper_core::Error| Error::invalid("test", error.to_string()))?;
        let diagnostic = translate(&message, directory.path(), &stage, "contract")?;
        temper_protocol::validate_diagnostic(&diagnostic, &stage)?;
        assert_eq!(
            &diagnostic.sources[0].content[diagnostic.labels[0].start..diagnostic.labels[0].end],
            "missing"
        );
        assert_eq!(diagnostic.code, "temper::rust::e0425");
        fs::write(directory.path().join("main.rs"), "later edit")?;
        assert!(diagnostic.sources[0].content.contains("missing"));
        Ok(())
    }
    #[test]
    fn external_paths_never_become_source_evidence() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let message = serde_json::json!({"message":"compiler error","spans":[{"file_name":"../secret","byte_start":0,"byte_end":5,"is_primary":true}]});
        let stage: StageId = "s01"
            .parse()
            .map_err(|error: temper_core::Error| Error::invalid("test", error.to_string()))?;
        let diagnostic = translate(&message, directory.path(), &stage, "contract")?;
        assert_eq!(diagnostic.sources.len(), 1);
        assert_eq!(diagnostic.sources[0].id, "compiler-message");
        temper_protocol::validate_diagnostic(&diagnostic, &stage)?;
        Ok(())
    }
}
