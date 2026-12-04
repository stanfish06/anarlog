use std::cmp::Reverse;

use markdown::mdast::{self, Node};
use serde_json::Value;

use crate::tags;

pub fn tiptap_json_to_mdast(json: &Value) -> Node {
    Node::Root(mdast::Root {
        children: convert_blocks(json),
        position: None,
    })
}

/// Mark order of the note schema; ProseMirror keeps a node's marks sorted by it.
pub(crate) const MARK_RANK: &[&str] = &[
    "bold",
    "italic",
    "underline",
    "strike",
    "code",
    "link",
    "highlight",
];

pub(crate) fn mark_rank(mark: &Value) -> usize {
    let typ = mark.get("type").and_then(Value::as_str).unwrap_or("");
    MARK_RANK
        .iter()
        .position(|t| *t == typ)
        .unwrap_or(MARK_RANK.len())
}

fn node_type(node: &Value) -> &str {
    node.get("type").and_then(Value::as_str).unwrap_or("")
}

fn content(node: &Value) -> &[Value] {
    node.get("content")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn attr<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    node.get("attrs")
        .and_then(|a| a.get(key))
        .filter(|v| !v.is_null())
}

fn attr_str<'a>(node: &'a Value, key: &str) -> Option<&'a str> {
    attr(node, key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

fn html(value: impl Into<String>) -> Node {
    Node::Html(mdast::Html {
        value: value.into(),
        position: None,
    })
}

fn text(value: impl Into<String>) -> Node {
    Node::Text(mdast::Text {
        value: value.into(),
        position: None,
    })
}

fn paragraph(children: Vec<Node>) -> Node {
    Node::Paragraph(mdast::Paragraph {
        children,
        position: None,
    })
}

fn convert_blocks(parent: &Value) -> Vec<Node> {
    content(parent).iter().flat_map(convert_block).collect()
}

fn convert_block(node: &Value) -> Vec<Node> {
    match node_type(node) {
        "paragraph" => vec![paragraph(phrasing(content(node)))],
        "heading" => vec![Node::Heading(mdast::Heading {
            depth: attr(node, "level")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .clamp(1, 6) as u8,
            children: phrasing(content(node)),
            position: None,
        })],
        "bulletList" | "orderedList" | "taskList" => vec![convert_list(node)],
        "codeBlock" => vec![convert_code_block(node)],
        "blockquote" => vec![Node::Blockquote(mdast::Blockquote {
            children: convert_blocks(node),
            position: None,
        })],
        "horizontalRule" => vec![Node::ThematicBreak(mdast::ThematicBreak { position: None })],
        "image" => vec![paragraph(vec![convert_image(node)])],
        "fileAttachment" => vec![paragraph(vec![convert_file_attachment(node)])],
        "table" => vec![convert_table(node)],
        "clip" => vec![html(format!(
            r#"<Clip src="{}" />"#,
            tags::escape_attr(attr_str(node, "src").unwrap_or(""))
        ))],
        "session" => vec![convert_session(node)],
        // Inline content misplaced at block level keeps its text.
        "text" | "hardBreak" | "mention-@" | "appLink" | "attachment" => {
            vec![paragraph(phrasing(std::slice::from_ref(node)))]
        }
        // Unknown wrappers keep their content rather than dropping it.
        _ => convert_blocks(node),
    }
}

fn convert_list(node: &Value) -> Node {
    let ordered = node_type(node) == "orderedList";
    let start = attr(node, "start")
        .and_then(Value::as_u64)
        .map(|s| s as u32)
        .filter(|_| ordered);

    let children = content(node)
        .iter()
        .filter(|item| matches!(node_type(item), "listItem" | "taskItem"))
        .map(convert_list_item)
        .collect();

    Node::List(mdast::List {
        ordered,
        start,
        spread: false,
        children,
        position: None,
    })
}

fn convert_list_item(item: &Value) -> Node {
    let mut children = convert_blocks(item);
    let checked = (node_type(item) == "taskItem").then(|| {
        attr(item, "checked")
            .and_then(Value::as_bool)
            .unwrap_or_else(|| attr_str(item, "status") == Some("done"))
    });

    // GFM needs text after the checkbox, so an empty task also gets the tag.
    let empty = match children.first() {
        Some(Node::Paragraph(p)) => p.children.is_empty(),
        _ => true,
    };
    if checked.is_some()
        && (empty
            || ["status", "taskId", "taskItemId"]
                .iter()
                .any(|key| attr(item, key).is_some()))
        && let Some(open) = tags::open_tag("taskItem", item.get("attrs"))
        && let Some(close) = tags::close_tag("taskItem")
    {
        let tag = html(open + &close);
        match children.first_mut() {
            Some(Node::Paragraph(p)) => p.children.insert(0, tag),
            _ => children.insert(0, paragraph(vec![tag])),
        }
    }

    Node::ListItem(mdast::ListItem {
        checked,
        spread: false,
        children,
        position: None,
    })
}

fn convert_code_block(node: &Value) -> Node {
    let value: String = content(node)
        .iter()
        .filter_map(|n| n.get("text").and_then(Value::as_str))
        .collect();

    // The language attr holds the whole fence info string; Markdown splits off the meta.
    let info = attr_str(node, "language").unwrap_or("").trim();
    let (lang, meta) = match info.split_once(char::is_whitespace) {
        Some((lang, meta)) => (lang, Some(meta.trim_start().to_string())),
        None => (info, None),
    };

    // TipTap has no math node; display math lives in a `math` code block.
    if lang == "math" && meta.is_none() {
        return Node::Math(mdast::Math {
            value,
            meta: None,
            position: None,
        });
    }

    Node::Code(mdast::Code {
        value,
        lang: (!lang.is_empty()).then(|| lang.to_string()),
        meta,
        position: None,
    })
}

/// Catalogued attachments are addressed as `attachment://<id>`, as in the web editor.
fn attachment_url(node: &Value) -> String {
    if let Some(id) = attr_str(node, "attachmentId") {
        format!("attachment://{id}")
    } else if let Some(id) = attr_str(node, "sharedAttachmentId") {
        format!("shared-attachment://{id}")
    } else {
        attr_str(node, "src").unwrap_or("").to_string()
    }
}

fn convert_image(node: &Value) -> Node {
    let title = attr_str(node, "title");
    // The web editor stores the width in the title as `char-editor-width=NN|title`.
    let title = match attr(node, "editorWidth").and_then(Value::as_f64) {
        Some(width) => Some(match title {
            Some(title) => format!("char-editor-width={}|{title}", width.round() as i64),
            None => format!("char-editor-width={}", width.round() as i64),
        }),
        None => title.map(str::to_string),
    };

    Node::Image(mdast::Image {
        url: attachment_url(node),
        alt: attr_str(node, "alt").unwrap_or("").to_string(),
        title,
        position: None,
    })
}

fn convert_file_attachment(node: &Value) -> Node {
    let name = attr_str(node, "name").unwrap_or("");
    Node::Link(mdast::Link {
        url: attachment_url(node),
        title: None,
        children: if name.is_empty() {
            vec![]
        } else {
            vec![text(name)]
        },
        position: None,
    })
}

fn convert_session(node: &Value) -> Node {
    let mut children = vec![];
    if let Some(open) = tags::open_tag("session", node.get("attrs")) {
        children.push(html(open));
    }
    for block in content(node) {
        children.extend(phrasing(content(block)));
    }
    if let Some(close) = tags::close_tag("session") {
        children.push(html(close));
    }
    paragraph(children)
}

fn convert_table(node: &Value) -> Node {
    let children = content(node)
        .iter()
        .filter(|row| node_type(row) == "tableRow")
        .map(|row| {
            Node::TableRow(mdast::TableRow {
                children: content(row)
                    .iter()
                    .map(|cell| {
                        Node::TableCell(mdast::TableCell {
                            children: cell_phrasing(cell),
                            position: None,
                        })
                    })
                    .collect(),
                position: None,
            })
        })
        .collect();

    Node::Table(mdast::Table {
        align: vec![],
        children,
        position: None,
    })
}

/// A GFM cell is one line, so its paragraphs join with `<br><br>` and hard breaks become
/// `<br>`, the web editor's convention. Other blocks keep only their text.
fn cell_phrasing(cell: &Value) -> Vec<Node> {
    fn collect(node: &Value, lines: &mut Vec<Vec<Node>>) {
        match node_type(node) {
            "paragraph" | "heading" => lines.push(phrasing(content(node))),
            "codeBlock" => {
                let code: String = content(node)
                    .iter()
                    .filter_map(|n| n.get("text").and_then(Value::as_str))
                    .collect();
                lines.push(vec![Node::InlineCode(mdast::InlineCode {
                    value: code,
                    position: None,
                })]);
            }
            "image" => lines.push(vec![convert_image(node)]),
            "fileAttachment" => lines.push(vec![convert_file_attachment(node)]),
            _ => content(node).iter().for_each(|child| collect(child, lines)),
        }
    }

    let mut lines = vec![];
    content(cell)
        .iter()
        .for_each(|block| collect(block, &mut lines));

    let mut out = vec![];
    for (index, mut line) in lines.into_iter().enumerate() {
        if index > 0 {
            out.push(html("<br><br>"));
        }
        breaks_to_br(&mut line);
        out.extend(line);
    }
    out
}

fn breaks_to_br(nodes: &mut [Node]) {
    for node in nodes {
        if matches!(node, Node::Break(_)) {
            *node = html("<br>");
        } else if let Some(children) = node.children_mut() {
            breaks_to_br(children);
        }
    }
}

/// Inline content with marks turned into nested Markdown spans. Text nodes that share a
/// mark are wrapped once, so `**a *b* c**` does not reopen bold around each piece.
fn phrasing(nodes: &[Value]) -> Vec<Node> {
    let items = nodes
        .iter()
        .filter_map(|node| {
            let marks = node
                .get("marks")
                .and_then(Value::as_array)
                .map(|marks| {
                    marks
                        .iter()
                        .filter(|m| {
                            let typ = m.get("type").and_then(Value::as_str).unwrap_or("");
                            typ != "code" && MARK_RANK.contains(&typ)
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some((convert_inline(node)?, marks))
        })
        .collect();
    group_marks(items)
}

fn convert_inline(node: &Value) -> Option<Node> {
    match node_type(node) {
        "text" => {
            let value = node.get("text")?.as_str()?;
            if value.is_empty() {
                return None;
            }
            let code = node
                .get("marks")
                .and_then(Value::as_array)
                .is_some_and(|marks| marks.iter().any(|m| m["type"] == "code"));
            Some(if code {
                Node::InlineCode(mdast::InlineCode {
                    value: value.to_string(),
                    position: None,
                })
            } else {
                text(value)
            })
        }
        "hardBreak" => Some(Node::Break(mdast::Break { position: None })),
        "image" => Some(convert_image(node)),
        typ => {
            if let Some(open) = tags::open_tag(typ, node.get("attrs"))
                && let Some(close) = tags::close_tag(typ)
            {
                return Some(html(open + &close));
            }
            // Unknown inline nodes keep their text.
            let value = plain_text(node);
            (!value.is_empty()).then(|| text(value))
        }
    }
}

fn plain_text(node: &Value) -> String {
    match node.get("text").and_then(Value::as_str) {
        Some(text) => text.to_string(),
        None => content(node).iter().map(plain_text).collect(),
    }
}

fn group_marks(items: Vec<(Node, Vec<&Value>)>) -> Vec<Node> {
    let mut out = vec![];
    let mut i = 0;
    while i < items.len() {
        if items[i].1.is_empty() {
            out.push(items[i].0.clone());
            i += 1;
            continue;
        }

        // Open the mark that spans the most following nodes; ties go to the outer mark.
        let (mark, end) = items[i]
            .1
            .iter()
            .map(|mark| {
                let end = (i..items.len())
                    .find(|&j| !items[j].1.contains(mark))
                    .unwrap_or(items.len());
                (*mark, end)
            })
            .max_by_key(|(mark, end)| (*end, Reverse(mark_rank(mark))))
            .expect("marks are not empty");

        let inner = items[i..end]
            .iter()
            .map(|(node, marks)| {
                let rest = marks.iter().copied().filter(|m| *m != mark).collect();
                (node.clone(), rest)
            })
            .collect();
        out.extend(wrap_mark(mark, group_marks(inner)));
        i = end;
    }
    out
}

fn wrap_mark(mark: &Value, children: Vec<Node>) -> Vec<Node> {
    match mark.get("type").and_then(Value::as_str).unwrap_or("") {
        "bold" => expel_whitespace(children, |children| {
            Node::Strong(mdast::Strong {
                children,
                position: None,
            })
        }),
        "italic" => expel_whitespace(children, |children| {
            Node::Emphasis(mdast::Emphasis {
                children,
                position: None,
            })
        }),
        "strike" => expel_whitespace(children, |children| {
            Node::Delete(mdast::Delete {
                children,
                position: None,
            })
        }),
        "link" => vec![Node::Link(mdast::Link {
            url: attr_str(mark, "href").unwrap_or("").to_string(),
            title: attr_str(mark, "title").map(str::to_string),
            children,
            position: None,
        })],
        // No mdast node exists for these; the web editor's syntax passes through as raw text.
        "underline" => [vec![html("<u>")], children, vec![html("</u>")]].concat(),
        "highlight" => [vec![html("==")], children, vec![html("==")]].concat(),
        _ => children,
    }
}

/// `** a**` is not emphasis in Markdown, so edge whitespace moves outside the delimiters.
fn expel_whitespace(mut children: Vec<Node>, wrap: impl FnOnce(Vec<Node>) -> Node) -> Vec<Node> {
    let mut leading = None;
    if let Some(Node::Text(t)) = children.first_mut() {
        let trimmed = t.value.trim_start().len();
        if trimmed < t.value.len() {
            leading = Some(t.value[..t.value.len() - trimmed].to_string());
            t.value = t.value[t.value.len() - trimmed..].to_string();
        }
    }
    let mut trailing = None;
    if let Some(Node::Text(t)) = children.last_mut() {
        let trimmed = t.value.trim_end().len();
        if trimmed < t.value.len() {
            trailing = Some(t.value[trimmed..].to_string());
            t.value.truncate(trimmed);
        }
    }
    children.retain(|c| !matches!(c, Node::Text(t) if t.value.is_empty()));

    let mut out = vec![];
    out.extend(leading.map(text));
    if !children.is_empty() {
        out.push(wrap(children));
    }
    out.extend(trailing.map(text));
    out
}
