use super::tree::invalid;
use crate::Result;
use scraper::{Html, Selector};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use temper_protocol::Manifest;

pub(super) fn lint(root: &Path, manifest: &Manifest, entries: &[PathBuf]) -> Result<()> {
    let selector = Selector::parse("*").map_err(|error| invalid(error.to_string()))?;
    let mut anchors = BTreeMap::new();
    let mut references = Vec::new();
    for path in entries {
        if !path.is_file() {
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|error| invalid(error.to_string()))?;
        if !published(relative) {
            continue;
        }
        match path.extension().and_then(|extension| extension.to_str()) {
            Some("html" | "svg") => {
                let PublicationFacts {
                    ids,
                    images,
                    title,
                    description,
                    svg,
                } = inspect_publication(path, &selector, &mut references)?;
                if path.extension().is_some_and(|extension| extension == "svg") {
                    if !svg || !title || !description {
                        return Err(invalid(
                            "diagram needs SVG viewBox, role=img, title and description",
                        ));
                    }
                } else if manifest
                    .stages
                    .iter()
                    .any(|stage| root.join(stage.page.as_str()) == *path)
                    && (images == 0 || ids.is_empty())
                {
                    return Err(invalid(
                        "lesson needs an image and at least one stable concept anchor",
                    ));
                }
                anchors.insert(path.clone(), ids);
            }
            Some("css") => {
                let bytes = super::read_bounded(path, 2 * 1024 * 1024)?;
                let content =
                    std::str::from_utf8(&bytes).map_err(|_| invalid("stylesheet must be UTF-8"))?;
                css_references(path, content, &mut references)?;
            }
            _ => {}
        }
    }
    for (source, reference) in references {
        validate_reference(root, &source, &reference, &anchors)?;
    }
    for stage in &manifest.stages {
        if !stage.page.as_str().starts_with("pages/")
            || !stage.page.as_str().ends_with(".html")
            || !stage.diagram.as_str().starts_with("diagrams/")
            || !stage.diagram.as_str().ends_with(".svg")
        {
            return Err(invalid(
                "stage publications must be pages/*.html and diagrams/*.svg",
            ));
        }
    }
    Ok(())
}

struct PublicationFacts {
    ids: BTreeSet<String>,
    images: usize,
    title: bool,
    description: bool,
    svg: bool,
}

fn inspect_publication(
    path: &Path,
    selector: &Selector,
    references: &mut Vec<(PathBuf, String)>,
) -> Result<PublicationFacts> {
    let bytes = super::read_bounded(path, 2 * 1024 * 1024)?;
    let content = std::str::from_utf8(&bytes).map_err(|_| invalid("publication must be UTF-8"))?;
    let document = Html::parse_document(content);
    let mut ids = BTreeSet::new();
    let mut images = 0;
    let mut title = false;
    let mut description = false;
    let mut svg = false;
    for element in document.select(selector) {
        let node = element.value();
        if matches!(
            node.name(),
            "script"
                | "iframe"
                | "object"
                | "embed"
                | "base"
                | "form"
                | "foreignObject"
                | "foreignobject"
                | "animate"
                | "set"
                | "animateMotion"
                | "animateTransform"
        ) {
            return Err(invalid("active lesson content is forbidden"));
        }
        if node.name() == "meta" && node.attr("http-equiv").is_some() {
            return Err(invalid("lesson HTTP directives are forbidden"));
        }
        if let Some(id) = node.attr("id")
            && (id.is_empty() || !ids.insert(id.to_owned()))
        {
            return Err(invalid("empty or duplicate publication anchor"));
        }
        if node.name() == "img" {
            images += 1;
            if node.attr("alt").is_none_or(|alt| alt.trim().is_empty()) {
                return Err(invalid("lesson image needs alt text"));
            }
        }
        if node.name() == "svg" {
            svg = node
                .attr("viewBox")
                .or_else(|| node.attr("viewbox"))
                .is_some()
                && node.attr("role") == Some("img");
        }
        if node.name() == "title" {
            title |= element.text().any(|text| !text.trim().is_empty());
        }
        if node.name() == "desc" {
            description |= element.text().any(|text| !text.trim().is_empty());
        }
        for (attribute, value) in node.attrs() {
            if attribute.starts_with("on") || matches!(attribute, "srcdoc" | "srcset" | "ping") {
                return Err(invalid("active lesson attribute is forbidden"));
            }
            if matches!(
                attribute,
                "href" | "src" | "xlink:href" | "poster" | "data" | "background"
            ) {
                references.push((path.to_owned(), value.to_owned()));
            }
            if attribute == "style" || value.contains("url(") {
                css_references(path, value, references)?;
            }
        }
        if node.name() == "style" {
            css_references(path, &element.text().collect::<String>(), references)?;
        }
    }
    Ok(PublicationFacts {
        ids,
        images,
        title,
        description,
        svg,
    })
}

fn published(path: &Path) -> bool {
    path.components().next().is_some_and(|component| {
        component.as_os_str() == "pages" || component.as_os_str() == "diagrams"
    })
}
fn css_references(
    source: &Path,
    content: &str,
    references: &mut Vec<(PathBuf, String)>,
) -> Result<()> {
    let lower = content.to_ascii_lowercase();
    if lower.contains("@import")
        || lower.contains("expression(")
        || lower.contains("image-set(")
        || content.contains('\\')
    {
        return Err(invalid(
            "CSS imports, escapes, image sets and executable expressions are forbidden",
        ));
    }
    let mut remainder = content;
    let mut lowered = lower.as_str();
    while let Some(index) = lowered.find("url(") {
        remainder = &remainder[index + 4..];
        lowered = &lowered[index + 4..];
        let end = remainder
            .find(')')
            .ok_or_else(|| invalid("unterminated CSS URL"))?;
        let reference = remainder[..end].trim().trim_matches(['\'', '"']);
        references.push((source.to_owned(), reference.to_owned()));
        remainder = &remainder[end + 1..];
        lowered = &lowered[end + 1..];
    }
    Ok(())
}
fn validate_reference(
    root: &Path,
    source: &Path,
    reference: &str,
    anchors: &BTreeMap<PathBuf, BTreeSet<String>>,
) -> Result<()> {
    let decoded = percent_decode(reference)?;
    if decoded.contains([':', '\\', '?'])
        || decoded.bytes().any(|byte| byte <= 0x20 || byte == 0x7f)
        || decoded.starts_with('/')
    {
        return Err(invalid(format!(
            "nonlocal or malformed lesson URL: {reference}"
        )));
    }
    let (name, fragment) = decoded
        .split_once('#')
        .map_or((decoded.as_str(), None), |(name, fragment)| {
            (name, Some(fragment))
        });
    let target = if name.is_empty() {
        source.to_owned()
    } else {
        let parent = source
            .parent()
            .ok_or_else(|| invalid("lesson has no parent"))?;
        let mut target = parent.to_owned();
        for component in Path::new(name).components() {
            match component {
                Component::Normal(part) => target.push(part),
                Component::CurDir => {}
                Component::ParentDir => {
                    target.pop();
                }
                _ => return Err(invalid("absolute lesson URL")),
            }
        }
        target
    };
    let relative = target
        .strip_prefix(root)
        .map_err(|_| invalid("lesson URL escapes pack"))?;
    if !published(relative) || !target.is_file() {
        return Err(invalid(
            "lesson URL points outside published assets or to a missing file",
        ));
    }
    let supported = match target.extension().and_then(|extension| extension.to_str()) {
        Some("svg") => true,
        Some("html" | "css") => relative.starts_with("pages"),
        _ => false,
    };
    if !supported {
        return Err(invalid(
            "lesson URL targets an unsupported publication type; use pages HTML/CSS or published SVG",
        ));
    }
    if let Some(fragment) = fragment
        && !anchors
            .get(&target)
            .is_some_and(|ids| ids.contains(fragment))
    {
        return Err(invalid(format!("missing lesson anchor: {reference}")));
    }
    Ok(())
}
fn percent_decode(value: &str) -> Result<String> {
    let mut decoded = Vec::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let pair = bytes
                .get(index + 1..index + 3)
                .ok_or_else(|| invalid("truncated URL escape"))?;
            let digit = |byte: u8| {
                (byte as char)
                    .to_digit(16)
                    .map(|value| value as u8)
                    .ok_or_else(|| invalid("invalid URL escape"))
            };
            decoded.push(digit(pair[0])? * 16 + digit(pair[1])?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).map_err(|_| invalid("non-UTF-8 lesson URL"))
}
