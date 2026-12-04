//! mdast (of the placeholder source) to the render tree.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

use markdown::mdast::{AlignKind, Html, Node, Text};
use regex::Regex;

use crate::source::{CLOSE, CONT, FLANK, Item, ItemKind, OPEN};
use crate::tex::{Macros, Numbering, ref_text, resolve_refs};
use crate::{
    AlertKind, Align, Block, Footnote, Inline, ListItem, Math, Options, Style, diagram, highlight,
    math,
};

pub struct Context<'a> {
    pub items: &'a [Item],
    /// Per item: TeX after definitions were extracted and numbering applied.
    pub tex: Vec<String>,
    /// Per item: labels a display block defines.
    pub labels: Vec<Vec<String>>,
    pub numbering: &'a Numbering,
    pub macros: &'a Macros,
    pub signature: String,
    pub options: Options,
}

/// What inline conversion yields: inline content, or a display construct that splits the
/// paragraph it was found in (block math, hidden definition lines).
enum Piece {
    Inline(Inline),
    Block(Block, Range<usize>),
    Hidden(Range<usize>),
}

pub struct Converter<'a> {
    cx: Context<'a>,
    /// Link reference definitions: identifier -> URL.
    definitions: HashMap<String, String>,
    /// Footnote identifier -> number, by first reference.
    footnotes: HashMap<String, usize>,
    footnote_blocks: Vec<(String, Vec<Block>, Range<usize>)>,
    pub equations: usize,
    pub errors: usize,
}

/// Raw inline HTML tags allowed through (no attributes). Everything else is shown as text.
static ALLOWED_HTML: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^<(/?)(kbd|sub|sup|mark|br|u|s|small|abbr|ins|del)\s*/?>$").unwrap()
});
/// Atoms that converted notes write as HTML-style tags (crates/tiptap's Markdown export).
static TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)^<(/?)(mention|app-link|attachment|session|task|clip)((?:\s+[^\s=/>]+(?:\s*=\s*(?:"[^"]*"|'[^']*'|[^\s"'>]+))?)*)\s*(/?)>$"#,
    )
    .unwrap()
});
static ATTR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"([^\s=/>]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+)))?"#).unwrap()
});
/// Any tag, to split a raw HTML block into the tag and text nodes inline conversion expects.
static ANY_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"</?[A-Za-z][A-Za-z0-9-]*(?:\s+[^\s=/>]+(?:\s*=\s*(?:"[^"]*"|'[^']*'|[^\s"'>]+))?)*\s*/?>"#)
        .unwrap()
});
static ALERT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\[!(TIP|NOTE|IMPORTANT|WARNING|CAUTION)\]([^\n\r]*)").unwrap()
});

fn lines(node: &Node) -> Range<usize> {
    node.position().map_or(0..0, |position| {
        position.start.line.saturating_sub(1)..position.end.line
    })
}

impl<'a> Converter<'a> {
    pub fn new(cx: Context<'a>) -> Self {
        Self {
            cx,
            definitions: HashMap::new(),
            footnotes: HashMap::new(),
            footnote_blocks: Vec::new(),
            equations: 0,
            errors: 0,
        }
    }

    pub fn document(&mut self, source: &str) -> Vec<(Block, Range<usize>)> {
        let Ok(tree) = markdown::to_mdast(source, &crate::source::options()) else {
            return Vec::new();
        };
        self.index(&tree);
        let mut out = Vec::new();
        for child in tree.children().into_iter().flatten() {
            self.block(child, &mut out);
        }
        let mut footnotes: Vec<(Footnote, Range<usize>)> =
            std::mem::take(&mut self.footnote_blocks)
                .into_iter()
                .filter_map(|(label, blocks, lines)| {
                    let number = *self.footnotes.get(&label)?;
                    Some((
                        Footnote {
                            label,
                            number,
                            blocks,
                        },
                        lines,
                    ))
                })
                .collect();
        if !footnotes.is_empty() {
            footnotes.sort_by_key(|(footnote, _)| footnote.number);
            let start = footnotes
                .iter()
                .map(|(_, lines)| lines.start)
                .min()
                .unwrap_or(0);
            let end = footnotes
                .iter()
                .map(|(_, lines)| lines.end)
                .max()
                .unwrap_or(start);
            out.push((
                Block::Footnotes(
                    footnotes
                        .into_iter()
                        .map(|(footnote, _)| footnote)
                        .collect(),
                ),
                start..end,
            ));
        }
        out
    }

    /// Link definitions, and footnote numbers in order of first reference.
    fn index(&mut self, node: &Node) {
        match node {
            Node::Definition(definition) => {
                self.definitions
                    .entry(definition.identifier.clone())
                    .or_insert_with(|| definition.url.clone());
            }
            Node::FootnoteReference(reference) => {
                let next = self.footnotes.len() + 1;
                self.footnotes
                    .entry(reference.identifier.clone())
                    .or_insert(next);
            }
            _ => {}
        }
        for child in node.children().into_iter().flatten() {
            self.index(child);
        }
    }

    fn blocks(&mut self, nodes: &[Node]) -> Vec<Block> {
        let mut out = Vec::new();
        for node in nodes {
            self.block(node, &mut out);
        }
        out.into_iter().map(|(block, _)| block).collect()
    }

    fn block(&mut self, node: &Node, out: &mut Vec<(Block, Range<usize>)>) {
        let range = lines(node);
        let block = match node {
            Node::Paragraph(paragraph) => {
                let pieces = self.pieces(&paragraph.children);
                return split(pieces, range, out, Block::Paragraph);
            }
            Node::Heading(heading) => {
                let pieces = self.pieces(&heading.children);
                let level = heading.depth;
                return split(pieces, range, out, |content| Block::Heading {
                    level,
                    content,
                });
            }
            Node::ThematicBreak(_) => Block::Rule,
            Node::Blockquote(quote) => {
                let blocks = self.blocks(&quote.children);
                alert(blocks)
            }
            Node::List(list) => Block::List {
                ordered: list.ordered,
                start: list.start.unwrap_or(1),
                items: list
                    .children
                    .iter()
                    .map(|item| match item {
                        Node::ListItem(item) => ListItem {
                            checked: item.checked,
                            blocks: self.blocks(&item.children),
                        },
                        other => ListItem {
                            checked: None,
                            blocks: self.blocks(std::slice::from_ref(other)),
                        },
                    })
                    .collect(),
            },
            Node::Code(code) => {
                let lang = code.lang.clone().filter(|lang| !lang.is_empty());
                if lang.as_deref() == Some("mermaid") {
                    Block::Diagram(diagram::render(&code.value, self.cx.options.dark))
                } else {
                    Block::Code {
                        spans: highlight::highlight(
                            &code.value,
                            lang.as_deref().unwrap_or(""),
                            self.cx.options.dark,
                        ),
                        lang,
                        text: code.value.clone(),
                    }
                }
            }
            // Raw HTML blocks are shown as text, except the atom tags converted notes use, which
            // stand alone on a line (`<Clip src="..." />`) and so parse as an HTML block.
            Node::Html(html) => {
                let mut nodes = Vec::new();
                let mut cursor = 0;
                for tag in ANY_TAG.find_iter(&html.value) {
                    if tag.start() > cursor {
                        nodes.push(Node::Text(Text {
                            value: html.value[cursor..tag.start()].to_owned(),
                            position: None,
                        }));
                    }
                    nodes.push(Node::Html(Html {
                        value: tag.as_str().to_owned(),
                        position: None,
                    }));
                    cursor = tag.end();
                }
                if cursor < html.value.len() {
                    nodes.push(Node::Text(Text {
                        value: html.value[cursor..].to_owned(),
                        position: None,
                    }));
                }
                let pieces = self.pieces(&nodes);
                return split(pieces, range, out, Block::Paragraph);
            }
            Node::Table(table) => {
                let mut rows = table.children.iter().map(|row| {
                    row.children()
                        .into_iter()
                        .flatten()
                        .map(|cell| {
                            let pieces = self.pieces(cell.children().map_or(&[], Vec::as_slice));
                            pieces
                                .into_iter()
                                .filter_map(|piece| match piece {
                                    Piece::Inline(inline) => Some(inline),
                                    Piece::Block(..) | Piece::Hidden(_) => None,
                                })
                                .collect()
                        })
                        .collect::<Vec<_>>()
                });
                let header = rows.next().unwrap_or_default();
                let rows = rows.collect();
                Block::Table {
                    align: table
                        .align
                        .iter()
                        .map(|align| match align {
                            AlignKind::Left => Align::Left,
                            AlignKind::Center => Align::Center,
                            AlignKind::Right => Align::Right,
                            AlignKind::None => Align::None,
                        })
                        .collect(),
                    header,
                    rows,
                }
            }
            Node::FootnoteDefinition(definition) => {
                let blocks = self.blocks(&definition.children);
                self.footnote_blocks
                    .push((definition.identifier.clone(), blocks, range));
                return;
            }
            _ => return,
        };
        out.push((block, range));
    }

    fn pieces(&mut self, nodes: &[Node]) -> Vec<Piece> {
        let mut out = Vec::new();
        self.inlines(nodes, Style::default(), None, &mut out);
        out
    }

    fn inlines(&mut self, nodes: &[Node], style: Style, link: Option<&str>, out: &mut Vec<Piece>) {
        // Allowlisted HTML tags are siblings of the content they wrap, so they restyle what
        // follows them at this level.
        let mut style = style;
        let marks = highlight_marks(nodes);
        let mut index = 0;
        while index < nodes.len() {
            let node = &nodes[index];
            index += 1;
            match node {
                Node::Text(node) => {
                    let mut start = 0;
                    for &(_, at, open) in marks.iter().filter(|(n, ..)| *n == index - 1) {
                        self.text(&node.value[start..at], style, link, out);
                        style.highlight = open;
                        start = at + 2;
                    }
                    self.text(&node.value[start..], style, link, out);
                }
                Node::Emphasis(node) => {
                    self.inlines(
                        &node.children,
                        Style {
                            italic: true,
                            ..style
                        },
                        link,
                        out,
                    );
                }
                Node::Strong(node) => {
                    self.inlines(
                        &node.children,
                        Style {
                            bold: true,
                            ..style
                        },
                        link,
                        out,
                    );
                }
                Node::Delete(node) => {
                    self.inlines(
                        &node.children,
                        Style {
                            strike: true,
                            ..style
                        },
                        link,
                        out,
                    );
                }
                Node::InlineCode(node) => {
                    push_text(
                        out,
                        &node.value,
                        Style {
                            code: true,
                            ..style
                        },
                        link,
                    );
                }
                Node::Break(_) => out.push(Piece::Inline(Inline::Break)),
                // Converted notes link file attachments by id; they show as file chips.
                Node::Link(node) if attachment_id(&node.url).is_some() => {
                    out.push(Piece::Inline(Inline::Tag {
                        name: "attachment".into(),
                        attrs: vec![
                            (
                                "id".into(),
                                attachment_id(&node.url).unwrap_or_default().into(),
                            ),
                            ("url".into(), node.url.clone()),
                        ],
                        label: node.children.iter().map(plain).collect(),
                    }));
                }
                Node::Link(node) => self.inlines(&node.children, style, Some(&node.url), out),
                Node::LinkReference(node) => {
                    let url = self.definitions.get(&node.identifier).cloned();
                    self.inlines(&node.children, style, url.as_deref().or(link), out);
                }
                Node::Image(node) => {
                    let (title, width) = image_title(node.title.as_deref());
                    out.push(Piece::Inline(Inline::Image {
                        url: node.url.clone(),
                        alt: node.alt.clone(),
                        title,
                        width,
                    }));
                }
                Node::ImageReference(node) => {
                    let url = self
                        .definitions
                        .get(&node.identifier)
                        .cloned()
                        .unwrap_or_default();
                    out.push(Piece::Inline(Inline::Image {
                        url,
                        alt: node.alt.clone(),
                        title: None,
                        width: None,
                    }));
                }
                Node::FootnoteReference(node) => out.push(Piece::Inline(Inline::FootnoteRef {
                    number: self.footnotes.get(&node.identifier).copied().unwrap_or(0),
                    label: node.identifier.clone(),
                })),
                Node::Html(node) if TAG.is_match(node.value.trim()) => {
                    let tag = TAG.captures(node.value.trim()).expect("matched above");
                    let name = tag[2].to_ascii_lowercase();
                    // A stray closing tag shows nothing.
                    if !tag[1].is_empty() {
                        continue;
                    }
                    let mut label = String::new();
                    // Content up to the matching closing tag is the label (a session's title).
                    if tag[4].is_empty()
                        && let Some(end) = nodes[index..].iter().position(|node| {
                            matches!(node, Node::Html(html) if TAG.captures(html.value.trim())
                                .is_some_and(|close| !close[1].is_empty() && close[2].eq_ignore_ascii_case(&name)))
                        })
                    {
                        label = nodes[index..index + end].iter().map(plain).collect();
                        index += end + 1;
                    }
                    // A task tag only links a checkbox to its task; the checkbox is already shown.
                    if name != "task" {
                        out.push(Piece::Inline(Inline::Tag {
                            attrs: attributes(&tag[3]),
                            name,
                            label: label.trim().to_owned(),
                        }));
                    }
                }
                Node::Html(node) => match ALLOWED_HTML.captures(node.value.trim()) {
                    Some(tag) => {
                        let on = tag[1].is_empty();
                        match tag[2].to_ascii_lowercase().as_str() {
                            "br" => out.push(Piece::Inline(Inline::Break)),
                            "kbd" => style.kbd = on,
                            "sub" => style.sub = on,
                            "sup" => style.sup = on,
                            "mark" => style.highlight = on,
                            "u" | "ins" => style.underline = on,
                            "s" | "del" => style.strike = on,
                            "small" => style.small = on,
                            _ => {}
                        }
                    }
                    None => push_text(out, &node.value, style, link),
                },
                other => {
                    if let Some(children) = other.children() {
                        self.inlines(children, style, link, out);
                    }
                }
            }
        }
    }

    /// Text with placeholders swapped back for the math and references they stand for.
    fn text(&mut self, value: &str, style: Style, link: Option<&str>, out: &mut Vec<Piece>) {
        let value = value
            .replace(&format!("\n{CONT}"), "")
            .replace([CONT, FLANK], "");
        let mut rest = value.as_str();
        while let Some(open) = rest.find(OPEN) {
            push_text(out, &rest[..open], style, link);
            let after = &rest[open + OPEN.len_utf8()..];
            let Some(close) = after.find(CLOSE) else {
                rest = after;
                break;
            };
            if let Ok(index) = after[..close].parse::<usize>() {
                self.item(index, out);
            }
            rest = &after[close + CLOSE.len_utf8()..];
        }
        push_text(out, rest, style, link);
    }

    fn item(&mut self, index: usize, out: &mut Vec<Piece>) {
        let Some(item) = self.cx.items.get(index) else {
            return;
        };
        let piece = match &item.kind {
            ItemKind::Inline { display } => Piece::Inline(Inline::Math {
                math: self.math(index, *display),
                display: *display,
            }),
            ItemKind::Ref { eqref, label } => {
                let number = self.cx.numbering.labels.get(label);
                Piece::Inline(Inline::EqRef {
                    label: label.clone(),
                    text: ref_text(*eqref, number.map(String::as_str)),
                    found: number.is_some(),
                })
            }
            // A block that held only definitions renders nothing.
            ItemKind::Block { .. } if self.cx.tex[index].trim().is_empty() => {
                Piece::Hidden(item.lines.clone())
            }
            ItemKind::Block { .. } => Piece::Block(
                Block::Math {
                    math: self.math(index, true),
                    labels: self.cx.labels[index].clone(),
                },
                item.lines.clone(),
            ),
            ItemKind::Defs => Piece::Hidden(item.lines.clone()),
        };
        out.push(piece);
    }

    fn math(&mut self, index: usize, display: bool) -> Math {
        let tex = resolve_refs(&self.cx.tex[index], &self.cx.numbering.labels);
        let result = math::render(
            &tex,
            display,
            self.cx.macros,
            &self.cx.signature,
            self.cx.options.foreground,
        );
        self.equations += 1;
        if result.is_err() {
            self.errors += 1;
        }
        Math {
            result,
            tex: self.cx.items[index].tex.clone(),
        }
    }
}

fn text(text: String, style: Style, link: Option<String>) -> Inline {
    Inline::Text { text, style, link }
}

/// Plain text of a node, without the pre-pass's invisible markers.
fn plain(node: &Node) -> String {
    node.to_string().replace([CONT, FLANK], "")
}

/// The id in an `attachment://<id>` or `shared-attachment://<id>` URL.
pub fn attachment_id(url: &str) -> Option<&str> {
    url.strip_prefix("attachment://")
        .or_else(|| url.strip_prefix("shared-attachment://"))
        .filter(|id| !id.is_empty())
}

/// Tag attributes with any `data-` prefix dropped and entities decoded.
fn attributes(source: &str) -> Vec<(String, String)> {
    ATTR.captures_iter(source)
        .map(|m| {
            let name = m[1].to_ascii_lowercase();
            let name = name.strip_prefix("data-").unwrap_or(&name).to_owned();
            let value = m
                .get(2)
                .or(m.get(3))
                .or(m.get(4))
                .map_or("", |v| v.as_str());
            let value = value
                .replace("&quot;", "\"")
                .replace("&#39;", "'")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&");
            (name, value)
        })
        .collect()
}

/// The editor stores an image's width in its title: `char-editor-width=60|Caption`.
fn image_title(title: Option<&str>) -> (Option<String>, Option<u16>) {
    let Some(title) = title else {
        return (None, None);
    };
    if let Some(rest) = title.strip_prefix("char-editor-width=") {
        let (width, title) = rest.split_once('|').unwrap_or((rest, ""));
        let width = width.trim().trim_end_matches('%').parse::<f32>().ok();
        let title = Some(title.to_owned()).filter(|title| !title.is_empty());
        return (
            title,
            width.map(|width| width.round().clamp(1.0, 100.0) as u16),
        );
    }
    (
        Some(title.to_owned()).filter(|title| !title.is_empty()),
        None,
    )
}

/// `==text==` highlight delimiters among sibling text nodes, as (node index, byte offset, opens).
/// Like markdown-it-mark: exactly two `=`, an opener followed and a closer preceded by
/// non-whitespace, paired left to right.
fn highlight_marks(nodes: &[Node]) -> Vec<(usize, usize, bool)> {
    let mut marks = Vec::new();
    let mut opener = None;
    for (index, node) in nodes.iter().enumerate() {
        let Node::Text(text) = node else {
            continue;
        };
        let value = text.value.as_str();
        let mut at = 0;
        while let Some(found) = value[at..].find("==") {
            let start = at + found;
            let end = start + value[start..].bytes().take_while(|b| *b == b'=').count();
            at = end;
            if end - start != 2 {
                continue;
            }
            let after = value[end..].chars().next();
            let before = value[..start].chars().next_back();
            let can_open = after.is_some_and(|c| !c.is_whitespace())
                || (after.is_none() && index + 1 < nodes.len());
            let can_close = before.is_none_or(|c| !c.is_whitespace());
            match opener {
                Some(open) if can_close => {
                    marks.push(open);
                    marks.push((index, start, false));
                    opener = None;
                }
                _ if can_open => opener = Some((index, start, true)),
                _ => {}
            }
        }
    }
    marks
}

/// Appends text, merging it into the previous run when that run looks the same.
fn push_text(out: &mut Vec<Piece>, value: &str, style: Style, link: Option<&str>) {
    if value.is_empty() {
        return;
    }
    if let Some(Piece::Inline(Inline::Text {
        text,
        style: last_style,
        link: last_link,
    })) = out.last_mut()
        && *last_style == style
        && last_link.as_deref() == link
    {
        text.push_str(value);
        return;
    }
    out.push(Piece::Inline(self::text(
        value.to_owned(),
        style,
        link.map(str::to_owned),
    )));
}

/// Emits the inline runs of a paragraph or heading, split around the display constructs found in
/// it: the reference's block rule lets those interrupt a paragraph, so the text before and after
/// each one is its own block.
fn split(
    pieces: Vec<Piece>,
    range: Range<usize>,
    out: &mut Vec<(Block, Range<usize>)>,
    make: impl Fn(Vec<Inline>) -> Block,
) {
    let mut current = Vec::new();
    let mut start = range.start;
    let flush = |current: &mut Vec<Inline>,
                 lines: Range<usize>,
                 out: &mut Vec<(Block, Range<usize>)>| {
        trim(current);
        if current.is_empty() {
            return;
        }
        let content = std::mem::take(current);
        // A paragraph that is only images shows them as images.
        let images: Option<Vec<Block>> = content
            .iter()
            .filter(|inline| !matches!(inline, Inline::Text { text, .. } if text.trim().is_empty()))
            .map(|inline| match inline {
                Inline::Image {
                    url,
                    alt,
                    title,
                    width,
                } => Some(Block::Image {
                    url: url.clone(),
                    alt: alt.clone(),
                    title: title.clone(),
                    width: *width,
                }),
                _ => None,
            })
            .collect();
        match images {
            Some(images) if !images.is_empty() => {
                out.extend(images.into_iter().map(|image| (image, lines.clone())));
            }
            _ => out.push((make(content), lines)),
        }
    };
    for piece in pieces {
        match piece {
            Piece::Inline(inline) => current.push(inline),
            Piece::Block(block, lines) => {
                flush(&mut current, start..lines.start.max(start + 1), out);
                out.push((block, lines.clone()));
                start = lines.end;
            }
            Piece::Hidden(lines) => {
                flush(&mut current, start..lines.start.max(start + 1), out);
                start = lines.end;
            }
        }
    }
    flush(&mut current, start..range.end.max(start + 1), out);
}

/// Drops the line breaks and spaces left at the edges of a paragraph split around a display block.
fn trim(content: &mut Vec<Inline>) {
    while let Some(first) = content.first_mut() {
        match first {
            Inline::Break => {
                content.remove(0);
            }
            Inline::Text { text, .. } => {
                let trimmed = text.trim_start();
                if trimmed.is_empty() {
                    content.remove(0);
                } else {
                    *text = trimmed.to_owned();
                    break;
                }
            }
            _ => break,
        }
    }
    while let Some(last) = content.last_mut() {
        match last {
            Inline::Break => {
                content.pop();
            }
            Inline::Text { text, .. } => {
                let trimmed = text.trim_end();
                if trimmed.is_empty() {
                    content.pop();
                } else {
                    text.truncate(trimmed.len());
                    break;
                }
            }
            _ => break,
        }
    }
}

/// A blockquote whose first paragraph starts with `[!NOTE]` (or TIP, IMPORTANT, WARNING, CAUTION)
/// becomes an alert; the rest of that first line is its title.
fn alert(mut blocks: Vec<Block>) -> Block {
    let Some(Block::Paragraph(content)) = blocks.first_mut() else {
        return Block::Quote(blocks);
    };
    // The marker may span several plain runs; match against them joined.
    let plain: String = content
        .iter()
        .map_while(|inline| match inline {
            Inline::Text {
                text,
                style,
                link: None,
            } if *style == Style::default() => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let Some(m) = ALERT.captures(&plain) else {
        return Block::Quote(blocks);
    };
    let kind = match m[1].to_ascii_uppercase().as_str() {
        "TIP" => AlertKind::Tip,
        "IMPORTANT" => AlertKind::Important,
        "WARNING" => AlertKind::Warning,
        "CAUTION" => AlertKind::Caution,
        _ => AlertKind::Note,
    };
    let title = match m[2].trim() {
        "" => {
            let name = m[1].to_ascii_lowercase();
            let mut chars = name.chars();
            chars
                .next()
                .map(|first: char| first.to_ascii_uppercase().to_string() + chars.as_str())
                .unwrap_or_default()
        }
        title => title.to_owned(),
    };
    // Remove the marker line from the leading runs.
    let mut remove = m[0].len();
    while remove > 0 {
        let Some(Inline::Text { text, .. }) = content.first_mut() else {
            break;
        };
        if text.len() <= remove {
            remove -= text.len();
            content.remove(0);
        } else {
            text.replace_range(..remove, "");
            remove = 0;
        }
    }
    trim(content);
    if content.is_empty() {
        blocks.remove(0);
    }
    Block::Alert {
        kind,
        title,
        blocks,
    }
}
