use std::collections::{HashMap, HashSet};

use markdown::mdast::{self, Node};
use serde_json::{Map, Value, json};

use crate::tags;
use crate::to_ast::mark_rank;

/// GFM plus math, so `$a*b*c$` stays math text instead of turning into emphasis.
pub(crate) fn parse_options() -> markdown::ParseOptions {
    let mut options = markdown::ParseOptions::gfm();
    options.constructs.math_text = true;
    options.constructs.math_flow = true;
    options
}

/// Converts Markdown into TipTap JSON. Constructs without a TipTap node (inline math,
/// footnotes, raw html) are kept as text so no content is dropped.
pub fn md_to_tiptap_json(md: &str) -> Result<Value, String> {
    let root = markdown::to_mdast(md, &parse_options())
        .map_err(|e| format!("Failed to parse markdown: {}", e))?;

    let mut cx = Context {
        src: md,
        definitions: HashMap::new(),
        referenced: HashSet::new(),
    };
    cx.collect_references(&root);

    let Node::Root(root) = &root else {
        return Ok(json!({ "type": "doc", "content": [{ "type": "paragraph" }] }));
    };
    Ok(json!({ "type": "doc", "content": cx.root(root) }))
}

struct Context<'a> {
    src: &'a str,
    /// Link reference definitions by normalized identifier: (url, title).
    definitions: HashMap<String, (String, Option<String>)>,
    referenced: HashSet<String>,
}

/// A run of inline content before marks toggled by raw syntax (`<u>`, `==`) are resolved.
enum Piece {
    Text(String, Vec<Value>),
    Node(Value, Vec<Value>),
    /// `open: None` is a `==` delimiter that pairs with the next one.
    Toggle {
        mark: &'static str,
        open: Option<bool>,
        raw: String,
        marks: Vec<Value>,
    },
}

fn normalize_identifier(identifier: &str) -> String {
    identifier
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn paragraph(content: Vec<Value>) -> Value {
    if content.is_empty() {
        json!({ "type": "paragraph" })
    } else {
        json!({ "type": "paragraph", "content": content })
    }
}

/// Text lines joined by hard breaks.
fn text_paragraph(text: &str) -> Value {
    let mut content = vec![];
    for (index, line) in text.lines().enumerate() {
        if index > 0 {
            content.push(json!({ "type": "hardBreak" }));
        }
        if !line.is_empty() {
            content.push(json!({ "type": "text", "text": line }));
        }
    }
    paragraph(content)
}

fn is_html(node: &Node, pred: impl Fn(&str) -> bool) -> bool {
    matches!(node, Node::Html(h) if pred(&h.value))
}

fn is_br(html: &str) -> bool {
    let compact: String = html.chars().filter(|c| !c.is_whitespace()).collect();
    matches!(compact.to_ascii_lowercase().as_str(), "<br>" | "<br/>")
}

fn ensure_starts_with_paragraph(mut content: Vec<Value>) -> Vec<Value> {
    if content.first().and_then(|v| v.get("type")) != Some(&json!("paragraph")) {
        content.insert(0, json!({ "type": "paragraph" }));
    }
    content
}

/// Number of lines as the web editor's parser counts them: a final newline adds none.
fn count_lines(src: &str) -> usize {
    if src.is_empty() {
        return 0;
    }
    src.matches('\n').count() + usize::from(!src.ends_with('\n'))
}

impl Context<'_> {
    fn collect_references(&mut self, node: &Node) {
        match node {
            Node::Definition(d) => {
                self.definitions.insert(
                    normalize_identifier(&d.identifier),
                    (d.url.clone(), d.title.clone()),
                );
            }
            Node::LinkReference(r) => {
                self.referenced.insert(normalize_identifier(&r.identifier));
            }
            Node::ImageReference(r) => {
                self.referenced.insert(normalize_identifier(&r.identifier));
            }
            _ => {}
        }
        for child in node.children().into_iter().flatten() {
            self.collect_references(child);
        }
    }

    fn source(&self, node: &Node) -> Option<&str> {
        let position = node.position()?;
        self.src.get(position.start.offset..position.end.offset)
    }

    /// Top-level blocks. Blank lines beyond the one separating two blocks are empty
    /// paragraphs, matching the web editor's parser, so empty lines survive a round trip.
    fn root(&self, root: &mdast::Root) -> Vec<Value> {
        let mut out = vec![];
        let mut prev_end: Option<usize> = None;
        let empty = |out: &mut Vec<Value>, count: usize| {
            out.extend(std::iter::repeat_n(json!({ "type": "paragraph" }), count));
        };

        for child in &root.children {
            if let Some(position) = child.position() {
                let start = position.start.line;
                let blank = match prev_end {
                    None => start.saturating_sub(1),
                    Some(end) => start.saturating_sub(end + 2),
                };
                empty(&mut out, blank);
                // Lists end after their trailing blank lines; count only up to the last content.
                let content = self
                    .src
                    .get(position.start.offset..position.end.offset)
                    .unwrap_or("")
                    .trim_end();
                prev_end = Some(start + content.matches('\n').count());
            }
            out.extend(self.block(child));
        }

        let lines = count_lines(self.src);
        match prev_end {
            Some(end) => empty(&mut out, lines.saturating_sub(end)),
            None => empty(&mut out, lines + 1),
        }
        if out.is_empty() {
            out.push(json!({ "type": "paragraph" }));
        }
        out
    }

    fn blocks(&self, nodes: &[Node]) -> Vec<Value> {
        nodes.iter().flat_map(|n| self.block(n)).collect()
    }

    fn block(&self, node: &Node) -> Vec<Value> {
        match node {
            Node::Paragraph(p) => self.paragraph(&p.children),
            Node::Heading(h) => {
                let mut heading = json!({ "type": "heading", "attrs": { "level": h.depth } });
                let content = self.phrasing(&h.children);
                if !content.is_empty() {
                    heading["content"] = json!(content);
                }
                vec![heading]
            }
            Node::List(l) => vec![self.list(l)],
            Node::Code(c) => {
                let language = match (&c.lang, &c.meta) {
                    (Some(lang), Some(meta)) => Some(format!("{lang} {meta}")),
                    (Some(lang), None) => Some(lang.clone()),
                    _ => None,
                };
                vec![code_block(language.as_deref(), &c.value)]
            }
            Node::Math(m) => vec![code_block(Some("math"), &m.value)],
            Node::Blockquote(b) => {
                let mut content = self.blocks(&b.children);
                if content.is_empty() {
                    content.push(json!({ "type": "paragraph" }));
                }
                vec![json!({ "type": "blockquote", "content": content })]
            }
            Node::ThematicBreak(_) => vec![json!({ "type": "horizontalRule" })],
            Node::Html(h) => vec![match clip_src(&h.value) {
                Some(src) => json!({ "type": "clip", "attrs": { "src": src } }),
                None => text_paragraph(&h.value),
            }],
            Node::Table(t) => vec![self.table(t)],
            Node::FootnoteDefinition(f) => {
                let label = format!("[^{}]: ", f.label.as_deref().unwrap_or(&f.identifier));
                let mut content = self.blocks(&f.children);
                match content.first_mut() {
                    Some(first) if first["type"] == "paragraph" => {
                        let label = json!({ "type": "text", "text": label });
                        match first.get_mut("content").and_then(Value::as_array_mut) {
                            Some(inline) => inline.insert(0, label),
                            None => first["content"] = json!([label]),
                        }
                    }
                    _ => content.insert(0, text_paragraph(label.trim_end())),
                }
                content
            }
            // Referenced definitions live on in their links; the rest stay as text.
            Node::Definition(d)
                if self
                    .referenced
                    .contains(&normalize_identifier(&d.identifier)) =>
            {
                vec![]
            }
            Node::Image(_) | Node::Text(_) | Node::Emphasis(_) | Node::Strong(_) => {
                self.paragraph(std::slice::from_ref(node))
            }
            _ => match self.source(node) {
                Some(src) => vec![text_paragraph(src)],
                None => self.blocks(node.children().map(Vec::as_slice).unwrap_or(&[])),
            },
        }
    }

    fn list(&self, l: &mdast::List) -> Value {
        let task = l
            .children
            .iter()
            .any(|child| matches!(child, Node::ListItem(item) if item.checked.is_some()));

        let content: Vec<Value> = l
            .children
            .iter()
            .filter_map(|child| match child {
                Node::ListItem(item) if task => Some(self.task_item(item)),
                Node::ListItem(item) => Some(json!({
                    "type": "listItem",
                    "content": ensure_starts_with_paragraph(self.blocks(&item.children)),
                })),
                _ => None,
            })
            .collect();

        let typ = if task {
            "taskList"
        } else if l.ordered {
            "orderedList"
        } else {
            "bulletList"
        };
        let mut list = json!({ "type": typ, "content": content });
        if l.ordered
            && !task
            && let Some(start) = l.start
        {
            list["attrs"] = json!({ "start": start });
        }
        list
    }

    fn task_item(&self, item: &mdast::ListItem) -> Value {
        let mut attrs = Map::new();
        attrs.insert("checked".into(), json!(item.checked.unwrap_or(false)));

        // A leading `<task ...></task>` carries the task's identity and status.
        let mut content = match item.children.split_first() {
            Some((Node::Paragraph(p), rest)) => {
                let mut inline = p.children.as_slice();
                if let Some((Node::Html(open), after)) = inline.split_first()
                    && let Some(("taskItem", tag_attrs)) = tags::parse_open_tag(&open.value)
                {
                    attrs.extend(tag_attrs);
                    inline = match after.split_first() {
                        Some((close, rest))
                            if is_html(close, |h| tags::is_close_tag(h, "taskItem")) =>
                        {
                            rest
                        }
                        _ => after,
                    };
                }
                let mut content = self.paragraph(inline);
                content.extend(self.blocks(rest));
                content
            }
            _ => self.blocks(&item.children),
        };
        content = ensure_starts_with_paragraph(content);

        json!({ "type": "taskItem", "attrs": attrs, "content": content })
    }

    fn table(&self, t: &mdast::Table) -> Value {
        let rows: Vec<Value> = t
            .children
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                let Node::TableRow(row) = row else {
                    return None;
                };
                let cell_type = if index == 0 {
                    "tableHeader"
                } else {
                    "tableCell"
                };
                let cells: Vec<Value> = row
                    .children
                    .iter()
                    .map(|cell| {
                        let children = cell.children().map(Vec::as_slice).unwrap_or(&[]);
                        json!({ "type": cell_type, "content": self.cell_blocks(children) })
                    })
                    .collect();
                Some(json!({ "type": "tableRow", "content": cells }))
            })
            .collect();
        json!({ "type": "table", "content": rows })
    }

    /// Cells hold one line: `<br><br>` separates paragraphs (see `to_ast::cell_phrasing`).
    fn cell_blocks(&self, children: &[Node]) -> Vec<Value> {
        let mut blocks = vec![];
        let mut start = 0;
        let mut i = 0;
        while i < children.len() {
            if is_html(&children[i], is_br)
                && children.get(i + 1).is_some_and(|n| is_html(n, is_br))
            {
                blocks.extend(self.paragraph(&children[start..i]));
                i += 2;
                start = i;
            } else {
                i += 1;
            }
        }
        blocks.extend(self.paragraph(&children[start..]));
        blocks
    }

    /// A paragraph, or the block nodes Markdown writes as one: a session, a file
    /// attachment link, or standalone images (which are block nodes in TipTap).
    fn paragraph(&self, children: &[Node]) -> Vec<Value> {
        if let Some((Node::Html(open), rest)) = children.split_first()
            && let Some(("session", attrs)) = tags::parse_open_tag(&open.value)
        {
            let inner = match rest.split_last() {
                Some((close, inner)) if is_html(close, |h| tags::is_close_tag(h, "session")) => {
                    inner
                }
                _ => rest,
            };
            let mut session = json!({ "type": "session" });
            if !attrs.is_empty() {
                session["attrs"] = Value::Object(attrs);
            }
            let content = self.phrasing(inner);
            if !content.is_empty() {
                session["content"] = json!([paragraph(content)]);
            }
            return vec![session];
        }

        if let [Node::Link(link)] = children
            && let Some(attachment) = file_attachment(link)
        {
            return vec![attachment];
        }

        let mut blocks = vec![];
        let mut current = vec![];
        let flush = |current: &mut Vec<Value>, blocks: &mut Vec<Value>| {
            let blank = current.iter().all(|v: &Value| {
                v["type"] == "text" && v["text"].as_str().is_some_and(|t| t.trim().is_empty())
            });
            if !blank {
                blocks.push(paragraph(std::mem::take(current)));
            }
            current.clear();
        };
        let mut had_image = false;
        for mut value in self.phrasing(children) {
            if value["type"] == "image" {
                had_image = true;
                flush(&mut current, &mut blocks);
                if let Some(object) = value.as_object_mut() {
                    object.remove("marks");
                }
                blocks.push(value);
            } else {
                current.push(value);
            }
        }
        if had_image {
            flush(&mut current, &mut blocks);
        } else {
            blocks.push(paragraph(current));
        }
        blocks
    }

    fn phrasing(&self, nodes: &[Node]) -> Vec<Value> {
        let mut pieces = vec![];
        self.flatten(nodes, &mut vec![], &mut pieces);
        resolve_pieces(pieces)
    }

    fn flatten(&self, nodes: &[Node], marks: &mut Vec<Value>, out: &mut Vec<Piece>) {
        for node in nodes {
            match node {
                Node::Text(t) => {
                    for (index, segment) in self.split_highlight(t).into_iter().enumerate() {
                        if index > 0 {
                            out.push(Piece::Toggle {
                                mark: "highlight",
                                open: None,
                                raw: "==".into(),
                                marks: marks.clone(),
                            });
                        }
                        out.push(Piece::Text(segment, marks.clone()));
                    }
                }
                Node::Strong(s) => {
                    self.with_mark(json!({ "type": "bold" }), &s.children, marks, out)
                }
                Node::Emphasis(e) => {
                    self.with_mark(json!({ "type": "italic" }), &e.children, marks, out)
                }
                Node::Delete(d) => {
                    self.with_mark(json!({ "type": "strike" }), &d.children, marks, out)
                }
                Node::Link(l) => {
                    let mark = link_mark(&l.url, l.title.as_deref());
                    self.with_mark(mark, &l.children, marks, out);
                }
                Node::LinkReference(r) => {
                    match self.definitions.get(&normalize_identifier(&r.identifier)) {
                        Some((url, title)) => self.with_mark(
                            link_mark(url, title.as_deref()),
                            &r.children,
                            marks,
                            out,
                        ),
                        None => self.flatten(&r.children, marks, out),
                    }
                }
                Node::InlineCode(c) => {
                    let mut code_marks = marks.clone();
                    code_marks.push(json!({ "type": "code" }));
                    out.push(Piece::Text(c.value.clone(), code_marks));
                }
                Node::InlineMath(m) => {
                    let source = self
                        .source(node)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("${}$", m.value));
                    out.push(Piece::Text(source, marks.clone()));
                }
                Node::Break(_) => {
                    out.push(Piece::Node(json!({ "type": "hardBreak" }), marks.clone()))
                }
                Node::Image(img) => out.push(Piece::Node(
                    image(&img.url, &img.alt, img.title.as_deref()),
                    vec![],
                )),
                Node::ImageReference(r) => {
                    let (url, title) = self
                        .definitions
                        .get(&normalize_identifier(&r.identifier))
                        .cloned()
                        .unwrap_or_default();
                    out.push(Piece::Node(image(&url, &r.alt, title.as_deref()), vec![]));
                }
                Node::Html(h) => self.inline_html(&h.value, marks, out),
                Node::FootnoteReference(f) => out.push(Piece::Text(
                    format!("[^{}]", f.label.as_deref().unwrap_or(&f.identifier)),
                    marks.clone(),
                )),
                _ => match node.children() {
                    Some(children) => self.flatten(children, marks, out),
                    None => {
                        if let Some(source) = self.source(node) {
                            out.push(Piece::Text(source.to_string(), marks.clone()));
                        }
                    }
                },
            }
        }
    }

    fn with_mark(
        &self,
        mark: Value,
        children: &[Node],
        marks: &mut Vec<Value>,
        out: &mut Vec<Piece>,
    ) {
        marks.push(mark);
        self.flatten(children, marks, out);
        marks.pop();
    }

    fn inline_html(&self, html: &str, marks: &[Value], out: &mut Vec<Piece>) {
        let trimmed = html.trim();
        let toggle = |open: bool| Piece::Toggle {
            mark: "underline",
            open: Some(open),
            raw: html.to_string(),
            marks: marks.to_vec(),
        };
        if is_br(trimmed) {
            out.push(Piece::Node(json!({ "type": "hardBreak" }), marks.to_vec()));
        } else if trimmed.eq_ignore_ascii_case("<u>") {
            out.push(toggle(true));
        } else if trimmed.eq_ignore_ascii_case("</u>") {
            out.push(toggle(false));
        } else if let Some((typ @ ("mention-@" | "appLink" | "attachment"), attrs)) =
            tags::parse_open_tag(trimmed)
        {
            out.push(Piece::Node(
                json!({ "type": typ, "attrs": attrs }),
                marks.to_vec(),
            ));
        } else if let Some(Piece::Node(previous, _)) = out.last()
            && previous["type"]
                .as_str()
                .is_some_and(|typ| tags::is_close_tag(trimmed, typ))
        {
            // Closing tag of the atom just read.
        } else {
            out.push(Piece::Text(html.to_string(), marks.to_vec()));
        }
    }

    /// Splits text on `==` highlight delimiters. Escaped `\=` never delimits, which
    /// only the source shows, so source characters are aligned with the text value.
    fn split_highlight(&self, t: &mdast::Text) -> Vec<String> {
        if !t.value.contains("==") {
            return vec![t.value.clone()];
        }
        let source = t
            .position
            .as_ref()
            .and_then(|p| self.src.get(p.start.offset..p.end.offset))
            .unwrap_or("");
        let literal = escaped_chars(&t.value, source);

        let chars: Vec<char> = t.value.chars().collect();
        let mut segments = vec![String::new()];
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '=' && chars.get(i + 1) == Some(&'=') && !literal[i] && !literal[i + 1] {
                segments.push(String::new());
                i += 2;
            } else {
                segments.last_mut().expect("not empty").push(chars[i]);
                i += 1;
            }
        }
        segments
    }
}

/// For each character of `value`, whether the source wrote it escaped (`\=`) or as a
/// character reference. Skips container prefixes (`> `, indentation) between lines.
fn escaped_chars(value: &str, source: &str) -> Vec<bool> {
    let count = value.chars().count();
    let mut out = Vec::with_capacity(count);
    let mut src = source.chars().peekable();
    for vc in value.chars() {
        let mut found = None;
        while let Some(sc) = src.next() {
            if sc == '\\'
                && src
                    .peek()
                    .is_some_and(|n| *n == vc && n.is_ascii_punctuation())
            {
                src.next();
                found = Some(true);
                break;
            }
            if sc == vc {
                found = Some(false);
                break;
            }
            if sc == '&' {
                // Assume the reference decodes to this one character.
                for c in src.by_ref() {
                    if c == ';' {
                        break;
                    }
                }
                found = Some(true);
                break;
            }
        }
        match found {
            Some(escaped) => out.push(escaped),
            // Source and value disagree; treat every character as written.
            None => return vec![false; count],
        }
    }
    out
}

/// Pairs `<u>`/`</u>` and `==` toggles, keeps unpaired ones as text, and merges
/// neighbouring text with the same marks the way ProseMirror normalizes it.
fn resolve_pieces(mut pieces: Vec<Piece>) -> Vec<Value> {
    let mut paired = vec![false; pieces.len()];

    let delimiters: Vec<usize> = pieces
        .iter()
        .enumerate()
        .filter(|(_, p)| matches!(p, Piece::Toggle { open: None, .. }))
        .map(|(i, _)| i)
        .collect();
    let mut pending: Option<usize> = None;
    for &i in &delimiters {
        match pending {
            Some(open) if has_content(&pieces[open + 1..i]) => {
                paired[open] = true;
                paired[i] = true;
                if let Piece::Toggle { open: o, .. } = &mut pieces[open] {
                    *o = Some(true);
                }
                if let Piece::Toggle { open: o, .. } = &mut pieces[i] {
                    *o = Some(false);
                }
                pending = None;
            }
            _ => pending = Some(i),
        }
    }

    let mut stack = vec![];
    for i in 0..pieces.len() {
        if let Piece::Toggle {
            mark: "underline",
            open: Some(open),
            ..
        } = pieces[i]
        {
            if open {
                stack.push(i);
            } else if let Some(start) = stack.pop() {
                paired[start] = true;
                paired[i] = true;
            }
        }
    }

    let mut out: Vec<Value> = vec![];
    let mut active: Vec<&'static str> = vec![];
    for (i, piece) in pieces.into_iter().enumerate() {
        let (text, marks) = match piece {
            Piece::Toggle { mark, open, .. } if paired[i] => {
                if open == Some(true) {
                    active.push(mark);
                } else if let Some(pos) = active.iter().rposition(|m| *m == mark) {
                    active.remove(pos);
                }
                continue;
            }
            Piece::Toggle { raw, marks, .. } => (raw, marks),
            Piece::Text(text, marks) => (text, marks),
            Piece::Node(mut node, marks) => {
                let marks = final_marks(marks, &active);
                if !marks.is_empty() {
                    node["marks"] = json!(marks);
                }
                out.push(node);
                continue;
            }
        };
        if text.is_empty() {
            continue;
        }
        let marks = final_marks(marks, &active);
        if let Some(last) = out.last_mut()
            && last["type"] == "text"
            && last.get("marks").cloned().unwrap_or(json!([])) == json!(marks)
            && let Some(previous) = last["text"].as_str()
        {
            last["text"] = json!(format!("{previous}{text}"));
            continue;
        }
        let mut node = json!({ "type": "text", "text": text });
        if !marks.is_empty() {
            node["marks"] = json!(marks);
        }
        out.push(node);
    }
    out
}

fn has_content(pieces: &[Piece]) -> bool {
    pieces.iter().any(|p| match p {
        Piece::Text(text, _) => !text.is_empty(),
        _ => true,
    })
}

/// Marks in schema order, deduplicated. `code` excludes every other mark in TipTap.
fn final_marks(mut marks: Vec<Value>, active: &[&str]) -> Vec<Value> {
    marks.extend(active.iter().map(|m| json!({ "type": m })));
    if marks.iter().any(|m| m["type"] == "code") {
        return vec![json!({ "type": "code" })];
    }
    marks.sort_by_key(mark_rank);
    marks.dedup();
    marks
}

fn link_mark(url: &str, title: Option<&str>) -> Value {
    let mut attrs = json!({ "href": url });
    if let Some(title) = title {
        attrs["title"] = json!(title);
    }
    json!({ "type": "link", "attrs": attrs })
}

fn code_block(language: Option<&str>, value: &str) -> Value {
    let mut block = json!({ "type": "codeBlock" });
    if let Some(language) = language {
        block["attrs"] = json!({ "language": language });
    }
    if !value.is_empty() {
        block["content"] = json!([{ "type": "text", "text": value }]);
    }
    block
}

/// Splits `attachment://` (and `shared-attachment://`) image sources back into ids and
/// the web editor's `char-editor-width=NN|title` title into width and title.
fn image(url: &str, alt: &str, title: Option<&str>) -> Value {
    let mut attrs = Map::new();
    if let Some(id) = url.strip_prefix("attachment://") {
        attrs.insert("attachmentId".into(), json!(id));
    } else if let Some(id) = url.strip_prefix("shared-attachment://") {
        attrs.insert("sharedAttachmentId".into(), json!(id));
    } else {
        attrs.insert("src".into(), json!(url));
    }
    if !alt.is_empty() {
        attrs.insert("alt".into(), json!(alt));
    }
    let mut title = title;
    if let Some(rest) = title.and_then(|t| t.strip_prefix("char-editor-width=")) {
        let (width, rest) = rest
            .split_once('|')
            .map_or((rest, None), |(w, r)| (w, Some(r)));
        if (1..=3).contains(&width.len())
            && let Ok(width) = width.parse::<u64>()
        {
            attrs.insert("editorWidth".into(), json!(width));
            title = rest.filter(|r| !r.is_empty());
        }
    }
    if let Some(title) = title {
        attrs.insert("title".into(), json!(title));
    }
    json!({ "type": "image", "attrs": attrs })
}

/// A paragraph that is only a plain link to an attachment, as the web editor writes it.
fn file_attachment(link: &mdast::Link) -> Option<Value> {
    let mut name = String::new();
    for child in &link.children {
        let Node::Text(t) = child else {
            return None;
        };
        name.push_str(&t.value);
    }
    let mut attrs = Map::new();
    if let Some(id) = link.url.strip_prefix("attachment://") {
        attrs.insert("attachmentId".into(), json!(id));
    } else if let Some(id) = link.url.strip_prefix("shared-attachment://") {
        attrs.insert("sharedAttachmentId".into(), json!(id));
    } else if link.url.starts_with("asset://localhost/") {
        attrs.insert("src".into(), json!(link.url));
    } else {
        return None;
    }
    if !name.is_empty() {
        attrs.insert("name".into(), json!(name));
    }
    Some(json!({ "type": "fileAttachment", "attrs": attrs }))
}

/// `<Clip src=".." />` (or a pasted `<iframe>`) on its own line, as the web editor reads it.
fn clip_src(html: &str) -> Option<String> {
    let trimmed = html.trim();
    let lower = trimmed.to_ascii_lowercase();
    let is_clip =
        lower.starts_with("<clip") && (lower.ends_with("/>") || lower.ends_with("</clip>"));
    let is_iframe = lower.starts_with("<iframe") && lower.ends_with("</iframe>");
    if trimmed.contains('\n') || !(is_clip || is_iframe) {
        return None;
    }
    let start = lower.find(" src=")? + " src=".len();
    let rest = &trimmed[start..];
    let quote = rest.chars().next().filter(|q| *q == '"' || *q == '\'')?;
    let end = rest[1..].find(quote)? + 1;
    Some(tags::unescape_attr(&rest[1..end]))
}
