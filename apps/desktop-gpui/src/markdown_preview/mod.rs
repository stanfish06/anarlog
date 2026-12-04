//! Rendered Markdown preview for the note editor. Placeholder rendering the source as plain
//! text until the full renderer lands; the API is what the editor depends on.

use gpui::{Context, ScrollHandle, SharedString, Window, div, prelude::*, px};

pub struct MarkdownPreview {
    source: SharedString,
    scroll: ScrollHandle,
}

impl MarkdownPreview {
    pub fn new(_: &mut Context<Self>) -> Self {
        Self {
            source: SharedString::default(),
            scroll: ScrollHandle::new(),
        }
    }

    pub fn set_source(&mut self, source: SharedString, cx: &mut Context<Self>) {
        if self.source != source {
            self.source = source;
            cx.notify();
        }
    }

    pub fn scroll_to_line(&mut self, line: usize, cx: &mut Context<Self>) {
        self.scroll.scroll_to_item(line);
        cx.notify();
    }

    pub fn top_visible_line(&self) -> Option<usize> {
        Some(self.scroll.top_item())
    }
}

impl Render for MarkdownPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("markdown-preview")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(12.))
            .children(self.source.split('\n').map(|line| {
                div()
                    .min_h(px(24.))
                    .child(SharedString::from(line.to_owned()))
            }))
    }
}
