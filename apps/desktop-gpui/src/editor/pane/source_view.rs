//! A note's Edit / Split / Preview layout and the scroll sync between source and preview.

use gpui::{
    AnyElement, App, Context, Div, Entity, ListOffset, MouseButton, Window, div, prelude::*, px,
};

use super::EditorPane;
use crate::{
    contracts::EditorEvent,
    editor::source::{self, ViewMode, ViewModes},
    markdown_preview::{MarkdownPreview, PreviewScrolled},
    ui::{
        a11y::Accessible,
        theme::{radius, theme},
    },
};

/// Height of the Edit / Split / Preview bar above editable source: a 22px option, 2px padding on
/// each side, and 4px below. Overlays anchored to the first source line offset by this.
pub(crate) const MODE_BAR_HEIGHT: f32 = 30.;

impl EditorPane {
    /// The mode this note shows: the app-wide choice, or Preview while the note is read-only.
    /// Space the mode bar takes above the first source line; zero for rich or read-only editors.
    pub fn mode_bar_height(&self) -> gpui::Pixels {
        px(if self.source && !self.read_only {
            MODE_BAR_HEIGHT
        } else {
            0.
        })
    }

    pub(in crate::editor) fn view_mode(&self, cx: &App) -> ViewMode {
        if self.read_only {
            ViewMode::Preview
        } else {
            ViewModes::get(cx).mode
        }
    }

    /// The mode control, then the source and the preview side by side, or one of them.
    pub(in crate::editor) fn source_body(
        &mut self,
        editor: Div,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mode = self.view_mode(cx);
        // The preview opens where the source was being read.
        let align = mode != ViewMode::Edit && self.shown_mode != Some(mode);
        self.shown_mode = Some(mode);
        let preview = (mode != ViewMode::Edit).then(|| self.update_preview(cx));
        if align && let Some(preview) = &preview {
            let line = self.source_top_line();
            self.synced_line = Some(line);
            preview.update(cx, |preview, cx| preview.scroll_to_line(line, cx));
        } else if mode == ViewMode::Split {
            self.sync_preview(cx);
        }
        let colors = theme(window);
        let footer = (mode == ViewMode::Preview)
            .then(|| self.footer.clone())
            .flatten();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .when(!self.read_only, |view| {
                view.child(
                    div()
                        .flex()
                        .justify_end()
                        .items_start()
                        .h(px(MODE_BAR_HEIGHT))
                        .px_3()
                        .child(
                            div()
                                .id("note-view-mode")
                                .a11y_group(gpui::Role::Group, "View")
                                .flex()
                                .gap(px(2.))
                                .p(px(2.))
                                .rounded(radius::FULL)
                                .bg(colors.muted)
                                .children(ViewMode::ALL.into_iter().map(|option| {
                                    let on = option == mode;
                                    div()
                                        .id(option.label())
                                        .a11y_button(option.label())
                                        .aria_toggled(crate::ui::a11y::toggled(on))
                                        .a11y_press(cx, move |this, _, cx| {
                                            ViewModes::choose(option, &this.context.runtime, cx);
                                        })
                                        .h(px(22.))
                                        .px_2()
                                        .flex()
                                        .items_center()
                                        .rounded(radius::FULL)
                                        .text_xs()
                                        .cursor_pointer()
                                        .when_else(
                                            on,
                                            |view| {
                                                view.bg(colors.background)
                                                    .text_color(colors.foreground)
                                            },
                                            |view| {
                                                view.text_color(colors.muted_foreground).hover(
                                                    |style| style.text_color(colors.foreground),
                                                )
                                            },
                                        )
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, window, cx| {
                                                ViewModes::choose(
                                                    option,
                                                    &this.context.runtime,
                                                    cx,
                                                );
                                                this.focus.focus(window, cx);
                                                cx.stop_propagation();
                                            }),
                                        )
                                        .child(option.label())
                                })),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .when(mode != ViewMode::Preview, |row| {
                        row.child(
                            div()
                                .id("markdown-source")
                                .flex()
                                .flex_col()
                                .flex_1()
                                .h_full()
                                .min_w_0()
                                .on_mouse_move(cx.listener(|this, _, _, _| {
                                    this.preview_drives = false;
                                }))
                                .child(editor),
                        )
                    })
                    .when_some(preview, |row, preview| {
                        row.child(
                            div()
                                .id("markdown-preview-pane")
                                .flex()
                                .flex_col()
                                .flex_1()
                                .h_full()
                                .min_w_0()
                                .when(mode == ViewMode::Split, |view| {
                                    view.border_l_1().border_color(colors.border)
                                })
                                .on_mouse_move(cx.listener(|this, _, _, _| {
                                    this.preview_drives = true;
                                }))
                                // A click in the preview keeps keyboard focus for the mode keys
                                // but must not move the source caret.
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, window, cx| {
                                        this.focus.focus(window, cx);
                                        cx.stop_propagation();
                                    }),
                                )
                                .child(div().flex_1().min_h_0().child(preview))
                                .children(footer),
                        )
                    }),
            )
            .into_any_element()
    }

    /// The preview entity, given the source text whenever the document changed.
    fn update_preview(&mut self, cx: &mut Context<Self>) -> Entity<MarkdownPreview> {
        let preview = match &self.preview {
            Some(preview) => preview.clone(),
            None => {
                let preview = cx.new(MarkdownPreview::new);
                cx.subscribe(&preview, |this, _, _: &PreviewScrolled, cx| {
                    this.sync_source(cx)
                })
                .detach();
                // Attachment ids are known once a render lands.
                cx.observe(&preview, |this, preview, cx| {
                    this.feed_preview_images(&preview, cx)
                })
                .detach();
                // Links, attachments and mentions clicked in the preview act as in the editor.
                cx.subscribe(&preview, |_, _, event: &EditorEvent, cx| {
                    cx.emit(event.clone())
                })
                .detach();
                self.preview = Some(preview.clone());
                self.preview_images.clear();
                preview
            }
        };
        self.feed_preview_images(&preview, cx);
        if let Some(model) = &self.model
            && !self
                .preview_root
                .as_ref()
                .is_some_and(|root| std::sync::Arc::ptr_eq(root, &model.document.root))
        {
            self.preview_root = Some(model.document.root.clone());
            let text = source::source_text(&model.document);
            preview.update(cx, |preview, cx| preview.set_source(text.into(), cx));
        }
        preview
    }

    /// Resolves the attachment images the preview shows through the pane's attachment service and
    /// hands each one over once per resolution.
    fn feed_preview_images(&mut self, preview: &Entity<MarkdownPreview>, cx: &mut Context<Self>) {
        let generation = self.attachment_generation();
        for id in preview.read(cx).attachment_ids() {
            let cached = self.attachment_previews.get(&id).map(|cached| {
                let image = cached
                    .result
                    .as_ref()
                    .ok()
                    .filter(|preview| preview.mime.starts_with("image/"))
                    .map(|preview| preview.path.as_ref().clone());
                (cached.generation, image)
            });
            if cached
                .as_ref()
                .is_none_or(|(cached, _)| *cached < generation)
            {
                self.request_attachment_preview(id.clone(), false, cx);
            }
            let Some((cached, Some(path))) = cached else {
                continue;
            };
            if self.preview_images.get(&id) == Some(&cached) {
                continue;
            }
            let source = gpui::ImageSource::from(path);
            self.preview_images.insert(id.clone(), cached);
            preview.update(cx, |preview, cx| {
                preview.set_attachment_image(id, source, cx)
            });
        }
    }

    /// The source line at the top of the editor viewport (one list item per line).
    fn source_top_line(&self) -> usize {
        self.list
            .logical_scroll_top()
            .item_ix
            .min(self.list_count.saturating_sub(1))
    }

    /// Split mode, source leading: the preview follows the source's top line.
    pub(in crate::editor) fn sync_preview(&mut self, cx: &mut Context<Self>) {
        if !self.source || self.preview_drives || self.view_mode(cx) != ViewMode::Split {
            return;
        }
        let Some(preview) = self.preview.clone() else {
            return;
        };
        let line = self.source_top_line();
        if self.synced_line != Some(line) {
            self.synced_line = Some(line);
            preview.update(cx, |preview, cx| preview.scroll_to_line(line, cx));
        }
    }

    /// Split mode, preview leading: the source follows the preview's top line.
    fn sync_source(&mut self, cx: &mut Context<Self>) {
        if !self.preview_drives || self.view_mode(cx) != ViewMode::Split {
            return;
        }
        let Some(line) = self
            .preview
            .as_ref()
            .and_then(|preview| preview.read(cx).top_visible_line())
        else {
            return;
        };
        if self.synced_line != Some(line) {
            self.synced_line = Some(line);
            self.list.scroll_to(ListOffset {
                item_ix: line.min(self.list_count.saturating_sub(1)),
                offset_in_item: px(0.),
            });
            cx.notify();
        }
    }
}
