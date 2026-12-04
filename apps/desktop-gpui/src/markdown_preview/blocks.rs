//! Elements for the render tree's blocks and inline runs.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use anlg_markdown_render::{
    AlertKind, Align, Block, CodeStyle, Inline, ListItem, Math, Style as Look, Svg, attachment_id,
};
use desktop_runtime::{AttachmentId, HumanId};
use gpui::{
    AnyElement, App, FontStyle, FontWeight, HighlightStyle, Hsla, Image, ImageSource,
    InteractiveText, Resource, SharedString, StrikethroughStyle, StyledText, UnderlineStyle,
    WeakEntity, div, img, prelude::*, px, relative, rgb,
};

use super::{MarkdownPreview, open_link, svg_key};
use crate::contracts::EditorEvent;
use crate::ui::theme::{MEDIUM, Theme, radius};

pub struct Style<'a> {
    pub colors: Theme,
    pub mono: SharedString,
    pub images: &'a HashMap<usize, Arc<Image>>,
    /// Attachment images the embedder resolved, by attachment id.
    pub attachments: &'a HashMap<String, ImageSource>,
    pub view: WeakEntity<MarkdownPreview>,
}

/// Distance from a 24px text line's bottom to the baseline of its 15px text; inline formulas are
/// lowered by their depth below it.
const BASELINE: f32 = 7.5;

pub fn block(block: &Block, style: &Style, id: &str) -> AnyElement {
    let colors = &style.colors;
    match block {
        Block::Paragraph(content) => text(content, style, id),
        Block::Heading { level, content } => {
            let (size, line) = match level {
                1 => (26., 34.),
                2 => (22., 30.),
                3 => (19., 26.),
                4 => (17., 24.),
                5 => (15., 22.),
                _ => (14., 20.),
            };
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(size))
                .line_height(px(line))
                .child(text(content, style, id))
                .into_any_element()
        }
        Block::List {
            ordered,
            start,
            items,
        } => list(*ordered, *start, items, style, id),
        Block::Quote(blocks) => div()
            .border_l_2()
            .border_color(colors.border)
            .pl(px(12.))
            .text_color(colors.muted_foreground)
            .child(stack(blocks, style, id))
            .into_any_element(),
        Block::Alert {
            kind,
            title,
            blocks,
        } => {
            let accent = alert_color(*kind, colors);
            div()
                .border_l_2()
                .border_color(accent)
                .pl(px(12.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(accent)
                        .child(title.clone()),
                )
                .child(stack(blocks, style, id))
                .into_any_element()
        }
        Block::Code { text, spans, .. } => code(text, spans, style, id),
        Block::Diagram(Ok(svg)) => wide(image(svg, style), id),
        Block::Diagram(Err(message)) => failure("Mermaid", message, style),
        Block::Math { math, .. } => match &math.result {
            Ok(svg) => wide(image(svg, style), id),
            Err(message) => failure(&math.tex, message, style),
        },
        Block::Table {
            align,
            header,
            rows,
        } => table(align, header, rows, style, id),
        Block::Footnotes(notes) => div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .pt(px(12.))
            .border_t_1()
            .border_color(colors.border)
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(colors.muted_foreground)
            .children(notes.iter().map(|note| {
                div()
                    .flex()
                    .gap(px(6.))
                    .child(div().flex_none().child(format!("{}.", note.number)))
                    .child(div().flex_1().min_w_0().child(stack(
                        &note.blocks,
                        style,
                        &format!("{id}-{}", note.number),
                    )))
            }))
            .into_any_element(),
        Block::Rule => div().h(px(1.)).bg(colors.border).into_any_element(),
        Block::Image {
            url, alt, width, ..
        } => picture(url, alt, *width, style, id),
    }
}

fn stack(blocks: &[Block], style: &Style, id: &str) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .min_w_0()
        .children(
            blocks
                .iter()
                .enumerate()
                .map(|(index, child)| block(child, style, &format!("{id}-{index}"))),
        )
        .into_any_element()
}

fn list(ordered: bool, start: u32, items: &[ListItem], style: &Style, id: &str) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .children(items.iter().enumerate().map(|(position, item)| {
            let marker = match (item.checked, ordered) {
                (Some(true), _) => "☑".to_owned(),
                (Some(false), _) => "☐".to_owned(),
                (None, true) => format!("{}.", u64::from(start) + position as u64),
                (None, false) => "•".to_owned(),
            };
            div()
                .flex()
                .child(
                    div()
                        .w(px(24.))
                        .flex_none()
                        .flex()
                        .justify_end()
                        .pr(px(6.))
                        .text_color(style.colors.muted_foreground)
                        .child(marker),
                )
                .child(div().flex_1().min_w_0().child(stack(
                    &item.blocks,
                    style,
                    &format!("{id}-{position}"),
                )))
        }))
        .into_any_element()
}

fn alert_color(kind: AlertKind, colors: &Theme) -> Hsla {
    match kind {
        AlertKind::Note => colors.chart_3,
        AlertKind::Tip => colors.chart_2,
        AlertKind::Important => colors.primary,
        AlertKind::Warning => colors.chart_4,
        AlertKind::Caution => colors.destructive,
    }
}

fn code(text: &str, spans: &[(Range<usize>, CodeStyle)], style: &Style, id: &str) -> AnyElement {
    let highlights = spans.iter().map(|(range, look)| {
        (
            range.clone(),
            HighlightStyle {
                color: Some(rgb(look.color).into()),
                font_weight: look.bold.then_some(FontWeight::BOLD),
                font_style: look.italic.then_some(FontStyle::Italic),
                ..HighlightStyle::default()
            },
        )
    });
    div()
        .id(SharedString::from(format!("{id}-code")))
        .overflow_x_scroll()
        .rounded(radius::LG)
        .bg(style.colors.muted)
        .p(px(12.))
        .font_family(style.mono.clone())
        .text_size(px(13.))
        .line_height(px(20.))
        .child(div().whitespace_nowrap().child(
            StyledText::new(SharedString::from(text.to_owned())).with_highlights(highlights),
        ))
        .into_any_element()
}

/// Display content wider than the pane scrolls sideways instead of overflowing it.
fn wide(content: AnyElement, id: &str) -> AnyElement {
    div()
        .id(SharedString::from(format!("{id}-wide")))
        .overflow_x_scroll()
        .flex()
        .justify_center()
        .child(content)
        .into_any_element()
}

fn image(svg: &Svg, style: &Style) -> AnyElement {
    match style.images.get(&svg_key(svg)) {
        Some(image) => img(image.clone())
            .flex_none()
            .w(px(svg.width))
            .h(px(svg.height))
            .into_any_element(),
        None => div()
            .flex_none()
            .w(px(svg.width))
            .h(px(svg.height))
            .into_any_element(),
    }
}

/// A formula or diagram that failed: its source and the renderer's message.
fn failure(source: &str, message: &str, style: &Style) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(12.))
        .rounded(radius::LG)
        .border_1()
        .border_color(style.colors.destructive)
        .child(
            div()
                .font_family(style.mono.clone())
                .text_size(px(13.))
                .text_color(style.colors.destructive)
                .child(source.to_owned()),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(style.colors.muted_foreground)
                .child(message.to_owned()),
        )
        .into_any_element()
}

fn picture(url: &str, alt: &str, width: Option<u16>, style: &Style, id: &str) -> AnyElement {
    let source: Option<ImageSource> = if let Some(attachment) = attachment_id(url) {
        // Until the embedder resolves it, an attachment image is its file chip.
        let Some(source) = style.attachments.get(attachment) else {
            let mut runs = Runs::default();
            let name = if alt.is_empty() { attachment } else { alt };
            runs.push(
                name,
                Look::default(),
                Some(Target::Attachment(attachment.to_owned())),
                style,
            );
            return runs.element(style, id);
        };
        Some(source.clone())
    } else if url.starts_with("https://") || url.starts_with("http://") {
        Some(SharedString::from(url.to_owned()).into())
    } else {
        let path = std::path::Path::new(url);
        path.is_absolute()
            .then(|| ImageSource::Resource(Resource::Path(Arc::from(path))))
    };
    let alt = SharedString::from(alt.to_owned());
    let muted = style.colors.muted_foreground;
    match source {
        Some(source) => img(source)
            .max_w_full()
            .when_some(width, |image, width| {
                image.w(relative(f32::from(width) / 100.))
            })
            .with_fallback(move || {
                div()
                    .text_color(muted)
                    .child(alt.clone())
                    .into_any_element()
            })
            .into_any_element(),
        None => div().text_color(muted).child(alt).into_any_element(),
    }
}

fn table(
    align: &[Align],
    header: &[Vec<Inline>],
    rows: &[Vec<Vec<Inline>>],
    style: &Style,
    id: &str,
) -> AnyElement {
    let colors = &style.colors;
    let row = |cells: &[Vec<Inline>], key: String, head: bool| {
        div()
            .flex()
            .w_full()
            .when(head, |row| {
                row.bg(colors.muted).font_weight(FontWeight::SEMIBOLD)
            })
            .when(!head, |row| row.border_t_1().border_color(colors.border))
            .children(cells.iter().enumerate().map(|(column, content)| {
                div()
                    .flex_1()
                    .min_w(px(80.))
                    .px(px(12.))
                    .py(px(6.))
                    .flex()
                    .map(|cell| match align.get(column) {
                        Some(Align::Right) => cell.justify_end(),
                        Some(Align::Center) => cell.justify_center(),
                        _ => cell,
                    })
                    .child(text(content, style, &format!("{key}-{column}")))
            }))
    };
    div()
        .id(SharedString::from(format!("{id}-table")))
        .overflow_x_scroll()
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_full()
                .rounded(radius::LG)
                .border_1()
                .border_color(colors.border)
                .overflow_hidden()
                .child(row(header, format!("{id}-h"), true))
                .children(
                    rows.iter()
                        .enumerate()
                        .map(|(index, cells)| row(cells, format!("{id}-{index}"), false)),
                ),
        )
        .into_any_element()
}

/// Where a clickable run leads.
#[derive(Clone)]
enum Target {
    Url(String),
    Footnotes,
    Label(String),
    Attachment(String),
    Human(String),
    /// A chip with nowhere to go.
    Atom,
}

impl Target {
    /// Atoms (attachments, mentions) draw as chips rather than underlined links.
    fn chip(&self) -> bool {
        matches!(
            self,
            Target::Attachment(_) | Target::Human(_) | Target::Atom
        )
    }
}

fn follow(view: &WeakEntity<MarkdownPreview>, target: &Target, cx: &mut App) {
    match target {
        Target::Url(url) => open_link(view, url, cx),
        Target::Footnotes => {
            view.update(cx, |this, cx| this.scroll_to_footnotes(cx))
                .ok();
        }
        Target::Label(label) => {
            view.update(cx, |this, cx| this.scroll_to_label(label, cx))
                .ok();
        }
        Target::Attachment(id) => {
            let id = AttachmentId(id.as_str().into());
            view.update(cx, |_, cx| cx.emit(EditorEvent::OpenAttachment(id)))
                .ok();
        }
        Target::Human(id) => {
            let id = HumanId(id.as_str().into());
            view.update(cx, |_, cx| cx.emit(EditorEvent::MentionHuman(id)))
                .ok();
        }
        Target::Atom => {}
    }
}

/// One text element's string, styles and click targets.
#[derive(Default)]
struct Runs {
    text: String,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    mono: Vec<(Range<usize>, SharedString)>,
    targets: Vec<(Range<usize>, Target)>,
}

impl Runs {
    fn push(&mut self, text: &str, look: Look, target: Option<Target>, style: &Style) {
        if text.is_empty() {
            return;
        }
        let range = self.text.len()..self.text.len() + text.len();
        self.text.push_str(text);
        let colors = &style.colors;
        let chip = target.as_ref().is_some_and(Target::chip);
        let link = target.is_some() && !chip;
        self.highlights.push((
            range.clone(),
            HighlightStyle {
                font_weight: if look.bold {
                    Some(FontWeight::SEMIBOLD)
                } else {
                    (link || chip).then_some(MEDIUM)
                },
                font_style: look.italic.then_some(FontStyle::Italic),
                color: if link {
                    Some(colors.primary)
                } else if chip {
                    Some(colors.foreground)
                } else {
                    look.small.then_some(colors.muted_foreground)
                },
                background_color: if look.highlight {
                    Some(colors.chart_4.opacity(0.35))
                } else {
                    (look.code || look.kbd || chip).then_some(colors.muted)
                },
                strikethrough: look.strike.then_some(StrikethroughStyle {
                    thickness: px(1.),
                    color: None,
                }),
                underline: (look.underline || link).then_some(UnderlineStyle {
                    thickness: px(1.),
                    color: None,
                    wavy: false,
                }),
                ..HighlightStyle::default()
            },
        ));
        if look.code || look.kbd {
            self.mono.push((range.clone(), style.mono.clone()));
        }
        if let Some(target) = target {
            self.targets.push((range, target));
        }
    }

    fn element(self, style: &Style, id: &str) -> AnyElement {
        let styled = StyledText::new(SharedString::from(self.text))
            .with_highlights(self.highlights)
            .with_font_family_overrides(self.mono);
        if self.targets.is_empty() {
            return styled.into_any_element();
        }
        let (ranges, targets): (Vec<_>, Vec<_>) = self.targets.into_iter().unzip();
        let view = style.view.clone();
        InteractiveText::new(SharedString::from(id.to_owned()), styled)
            .on_click(ranges, move |index, _, cx| {
                follow(&view, &targets[index], cx)
            })
            .into_any_element()
    }
}

/// The text and target a non-math inline shows as.
fn run(inline: &Inline) -> Option<(String, Look, Option<Target>)> {
    Some(match inline {
        Inline::Text {
            link: Some(url),
            text,
            style,
        } if attachment_id(url).is_some() => (
            text.replace('\n', " "),
            *style,
            attachment_id(url).map(|id| Target::Attachment(id.to_owned())),
        ),
        // Soft line breaks inside a paragraph read as spaces.
        Inline::Text { text, style, link } => (
            text.replace('\n', " "),
            *style,
            link.clone().map(Target::Url),
        ),
        Inline::Break => ("\n".into(), Look::default(), None),
        Inline::FootnoteRef { number, .. } => (
            format!("[{number}]"),
            Look {
                sup: true,
                ..Look::default()
            },
            Some(Target::Footnotes),
        ),
        Inline::EqRef { label, text, found } => (
            text.clone(),
            Look::default(),
            found.then(|| Target::Label(label.clone())),
        ),
        Inline::Image { url, alt, .. } => (
            if alt.is_empty() {
                url.clone()
            } else {
                alt.clone()
            },
            Look::default(),
            Some(match attachment_id(url) {
                Some(id) => Target::Attachment(id.to_owned()),
                None => Target::Url(url.clone()),
            }),
        ),
        Inline::Tag { .. } => return tag(inline),
        Inline::Math { .. } => return None,
    })
}

/// The editor's atoms, drawn as chips (mentions, attachments) or links (app links, clips).
fn tag(inline: &Inline) -> Option<(String, Look, Option<Target>)> {
    let Inline::Tag { name, label, .. } = inline else {
        return None;
    };
    let attr = |key: &str| inline.attr(key).filter(|value| !value.is_empty());
    let link = |url: Option<&str>| url.map(|url| Target::Url(url.to_owned()));
    Some(match name.as_str() {
        "mention" => (
            format!("@{}", attr("label").unwrap_or(label)),
            Look::default(),
            match (attr("type"), attr("id")) {
                (Some("human"), Some(id)) => Some(Target::Human(id.to_owned())),
                // Other mentions have no route from the preview; they still draw as chips.
                _ => Some(Target::Atom),
            },
        ),
        "app-link" => {
            // The editor's chip text: header, then the muted subline.
            let (header, subline) = crate::editor::app_link::display_parts(&app_link_attrs(inline));
            let text = [header, subline]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let text = if text.is_empty() {
                attr("url").unwrap_or(label).to_owned()
            } else {
                text
            };
            (text, Look::default(), link(attr("url")))
        }
        "session" => (
            attr("title").unwrap_or(label).to_owned(),
            Look::default(),
            Some(Target::Atom),
        ),
        "attachment" => (
            attr("name").unwrap_or(label).to_owned(),
            Look::default(),
            attr("id").map(|id| Target::Attachment(id.to_owned())),
        ),
        "clip" => (
            if label.is_empty() {
                "Clip".to_owned()
            } else {
                label.clone()
            },
            Look::default(),
            link(attr("src")),
        ),
        _ => (label.clone(), Look::default(), None),
    })
}

/// A tag's attributes as the editor's app-link node attrs: camelCase keys, `number` numeric.
fn app_link_attrs(inline: &Inline) -> serde_json::Value {
    let Inline::Tag { attrs, .. } = inline else {
        return serde_json::Value::Null;
    };
    let mut out = serde_json::Map::new();
    for (key, value) in attrs {
        let mut camel = String::new();
        let mut upper = false;
        for c in key.chars() {
            if c == '-' {
                upper = true;
            } else if upper {
                camel.push(c.to_ascii_uppercase());
                upper = false;
            } else {
                camel.push(c);
            }
        }
        let value = match (camel.as_str(), value.parse::<u64>()) {
            ("number", Ok(number)) => serde_json::Value::from(number),
            _ => serde_json::Value::from(value.as_str()),
        };
        out.insert(camel, value);
    }
    serde_json::Value::Object(out)
}

/// Inline content. Plain styled runs are one text element, which wraps natively; content with
/// formulas or resized runs (sub, sup, small) flows as wrapped word-sized pieces, because a GPUI
/// text element can hold neither images nor several font sizes.
fn text(content: &[Inline], style: &Style, id: &str) -> AnyElement {
    let flowing = content.iter().any(|inline| match inline {
        Inline::Math { .. } | Inline::FootnoteRef { .. } => true,
        Inline::Text { style, .. } => style.sub || style.sup || style.small,
        _ => false,
    });
    if !flowing {
        let mut runs = Runs::default();
        for (text, look, target) in content.iter().filter_map(run) {
            runs.push(&text, look, target, style);
        }
        return runs.element(style, id);
    }
    let mut pieces: Vec<AnyElement> = Vec::new();
    for inline in content {
        if let Inline::Math { math, display } = inline {
            pieces.push(formula(
                math,
                *display,
                style,
                &format!("{id}-{}", pieces.len()),
            ));
            continue;
        }
        let Some((text, look, target)) = run(inline) else {
            continue;
        };
        if text == "\n" {
            pieces.push(div().w_full().into_any_element());
            continue;
        }
        for word in text.split_inclusive(char::is_whitespace) {
            let mut runs = Runs::default();
            runs.push(word, look, target.clone(), style);
            let element = runs.element(style, &format!("{id}-{}", pieces.len()));
            pieces.push(
                div()
                    .when(look.small || look.sub || look.sup, |piece| {
                        piece.text_size(px(12.))
                    })
                    .when(look.sup, |piece| piece.relative().top(px(-6.)))
                    .when(look.sub, |piece| piece.relative().top(px(3.)))
                    .child(element)
                    .into_any_element(),
            );
        }
    }
    div()
        .flex()
        .flex_wrap()
        .items_end()
        .min_w_0()
        .children(pieces)
        .into_any_element()
}

fn formula(math: &Math, display: bool, style: &Style, id: &str) -> AnyElement {
    match &math.result {
        Ok(svg) if display => div()
            .w_full()
            .child(wide(image(svg, style), id))
            .into_any_element(),
        Ok(svg) => div()
            .flex_none()
            .mb(px(BASELINE - svg.depth))
            .child(image(svg, style))
            .into_any_element(),
        Err(_) => div()
            .font_family(style.mono.clone())
            .text_color(style.colors.destructive)
            .child(math.tex.clone())
            .into_any_element(),
    }
}
