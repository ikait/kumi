//! 本全体の情報。container.xml から OPF を探し、OPF から書誌、読み順、目次を読む。

use super::archive::Archive;
use super::path::{self, Target};
use super::{xml, EpubError, Result};
use roxmltree::Node;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

const XHTML: &str = "application/xhtml+xml";
/// フォントだけに使われる難読化。本文は暗号化されないので、フォントを読まなければ支障がない。
const FONT_OBFUSCATION: [&str; 2] = [
    "http://www.idpf.org/2008/embedding",
    "http://ns.adobe.com/pdf/enc#RC",
];

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct EpubMetadata {
    pub title: Option<String>,
    pub creators: Vec<String>,
    pub language: Option<String>,
    pub publisher: Option<String>,
    /// 本の識別子。`modified` と組にすると版を区別できる。
    pub identifier: Option<String>,
    pub modified: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpineItem {
    /// 本のルートからの位置。
    pub path: String,
    /// 通常の読み進めに含まれるか。注などの補足は `false`。
    pub linear: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PageProgression {
    #[default]
    Default,
    Ltr,
    Rtl,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EpubTocEntry {
    pub title: String,
    /// 最上位を 0 とする深さ。
    pub level: u32,
    /// 移動先の章。見出しだけの項目や、読み順にない文書を指す項目では `None`。
    pub chapter: Option<String>,
    pub fragment: Option<String>,
}

pub(super) struct Package {
    pub metadata: EpubMetadata,
    pub spine: Vec<SpineItem>,
    pub page_progression: PageProgression,
    pub toc: Vec<EpubTocEntry>,
    pub cover: Option<String>,
    pub obfuscated: HashSet<String>,
}

struct ManifestItem<'a> {
    /// 本の外にある項目では `None`。
    path: Option<String>,
    media_type: &'a str,
    properties: Option<&'a str>,
    fallback: Option<&'a str>,
}

fn invalid<T>(message: impl Into<String>) -> Result<T> {
    Err(EpubError::Invalid(message.into()))
}

impl Package {
    pub fn read(archive: &Archive) -> Result<Self> {
        let obfuscated = encryption(archive)?;
        let opf = package_path(archive)?;
        let text = xml::read(archive, &opf)?;
        let document = xml::parse(&text)?;
        let root = document.root_element();
        if !xml::is(root, "package") {
            return invalid("OPF に package がない");
        }
        let version = root.attribute("version").unwrap_or_default();
        if version.split('.').next() != Some("3") {
            return Err(EpubError::Unsupported(format!(
                "EPUB のバージョン {version:?}"
            )));
        }
        let section = |name| root.children().find(|n| xml::is(*n, name));
        let (Some(info), Some(manifest), Some(spine)) =
            (section("metadata"), section("manifest"), section("spine"))
        else {
            return invalid("OPF に metadata、manifest、spine のいずれかがない");
        };
        if property(info, "rendition:layout").as_deref() == Some("pre-paginated") {
            return Err(EpubError::Unsupported("固定レイアウト".into()));
        }

        let items = manifest_items(manifest, &opf)?;
        let find = |token| {
            items
                .values()
                .find(|item| xml::has_token(item.properties, token))
                .and_then(|item| item.path.clone())
        };
        let cover = find("cover-image");
        let nav = find("nav");
        let page_progression = match spine.attribute("page-progression-direction") {
            Some("rtl") => PageProgression::Rtl,
            Some("ltr") => PageProgression::Ltr,
            _ => PageProgression::Default,
        };
        let spine = spine_items(spine, &items, archive)?;
        let toc = match nav {
            Some(nav) => toc(archive, &nav, &spine)?,
            None => Vec::new(),
        };
        Ok(Self {
            metadata: metadata(root, info),
            spine,
            page_progression,
            toc,
            cover,
            obfuscated,
        })
    }
}

fn package_path(archive: &Archive) -> Result<String> {
    let text = xml::read(archive, "META-INF/container.xml").map_err(|error| match error {
        EpubError::NotFound(_) => EpubError::Invalid("META-INF/container.xml がない".into()),
        error => error,
    })?;
    let document = xml::parse(&text)?;
    // 複数あるときは先頭が既定の表現と決められている。
    let path = document
        .descendants()
        .find(|n| {
            xml::is(*n, "rootfile")
                && n.attribute("media-type") == Some("application/oebps-package+xml")
        })
        .and_then(|n| n.attribute("full-path"));
    match path {
        Some(path) if path::is_safe(path) && archive.contains(path) => Ok(path.into()),
        _ => invalid("OPF の位置"),
    }
}

/// フォントの難読化だけなら対象を返す。それ以外の暗号化が一つでもあれば、本を開かない。
fn encryption(archive: &Archive) -> Result<HashSet<String>> {
    const NAME: &str = "META-INF/encryption.xml";
    let mut paths = HashSet::new();
    if !archive.contains(NAME) {
        return Ok(paths);
    }
    let text = xml::read(archive, NAME)?;
    let document = xml::parse(&text)?;
    for data in document
        .descendants()
        .filter(|n| xml::is(*n, "EncryptedData"))
    {
        let algorithm = data
            .children()
            .find(|n| xml::is(*n, "EncryptionMethod"))
            .and_then(|n| n.attribute("Algorithm"));
        let target = data
            .descendants()
            .find(|n| xml::is(*n, "CipherReference"))
            .and_then(|n| n.attribute("URI"))
            .unwrap_or_default();
        if !algorithm.is_some_and(|name| FONT_OBFUSCATION.contains(&name)) {
            return Err(EpubError::Encrypted(target.into()));
        }
        paths.extend(path::resolve("", target).path());
    }
    Ok(paths)
}

fn property(metadata: Node<'_, '_>, name: &str) -> Option<String> {
    metadata
        .children()
        .find(|n| {
            xml::is(*n, "meta")
                && n.attribute("property") == Some(name)
                && n.attribute("refines").is_none()
        })
        .map(xml::label)
        .filter(|value| !value.is_empty())
}

fn metadata(package: Node<'_, '_>, node: Node<'_, '_>) -> EpubMetadata {
    let values = |name: &'static str| {
        node.children()
            .filter(move |n| xml::is(*n, name))
            .map(|n| (n.attribute("id"), xml::label(n)))
            .filter(|(_, value)| !value.is_empty())
    };
    let first = |name| values(name).next().map(|(_, value)| value);
    let unique = package.attribute("unique-identifier");
    EpubMetadata {
        title: first("title"),
        creators: values("creator").map(|(_, value)| value).collect(),
        language: first("language"),
        publisher: first("publisher"),
        identifier: values("identifier")
            .find(|(id, _)| id.is_some() && *id == unique)
            .map(|(_, value)| value)
            .or_else(|| first("identifier")),
        modified: property(node, "dcterms:modified"),
    }
}

fn manifest_items<'a>(
    manifest: Node<'a, '_>,
    opf: &str,
) -> Result<HashMap<&'a str, ManifestItem<'a>>> {
    let mut items = HashMap::new();
    for node in manifest.children().filter(|n| xml::is(*n, "item")) {
        let (Some(id), Some(href)) = (node.attribute("id"), node.attribute("href")) else {
            return invalid("manifest の項目に id か href がない");
        };
        let path = match path::resolve(opf, href) {
            Target::Local { path, .. } => Some(path),
            Target::External => None,
            Target::Outside => return invalid(format!("本の外を指す manifest: {href:?}")),
        };
        let item = ManifestItem {
            path,
            media_type: node.attribute("media-type").unwrap_or_default(),
            properties: node.attribute("properties"),
            fallback: node.attribute("fallback"),
        };
        if items.insert(id, item).is_some() {
            return invalid(format!("manifest の id の重複: {id}"));
        }
    }
    Ok(items)
}

fn spine_items(
    spine: Node<'_, '_>,
    items: &HashMap<&str, ManifestItem<'_>>,
    archive: &Archive,
) -> Result<Vec<SpineItem>> {
    let mut chapters = Vec::new();
    let mut seen = HashSet::new();
    for node in spine.children().filter(|n| xml::is(*n, "itemref")) {
        let id = node.attribute("idref").unwrap_or_default();
        let path = content_document(id, items)?;
        if !archive.contains(&path) {
            return invalid(format!("章のファイルがない: {path}"));
        }
        // 章の位置を読書位置の保存に使うため、同じ文書が二度現れると区別できない。
        if !seen.insert(path.clone()) {
            return invalid(format!("章の重複: {path}"));
        }
        chapters.push(SpineItem {
            path,
            linear: node.attribute("linear") != Some("no"),
        });
    }
    if chapters.is_empty() {
        return invalid("章がない");
    }
    Ok(chapters)
}

/// XHTML でない項目は、代わりに指定された項目をたどる。
fn content_document(id: &str, items: &HashMap<&str, ManifestItem<'_>>) -> Result<String> {
    let mut seen = HashSet::new();
    let mut next = Some(id);
    while let Some(id) = next {
        let Some(item) = items.get(id) else {
            return invalid(format!("manifest にない項目: {id:?}"));
        };
        if !seen.insert(id) {
            return invalid(format!("fallback の循環: {id}"));
        }
        if item.media_type == XHTML {
            return item
                .path
                .clone()
                .ok_or_else(|| EpubError::Invalid(format!("本の外にある章: {id}")));
        }
        next = item.fallback;
    }
    Err(EpubError::Unsupported(format!("XHTML ではない章: {id}")))
}

fn toc(archive: &Archive, nav: &str, spine: &[SpineItem]) -> Result<Vec<EpubTocEntry>> {
    let text = match xml::read(archive, nav) {
        // 目次がなくても本文は読める。
        Err(EpubError::NotFound(_)) => return Ok(Vec::new()),
        text => text?,
    };
    let document = xml::parse(&text)?;
    let ops = "http://www.idpf.org/2007/ops";
    let Some(root) = document
        .descendants()
        .find(|n| xml::is(*n, "nav") && xml::has_token(n.attribute((ops, "type")), "toc"))
    else {
        return Ok(Vec::new());
    };
    let chapters: HashSet<_> = spine.iter().map(|item| item.path.as_str()).collect();
    let mut entries = Vec::new();
    for item in root.descendants().filter(|n| xml::is(*n, "li")) {
        let Some(heading) = item
            .children()
            .find(|n| xml::is(*n, "a") || xml::is(*n, "span"))
        else {
            continue;
        };
        let level = item
            .ancestors()
            .skip(1)
            .take_while(|n| *n != root)
            .filter(|n| xml::is(*n, "li"))
            .count() as u32;
        let (chapter, fragment) = match heading.attribute("href").map(|h| path::resolve(nav, h)) {
            Some(Target::Local { path, fragment }) if chapters.contains(path.as_str()) => {
                (Some(path), fragment)
            }
            _ => (None, None),
        };
        entries.push(EpubTocEntry {
            title: xml::label(heading),
            level,
            chapter,
            fragment,
        });
    }
    Ok(entries)
}
