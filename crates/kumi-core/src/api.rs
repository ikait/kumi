use serde::{Deserialize, Serialize};

use crate::display_list::LayoutResult;
use crate::error::Result;
use crate::import::{DocumentAdapter, MarkdownAdapter, PlainTextAdapter, XhtmlAdapter};
use crate::layout::{LayoutEngine, ViewportSpec};
use crate::model::Publication;
use crate::pagination::ChapterPages;
use crate::shaping::Shaper;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceFormat {
    PlainText,
    Markdown,
    Xhtml,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutSourceRequest {
    pub format: SourceFormat,
    pub content: String,
    pub viewport: ViewportSpec,
}

pub struct KumiEngine<S> {
    layout_engine: LayoutEngine<S>,
}

impl<S: Shaper> KumiEngine<S> {
    pub fn new(shaper: S) -> Self {
        Self {
            layout_engine: LayoutEngine::new(shaper),
        }
    }

    pub fn import_source(&self, format: SourceFormat, content: &str) -> Result<Publication> {
        match format {
            SourceFormat::PlainText => PlainTextAdapter.import(content),
            SourceFormat::Markdown => MarkdownAdapter.import(content),
            SourceFormat::Xhtml => XhtmlAdapter.import(content),
        }
    }

    pub fn layout_source(&self, request: LayoutSourceRequest) -> Result<LayoutResult> {
        let publication = self.import_source(request.format, &request.content)?;
        self.layout_engine
            .layout_publication(&publication, request.viewport)
    }

    /// 一章分のページの原文範囲だけを求める。描画用の組版結果は呼び出し後に残らない。
    pub fn layout_source_pages(&self, request: LayoutSourceRequest) -> Result<ChapterPages> {
        let chapter = self.import_source(request.format, &request.content)?;
        self.layout_engine
            .layout_chapter_pages(&chapter, request.viewport)
    }
}
