//! EPUB 2/3 parser, a port of `sarphat/epub/zip_book.py`.
//!
//! container.xml → OPF (metadata, manifest, spine) → table of contents
//! (nav.xhtml or toc.ncx). Spine files listed in the TOC start a chapter;
//! files that aren't are appended to the chapter before them. Text is
//! extracted with the same regex rules, so chapter boundaries and paragraphs
//! are identical to the Python (and Swift) app.

mod html;

use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};

pub use html::{decode_entities, first_heading, paragraphs_from_html, strip_tags, XmlScan};
use regex::Regex;

use crate::{py, text::normalize::normalize_text};

#[derive(Debug, thiserror::Error)]
pub enum EpubError {
    #[error("The file is not a valid EPUB (ZIP) archive.")]
    NotZip,
    #[error("This EPUB has no readable package (OPF) file.")]
    NoPackage,
    #[error("No readable text was found in this EPUB.")]
    NoText,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    pub id: usize,
    pub title: String,
    /// One paragraph per line.
    pub text: String,
    /// Spine files (zip paths) that make up this chapter, in order.
    pub files: Vec<String>,
}

impl Chapter {
    pub fn paragraphs(&self) -> Vec<&str> {
        self.text.split('\n').filter(|p| !p.is_empty()).collect()
    }
}

pub struct EpubBook {
    pub path: PathBuf,
    pub title: String,
    pub author: String,
    pub identifier: String,
    pub language: String,
    pub chapters: Vec<Chapter>,
    /// Zip path of the cover image.
    pub cover_path: Option<String>,
    pub opf_path: String,
    pub zawgyi_converted: bool,
    zip: Mutex<zip::ZipArchive<File>>,
    names: Vec<String>,
}

impl std::fmt::Debug for EpubBook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EpubBook").field("path", &self.path).field("title", &self.title).finish_non_exhaustive()
    }
}

/// Files of the archive by exact name, with a case-insensitive fallback.
struct Archive {
    zip: zip::ZipArchive<File>,
    names: Vec<String>,
    lower: HashMap<String, String>,
}

impl Archive {
    fn open(path: &Path) -> Result<Self, EpubError> {
        let f = File::open(path).map_err(|_| EpubError::NotZip)?;
        let zip = zip::ZipArchive::new(f).map_err(|_| EpubError::NotZip)?;
        let names: Vec<String> = zip.file_names().map(str::to_string).collect();
        // Python builds the dict in namelist order, so for duplicates (case-insensitive) the last one wins.
        let mut lower = HashMap::new();
        for n in &names {
            lower.insert(n.to_lowercase(), n.clone());
        }
        Ok(Self { zip, names, lower })
    }

    fn real_name(&self, name: &str) -> Option<String> {
        if self.names.iter().any(|n| n == name) {
            return Some(name.to_string());
        }
        self.lower.get(&name.to_lowercase()).cloned()
    }

    fn bytes(&mut self, name: &str) -> Option<Vec<u8>> {
        let real = self.real_name(name)?;
        let mut f = self.zip.by_name(&real).ok()?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).ok()?;
        Some(buf)
    }

    fn text(&mut self, name: &str) -> Option<String> {
        self.bytes(name).map(|b| String::from_utf8_lossy(&b).into_owned())
    }
}

/// `posixpath.dirname`.
pub fn dirname(p: &str) -> &str {
    match p.rfind('/') {
        Some(i) => {
            let head = &p[..=i];
            let trimmed = head.trim_end_matches('/');
            if trimmed.is_empty() {
                head
            } else {
                trimmed
            }
        }
        None => "",
    }
}

/// Join an href to the directory it is relative to, resolving `..`, `.` and
/// percent escapes.
pub fn resolve(href: &str, base: &str) -> String {
    let decoded = percent_encoding::percent_decode_str(href).decode_utf8_lossy();
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    for part in decoded.split('/').filter(|p| !p.is_empty()) {
        match part {
            "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

fn re(s: &str) -> Regex {
    Regex::new(s).expect("regex")
}

impl EpubBook {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, EpubError> {
        let path = path.as_ref().to_path_buf();
        let mut ar = Archive::open(&path)?;

        // 1. Locate the OPF.
        let container = ar.text("META-INF/container.xml").unwrap_or_default();
        let rootfiles = XmlScan::attributes("rootfile", &container);
        let mut opf_path = rootfiles.first().and_then(|a| a.get("full-path").cloned()).filter(|p| !p.is_empty());
        if opf_path.is_none() {
            opf_path = ar.names.iter().find(|n| n.to_lowercase().ends_with(".opf")).cloned();
        }
        let opf_path = opf_path.ok_or(EpubError::NoPackage)?;
        let opf = ar.text(&opf_path).ok_or(EpubError::NoPackage)?;
        let base = dirname(&opf_path).to_string();

        // 2. Metadata, manifest and spine.
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
        let title =
            XmlScan::text("title", &opf).iter().map(|t| decode_entities(t)).find(|t| !t.is_empty()).unwrap_or(stem);
        let author = XmlScan::text("creator", &opf).first().map(|t| decode_entities(t)).unwrap_or_default();
        let identifier = XmlScan::text("identifier", &opf)
            .iter()
            .map(|t| decode_entities(t))
            .find(|t| !t.is_empty())
            .unwrap_or_default();
        let language = XmlScan::text("language", &opf).into_iter().next().unwrap_or_default();

        // id → (href, media-type, properties), in manifest order.
        let mut manifest: indexmap::IndexMap<String, (String, String, String)> = indexmap::IndexMap::new();
        for item in XmlScan::attributes("item", &opf) {
            let (Some(id), Some(href)) = (item.get("id"), item.get("href")) else { continue };
            if id.is_empty() {
                continue;
            }
            let mtype = item.get("media-type").cloned().unwrap_or_default();
            let props = item.get("properties").cloned().unwrap_or_default();
            manifest.insert(id.clone(), (resolve(href, &base), mtype, props));
        }

        let mut spine = Vec::new();
        for r in XmlScan::attributes("itemref", &opf) {
            let idref = r.get("idref").cloned().unwrap_or_default();
            let Some((href, mtype, _)) = manifest.get(&idref) else { continue };
            if r.get("linear").is_some_and(|l| l == "no") {
                continue;
            }
            let low = href.to_lowercase();
            if mtype.contains("html") || low.ends_with("html") || low.ends_with(".htm") {
                spine.push(href.clone());
            }
        }

        // Cover: EPUB 3 properties="cover-image", else EPUB 2 <meta name="cover" content="id">.
        let mut cover =
            manifest.values().find(|(_, _, p)| p.split_whitespace().any(|w| w == "cover-image")).map(|v| v.0.clone());
        if cover.is_none() {
            for meta in XmlScan::attributes("meta", &opf) {
                if meta.get("name").is_some_and(|n| n == "cover") {
                    if let Some((href, mtype, _)) = meta.get("content").and_then(|c| manifest.get(c)) {
                        if mtype.starts_with("image/") {
                            cover = Some(href.clone());
                        }
                        break;
                    }
                }
            }
        }

        // 3. Table of contents: file → first title pointing into it.
        let mut toc_titles: HashMap<String, String> = HashMap::new();
        fn add_toc(toc_titles: &mut HashMap<String, String>, href: &str, raw_title: &str, relative_to: &str) {
            let p = resolve(href.split('#').next().unwrap_or(""), dirname(relative_to));
            let clean = py::strip(&decode_entities(raw_title)).to_string();
            if p.is_empty() || clean.is_empty() || toc_titles.contains_key(&p) {
                return;
            }
            toc_titles.insert(p, clean);
        }

        let nav = manifest.values().find(|v| v.2.split(' ').any(|w| w == "nav")).cloned();
        if let Some((nav_href, _, _)) = &nav {
            if let Some(html) = ar.text(nav_href) {
                let block =
                    re(r"<nav[^>]*toc[^>]*>[\s\S]*?</nav>").find(&html).map(|m| m.as_str().to_string()).unwrap_or(html);
                for a in re(r#"<a\s[^>]*href\s*=\s*["']([^"']+)["'][^>]*>([\s\S]*?)</a>"#).captures_iter(&block) {
                    add_toc(&mut toc_titles, &a[1], &strip_tags(&a[2]), nav_href);
                }
            }
        }
        if toc_titles.is_empty() {
            let ncx = manifest.values().find(|v| v.1 == "application/x-dtbncx+xml").cloned();
            if let Some((ncx_href, _, _)) = ncx {
                if let Some(xml) = ar.text(&ncx_href) {
                    let r = re(
                        r#"<navPoint[\s\S]*?<text>([\s\S]*?)</text>[\s\S]*?<content[^>]*src\s*=\s*["']([^"']+)["']"#,
                    );
                    for m in r.captures_iter(&xml) {
                        add_toc(&mut toc_titles, &m[2], &m[1], &ncx_href);
                    }
                }
            }
        }

        // 4. Build chapters in spine order: (title, paragraphs, files).
        let mut built: Vec<(Option<String>, Vec<String>, Vec<String>)> = Vec::new();
        for file in &spine {
            let Some(html) = ar.text(file) else { continue };
            let paras = paragraphs_from_html(&html);
            if let Some(t) = toc_titles.get(file) {
                built.push((Some(t.clone()), paras, vec![file.clone()]));
            } else if built.is_empty() || toc_titles.is_empty() {
                built.push((first_heading(&html), paras, vec![file.clone()]));
            } else {
                let last = built.last_mut().unwrap();
                last.1.extend(paras);
                last.2.push(file.clone());
            }
        }

        let mut zawgyi = false;
        let mut chapters = Vec::new();
        for (ctitle, paras, files) in built {
            if paras.is_empty() {
                continue;
            }
            let (text, converted) = normalize_text(&paras.join("\n"));
            zawgyi |= converted;
            let ctitle = ctitle.unwrap_or_else(|| py::slice(&paras[0], 0, 40).to_string());
            let (ctitle, _) = normalize_text(&ctitle);
            chapters.push(Chapter { id: chapters.len(), title: ctitle, text, files });
        }
        if chapters.is_empty() {
            return Err(EpubError::NoText);
        }
        let (title, _) = normalize_text(&title);
        let (author, _) = normalize_text(&author);
        let names = ar.names.clone();
        Ok(Self {
            path,
            title,
            author,
            identifier,
            language,
            chapters,
            cover_path: cover,
            opf_path,
            zawgyi_converted: zawgyi,
            zip: Mutex::new(ar.zip),
            names,
        })
    }

    /// Raw bytes of a file inside the EPUB (case-insensitive fallback).
    pub fn read_bytes(&self, name: &str) -> Option<Vec<u8>> {
        let real = if self.names.iter().any(|n| n == name) {
            name.to_string()
        } else {
            let low = name.to_lowercase();
            self.names.iter().find(|n| n.to_lowercase() == low)?.clone()
        };
        let mut zip = self.zip.lock().unwrap_or_else(|e| e.into_inner());
        let mut f = zip.by_name(&real).ok()?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).ok()?;
        Some(buf)
    }

    /// Cover image bytes and MIME type.
    pub fn cover_bytes(&self) -> Option<(Vec<u8>, &'static str)> {
        let p = self.cover_path.as_deref()?;
        let data = self.read_bytes(p)?;
        let mime = if p.to_lowercase().ends_with(".png") { "image/png" } else { "image/jpeg" };
        Some((data, mime))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(resolve("../img/a%20b.png", "OEBPS/text"), "OEBPS/img/a b.png");
        assert_eq!(resolve("./x.html", ""), "x.html");
        assert_eq!(dirname("OEBPS/content.opf"), "OEBPS");
        assert_eq!(dirname("content.opf"), "");
        assert_eq!(dirname("/a"), "/");
    }
}
