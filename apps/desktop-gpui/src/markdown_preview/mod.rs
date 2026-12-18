//! Rendered Markdown for a note's preview pane: the `markdown-render` tree drawn with GPUI, one
//! virtualized list item per top-level block. Rendering runs on a background thread and the newest
//! source wins, so typing never waits on math, diagrams or highlighting. Blocks whose key did not
//! change keep their list item, measured height and decoded images.

mod blocks;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;

use anlg_markdown_render::{Block, Document, Inline, Options, Svg, TopBlock, attachment_id};
use gpui::{
    App, Context, EventEmitter, Image, ImageFormat, ImageSource, IntoElement, ListAlignment,
    ListOffset, ListState, Render, SharedString, Task, Window, div, list, prelude::*, px,
};

use crate::contracts::EditorEvent;
use crate::ui::theme::{self, Theme};

/// The user scrolled the preview; read [`MarkdownPreview::top_visible_line`] to follow it.
#[derive(Clone, Copy, Debug)]
pub struct PreviewScrolled;

pub struct MarkdownPreview {
    source: SharedString,
    /// Options of the render in flight or shown; changes with the window's appearance.
    options: Options,
    blocks: Vec<TopBlock>,
    /// Decoded SVG images by the address of their bytes, which the render caches keep stable for
    /// an unchanged formula or diagram.
    images: HashMap<usize, Arc<Image>>,
    /// Attachment images resolved by the embedder (the editor's attachment service), by id.
    attachments: HashMap<String, ImageSource>,
    list: ListState,
    generation: u64,
    render_task: Option<Task<()>>,
    /// A scroll requested before the blocks it targets were rendered.
    pending_line: Option<usize>,
}

impl EventEmitter<EditorEvent> for MarkdownPreview {}
impl EventEmitter<PreviewScrolled> for MarkdownPreview {}

fn options_for(colors: &Theme, dark: bool) -> Options {
    let rgba = colors.foreground.to_rgb();
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
    Options {
        dark,
        foreground: (channel(rgba.r) << 16) | (channel(rgba.g) << 8) | channel(rgba.b),
    }
}

impl MarkdownPreview {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(600.));
        let view = cx.entity().downgrade();
        list.set_scroll_handler(move |_, _, cx| {
            view.update(cx, |_, cx| cx.emit(PreviewScrolled)).ok();
        });
        Self {
            source: SharedString::default(),
            options: options_for(&Theme::light(), false),
            blocks: Vec::new(),
            images: HashMap::new(),
            attachments: HashMap::new(),
            list,
            generation: 0,
            render_task: None,
            pending_line: None,
        }
    }

    pub fn set_source(&mut self, source: SharedString, cx: &mut Context<Self>) {
        if source == self.source {
            return;
        }
        self.source = source;
        self.request_render(cx);
    }

    /// Renders off the main thread. Replacing the task drops the previous one, so only the newest
    /// source's result is applied.
    fn request_render(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        let source = self.source.clone();
        let options = self.options;
        self.render_task = Some(cx.spawn(async move |this, cx| {
            let document = cx
                .background_spawn(async move { anlg_markdown_render::render(&source, &options) })
                .await;
            this.update(cx, |this, cx| {
                if this.generation == generation {
                    this.apply(document, cx);
                }
            })
            .ok();
        }));
    }

    fn apply(&mut self, document: Document, cx: &mut Context<Self>) {
        let old: Vec<u64> = self.blocks.iter().map(|block| block.key).collect();
        let new: Vec<u64> = document.blocks.iter().map(|block| block.key).collect();
        // Splice only the changed middle, so unchanged blocks keep their measured heights.
        let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let suffix = old[prefix..]
            .iter()
            .rev()
            .zip(new[prefix..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        self.list
            .splice(prefix..old.len() - suffix, new.len() - prefix - suffix);

        let mut images = HashMap::new();
        for block in &document.blocks {
            each_svg(&block.block, &mut |svg| {
                let key = svg_key(svg);
                let image = self.images.get(&key).cloned().unwrap_or_else(|| {
                    Arc::new(Image::from_bytes(ImageFormat::Svg, svg.data.to_vec()))
                });
                images.insert(key, image);
            });
        }
        self.images = images;
        self.blocks = document.blocks;
        if let Some(line) = self.pending_line.take() {
            self.scroll_to_line(line, cx);
        }
        cx.notify();
    }

    /// Ids of the `attachment://` and `shared-attachment://` images the note shows, for the
    /// embedder to resolve with [`Self::set_attachment_image`]; unresolved ones draw as file chips.
    pub fn attachment_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        for block in &self.blocks {
            each_image(&block.block, &mut |url| {
                if let Some(id) = attachment_id(url)
                    && !ids.iter().any(|known| known == id)
                {
                    ids.push(id.to_owned());
                }
            });
        }
        ids
    }

    pub fn set_attachment_image(
        &mut self,
        id: impl Into<String>,
        image: ImageSource,
        cx: &mut Context<Self>,
    ) {
        self.attachments.insert(id.into(), image);
        self.list.remeasure();
        cx.notify();
    }

    /// Scrolls so source line `line` (0-based) is at the top, interpolating inside the block that
    /// holds it by the block's measured height.
    pub fn scroll_to_line(&mut self, line: usize, cx: &mut Context<Self>) {
        if self.blocks.is_empty() {
            self.pending_line = Some(line);
            return;
        }
        let index = self
            .blocks
            .partition_point(|block| block.lines.start <= line)
            .saturating_sub(1);
        let block = &self.blocks[index];
        let span = block.lines.len().max(1) as f32;
        let fraction = (line.saturating_sub(block.lines.start) as f32 / span).min(1.0);
        let height = self
            .list
            .bounds_for_item(index)
            .map_or(px(0.), |bounds| bounds.size.height);
        self.list.scroll_to(ListOffset {
            item_ix: index,
            offset_in_item: height * fraction,
        });
        cx.notify();
    }

    /// The source line at the top of the viewport, or `None` before anything is rendered.
    pub fn top_visible_line(&self) -> Option<usize> {
        let top = self.list.logical_scroll_top();
        let block = self.blocks.get(top.item_ix)?;
        let height = self
            .list
            .bounds_for_item(top.item_ix)
            .map(|bounds| bounds.size.height)
            .filter(|height| *height > px(0.));
        let fraction = height.map_or(0.0, |height| (top.offset_in_item / height).clamp(0.0, 1.0));
        Some(block.lines.start + (block.lines.len() as f32 * fraction) as usize)
    }

    /// Scrolls to the display block that defines `label` (an \eqref target).
    fn scroll_to_label(&mut self, label: &str, cx: &mut Context<Self>) {
        let found = self.blocks.iter().position(|block| {
            matches!(&block.block, Block::Math { labels, .. } if labels.iter().any(|l| l == label))
        });
        if let Some(index) = found {
            self.list.scroll_to_reveal_item(index);
            cx.notify();
        }
    }

    fn scroll_to_footnotes(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self
            .blocks
            .iter()
            .position(|block| matches!(block.block, Block::Footnotes(_)))
        {
            self.list.scroll_to_reveal_item(index);
            cx.notify();
        }
    }

    fn render_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let Some(block) = self.blocks.get(index) else {
            return div().into_any_element();
        };
        let style = blocks::Style {
            colors: theme::theme(window),
            mono: theme::monospace_font(cx),
            images: &self.images,
            attachments: &self.attachments,
            view: cx.entity().downgrade(),
        };
        let top = matches!(block.block, Block::Heading { .. }) && index > 0;
        div()
            .px(px(24.))
            .when(top, |row| row.pt(px(8.)))
            .pb(px(12.))
            .child(blocks::block(
                &block.block,
                &style,
                &format!("md-{}", block.key),
            ))
            .into_any_element()
    }
}

/// Calls `f` with the URL of every image block, including those nested in lists and quotes.
fn each_image(block: &Block, f: &mut impl FnMut(&str)) {
    match block {
        Block::Image { url, .. } => f(url),
        Block::List { items, .. } => {
            for item in items {
                item.blocks.iter().for_each(|block| each_image(block, f));
            }
        }
        Block::Quote(blocks) | Block::Alert { blocks, .. } => {
            blocks.iter().for_each(|block| each_image(block, f));
        }
        _ => {}
    }
}

fn svg_key(svg: &Svg) -> usize {
    Arc::as_ptr(&svg.data).cast::<u8>() as usize
}

/// Calls `f` on every SVG a block draws.
fn each_svg(block: &Block, f: &mut impl FnMut(&Svg)) {
    let inlines = |content: &[Inline], f: &mut dyn FnMut(&Svg)| {
        for inline in content {
            if let Inline::Math { math, .. } = inline
                && let Ok(svg) = &math.result
            {
                f(svg);
            }
        }
    };
    match block {
        Block::Paragraph(content) | Block::Heading { content, .. } => inlines(content, f),
        Block::List { items, .. } => {
            for item in items {
                item.blocks.iter().for_each(|block| each_svg(block, f));
            }
        }
        Block::Quote(blocks) | Block::Alert { blocks, .. } => {
            blocks.iter().for_each(|block| each_svg(block, f));
        }
        Block::Footnotes(notes) => {
            for note in notes {
                note.blocks.iter().for_each(|block| each_svg(block, f));
            }
        }
        Block::Table { header, rows, .. } => {
            for cell in header.iter().chain(rows.iter().flatten()) {
                inlines(cell, f);
            }
        }
        Block::Diagram(Ok(svg)) => f(svg),
        Block::Math { math, .. } => {
            if let Ok(svg) = &math.result {
                f(svg);
            }
        }
        _ => {}
    }
}

impl Render for MarkdownPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Formulas, code and diagrams are colored by the render, so a theme change re-renders.
        let colors = theme::theme(window);
        let options = options_for(&colors, theme::is_dark(window));
        if options != self.options {
            self.options = options;
            self.request_render(cx);
        }
        div()
            .size_full()
            .bg(colors.background)
            .text_color(colors.foreground)
            .text_size(px(15.))
            .line_height(px(24.))
            .child(
                list(
                    self.list.clone(),
                    cx.processor(|this, index: usize, window, cx| {
                        this.render_row(index, window, cx)
                    }),
                )
                .size_full()
                .py(px(16.)),
            )
    }
}

/// Used by link clicks inside the list, which run outside the view's own context.
fn open_link(view: &gpui::WeakEntity<MarkdownPreview>, url: &str, cx: &mut App) {
    let url: Arc<str> = url.into();
    view.update(cx, |_, cx| cx.emit(EditorEvent::OpenLink(url)))
        .ok();
}
