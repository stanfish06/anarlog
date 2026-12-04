//! Markdown source editing for notes. A note body is edited as Markdown text held as one
//! paragraph node per source line, so the rich model's caret, selection, IME, undo, find and
//! clipboard plumbing apply unchanged while marks, input rules and block structure stay unused.

use std::{
    ops::Range,
    sync::{Arc, Mutex},
};

use desktop_runtime::RuntimeHandle;
use gpui::{App, Global};
use serde_json::{Value, json};

use super::{
    document::{Document, EditResult, inline_text, utf8},
    model::{EditorModel, Selection},
    sequence::Measured,
};

/// Spaces one Tab adds or Shift+Tab removes at the start of each selected line (CodeMirror's
/// `indentWithTab` default unit).
const INDENT: &str = "  ";
const VIEW_MODE_SETTING: &str = "note_view_mode";

/// The stored body as Markdown text: Markdown as stored, ProseMirror JSON converted (nothing is
/// written until the user edits). `title` leads summaries as their first H1, as the rich editor
/// shows it.
pub(crate) fn stored_markdown(
    format: &str,
    body: &str,
    title: Option<&str>,
) -> Result<String, String> {
    let markdown = match format {
        "markdown" => body.to_owned(),
        "prosemirror_json" if body.trim().is_empty() => String::new(),
        "prosemirror_json" => {
            let value: Value = serde_json::from_str(body).map_err(|error| error.to_string())?;
            anlg_tiptap::tiptap_json_to_md(&value)?
                .trim_end_matches('\n')
                .to_owned()
        }
        format => {
            return Err(format!(
                "Unsupported stored format: {format}. Original bytes retained read-only."
            ));
        }
    };
    Ok(match title {
        Some(title) => with_title_line(&markdown, title),
        None => markdown,
    })
}

/// `ensureFirstLineTitle` for Markdown: the first line becomes `# title` unless it already is.
fn with_title_line(markdown: &str, title: &str) -> String {
    let title = title.trim();
    if title.is_empty() {
        return markdown.to_owned();
    }
    let (first, rest) = markdown.split_once('\n').unwrap_or((markdown, ""));
    let heading = first
        .strip_prefix("# ")
        .map(str::trim)
        .or_else(|| (first.trim() == "#").then_some(""));
    match heading {
        Some(existing) if existing == title => markdown.to_owned(),
        Some("") => format!("# {title}\n{rest}"),
        _ if first.trim() == title => format!("# {title}\n{rest}"),
        _ if markdown.trim().is_empty() => format!("# {title}"),
        _ => format!("# {title}\n\n{markdown}"),
    }
    .trim_end_matches('\n')
    .to_owned()
}

/// The editable document for `markdown`: one paragraph per line.
pub(crate) fn source_document(markdown: &str) -> EditResult<Document> {
    let normalized = markdown.replace("\r\n", "\n").replace('\r', "\n");
    let content: Vec<Value> = normalized
        .split('\n')
        .map(|line| {
            if line.is_empty() {
                json!({"type": "paragraph"})
            } else {
                json!({"type": "paragraph", "content": [{"type": "text", "text": line}]})
            }
        })
        .collect();
    Document::parse(
        json!({"type": "doc", "content": content})
            .to_string()
            .into(),
    )
}

/// Replaces `range` with typed or pasted text; line breaks become new lines (paragraphs), never
/// characters inside one.
pub(crate) fn insert_text(
    model: &mut EditorModel,
    range: Range<usize>,
    text: &str,
) -> EditResult<()> {
    if !text.contains(['\n', '\r']) {
        return model.replace(range, text);
    }
    let fragment = source_document(text)?;
    model.transaction(|model| {
        model.select(Selection {
            anchor: range.start,
            head: range.end,
        });
        model.insert_slice(fragment, true)
    })
}

/// The Markdown text of a source document.
pub(crate) fn source_text(document: &Document) -> String {
    let mut lines = Vec::with_capacity(document.root.children.len());
    document
        .root
        .children
        .visit(&mut |line| lines.push(inline_text(&line.children)));
    lines.join("\n")
}

/// The text a selection covers, lines joined by `\n` (the rich clipboard separates blocks by a
/// blank line, which would double every newline in source).
pub(crate) fn source_slice(document: &Document, range: Range<usize>) -> String {
    let mut lines = Vec::new();
    let mut start = 0;
    document.root.children.visit(&mut |line| {
        let units = line.units();
        let content = start + 1..start + units - 1;
        if range.start < start + units && range.end > start {
            let text = inline_text(&line.children);
            let from = range.start.clamp(content.start, content.end) - content.start;
            let to = range.end.clamp(content.start, content.end) - content.start;
            let (Ok(from), Ok(to)) = (utf8(&text, from), utf8(&text, to)) else {
                return;
            };
            lines.push(text[from..to.max(from)].to_owned());
        }
        start += units;
    });
    lines.join("\n")
}

/// Tab / Shift+Tab: indents or outdents every line the selection touches, as one undo step.
pub(crate) fn indent_lines(model: &mut EditorModel, outdent: bool) -> EditResult<()> {
    let selection = model.selection;
    let range = selection.range();
    // (content start, units added or removed) per touched line, in document order.
    let mut edits: Vec<(usize, isize)> = Vec::new();
    let mut start = 0;
    model.document.root.children.visit(&mut |line| {
        let units = line.units();
        let (first, last) = (start + 1, start + units - 1);
        // A selection ending at a line's first column leaves that line alone, as editors do.
        let touched = if range.is_empty() {
            (first..=last).contains(&range.start)
        } else {
            range.start <= last && range.end > first
        };
        if touched {
            let text = inline_text(&line.children);
            let delta = if outdent {
                -(text
                    .chars()
                    .take(INDENT.len())
                    .take_while(|c| *c == ' ')
                    .count() as isize)
            } else {
                INDENT.len() as isize
            };
            if delta != 0 {
                edits.push((first, delta));
            }
        }
        start += units;
    });
    if edits.is_empty() {
        return Ok(());
    }
    // Positions after an edit move with it; a caret inside removed indentation stops at the text.
    let map = |position: usize| {
        edits.iter().fold(position, |mapped, &(first, delta)| {
            if first > position {
                mapped
            } else if delta > 0 {
                mapped + delta as usize
            } else {
                mapped - (delta.unsigned_abs()).min(position - first)
            }
        })
    };
    let next = Selection {
        anchor: map(selection.anchor),
        head: map(selection.head),
    };
    model.transaction(|model| {
        // Back to front so earlier positions stay valid.
        for &(first, delta) in edits.iter().rev() {
            if delta > 0 {
                model.replace(first..first, INDENT)?;
            } else {
                model.replace(first..first + delta.unsigned_abs(), "")?;
            }
        }
        model.select(next);
        Ok(())
    })
}

/// Line-based 3-way merge of Markdown text: changes from both sides land when they touch
/// different lines; `None` when both sides change the same lines differently.
pub(crate) fn merge_lines(base: &str, local: &str, remote: &str) -> Option<String> {
    if local == remote || base == remote {
        return Some(local.to_owned());
    }
    if base == local {
        return Some(remote.to_owned());
    }
    let base: Vec<&str> = base.split('\n').collect();
    let local: Vec<&str> = local.split('\n').collect();
    let remote: Vec<&str> = remote.split('\n').collect();
    let ours = hunks(&base, &local);
    let theirs = hunks(&base, &remote);
    let (mut a, mut b, mut cursor) = (0, 0, 0);
    let mut merged: Vec<&str> = Vec::new();
    loop {
        let start = match (ours.get(a), theirs.get(b)) {
            (None, None) => break,
            (Some(x), None) => x.0.start,
            (None, Some(y)) => y.0.start,
            (Some(x), Some(y)) => x.0.start.min(y.0.start),
        };
        merged.extend_from_slice(&base[cursor..start]);
        // Grow the region while a hunk of either side starts inside it or right at its end.
        let (first_a, first_b) = (a, b);
        let mut end = start;
        loop {
            if let Some(x) = ours.get(a).filter(|x| x.0.start <= end) {
                end = end.max(x.0.end);
                a += 1;
            } else if let Some(y) = theirs.get(b).filter(|y| y.0.start <= end) {
                end = end.max(y.0.end);
                b += 1;
            } else {
                break;
            }
        }
        let mine = rewrite(&base, start..end, &ours[first_a..a], &local);
        let other = rewrite(&base, start..end, &theirs[first_b..b], &remote);
        if first_a != a && first_b != b && mine != other {
            return None;
        }
        merged.extend(if first_a != a { mine } else { other });
        cursor = end;
    }
    merged.extend_from_slice(&base[cursor..]);
    Some(merged.join("\n"))
}

/// `base[region]` with one side's `changes` (all inside `region`) applied.
fn rewrite<'a>(
    base: &[&'a str],
    region: Range<usize>,
    changes: &[(Range<usize>, Range<usize>)],
    lines: &[&'a str],
) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut at = region.start;
    for (old, new) in changes {
        out.extend_from_slice(&base[at..old.start]);
        out.extend_from_slice(&lines[new.clone()]);
        at = old.end;
    }
    out.extend_from_slice(&base[at..region.end]);
    out
}

/// Changed line ranges of `new` against `old`, as (old range, new range), adjacent edits joined.
fn hunks(old: &[&str], new: &[&str]) -> Vec<(Range<usize>, Range<usize>)> {
    let mut out: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for op in similar::capture_diff_slices(similar::Algorithm::Myers, old, new) {
        if matches!(op, similar::DiffOp::Equal { .. }) {
            continue;
        }
        let (old_range, new_range) = (op.old_range(), op.new_range());
        match out.last_mut() {
            Some(last) if last.0.end == old_range.start && last.1.end == new_range.start => {
                last.0.end = old_range.end;
                last.1.end = new_range.end;
            }
            _ => out.push((old_range, new_range)),
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Edit,
    Split,
    Preview,
}

impl ViewMode {
    pub const ALL: [Self; 3] = [Self::Edit, Self::Split, Self::Preview];

    fn key(self) -> &'static str {
        match self {
            Self::Edit => "edit",
            Self::Split => "split",
            Self::Preview => "preview",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Edit => "Edit",
            Self::Split => "Split",
            Self::Preview => "Preview",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.key() == value)
    }
}

/// The view mode every note editor shows, the editing mode Cmd+E returns to from Preview, and
/// whether the user chose a mode before the stored one loaded.
#[derive(Clone, Debug)]
pub struct ViewModes {
    pub mode: ViewMode,
    pub editing: ViewMode,
    chosen: bool,
    /// The latest choice, and a lock that keeps its writes in order so the last choice is the
    /// one stored.
    latest: Arc<Mutex<ViewMode>>,
    writing: Arc<futures::lock::Mutex<()>>,
}

impl Global for ViewModes {}

impl Default for ViewModes {
    fn default() -> Self {
        Self {
            mode: ViewMode::Split,
            editing: ViewMode::Split,
            chosen: false,
            latest: Arc::new(Mutex::new(ViewMode::Split)),
            writing: Arc::default(),
        }
    }
}

impl ViewModes {
    pub fn get(cx: &App) -> Self {
        cx.try_global::<Self>().cloned().unwrap_or_default()
    }

    /// Reads the stored mode once per app; a mode chosen meanwhile wins.
    pub fn load(runtime: &RuntimeHandle, cx: &mut App) {
        if cx.has_global::<Self>() {
            return;
        }
        cx.set_global(Self::default());
        let runtime = runtime.clone();
        cx.spawn(async move |cx| {
            let stored = match stored_view_mode(&runtime).await {
                Ok(stored) => stored,
                Err(error) => {
                    tracing::debug!(%error, "note view mode not loaded");
                    None
                }
            };
            if let Some(mode) = stored {
                cx.update(|cx| {
                    let mut modes = Self::get(cx);
                    if !modes.chosen {
                        modes.mode = mode;
                        if mode != ViewMode::Preview {
                            modes.editing = mode;
                        }
                        cx.set_global(modes);
                    }
                });
            }
        })
        .detach();
    }

    /// Shows `mode` in every note editor and remembers it in app settings.
    pub fn choose(mode: ViewMode, runtime: &RuntimeHandle, cx: &mut App) {
        let mut modes = Self::get(cx);
        modes.mode = mode;
        if mode != ViewMode::Preview {
            modes.editing = mode;
        }
        modes.chosen = true;
        if let Ok(mut latest) = modes.latest.lock() {
            *latest = mode;
        }
        let (latest, writing) = (modes.latest.clone(), modes.writing.clone());
        cx.set_global(modes);
        let runtime = runtime.clone();
        cx.background_executor()
            .spawn(async move {
                let _writing = writing.lock().await;
                let Ok(mode) = latest.lock().map(|latest| *latest) else {
                    return;
                };
                // A lost race with another settings writer only skips remembering this choice.
                if let Err(error) = store_view_mode(&runtime, mode).await {
                    tracing::debug!(%error, "note view mode not stored");
                }
            })
            .detach();
    }

    /// Cmd+E: Preview, or back to the last editing mode.
    pub fn toggled_preview(&self) -> ViewMode {
        if self.mode == ViewMode::Preview {
            self.editing
        } else {
            ViewMode::Preview
        }
    }

    /// Cmd+\: Split, or Edit from Split.
    pub fn toggled_split(&self) -> ViewMode {
        if self.mode == ViewMode::Split {
            ViewMode::Edit
        } else {
            ViewMode::Split
        }
    }
}

async fn stored_settings(
    runtime: &RuntimeHandle,
) -> desktop_runtime::Result<crate::product::settings::Snapshot> {
    // A one-shot read: a watch left subscribed by a dropped task would block runtime shutdown.
    let rows = crate::product::settings::read(runtime)?.receive().await?;
    crate::product::settings::decode(&rows)
}

pub(super) async fn stored_view_mode(
    runtime: &RuntimeHandle,
) -> desktop_runtime::Result<Option<ViewMode>> {
    Ok(stored_settings(runtime)
        .await?
        .get(VIEW_MODE_SETTING)
        .and_then(|setting| setting.value.as_str())
        .and_then(ViewMode::parse))
}

async fn store_view_mode(runtime: &RuntimeHandle, mode: ViewMode) -> desktop_runtime::Result<()> {
    let Some(base) = stored_settings(runtime).await?.remove(VIEW_MODE_SETTING) else {
        return Ok(());
    };
    if base.value == json!(mode.key()) {
        return Ok(());
    }
    crate::product::settings::save(runtime, VIEW_MODE_SETTING.into(), base, json!(mode.key()))?
        .receive()
        .await
        .map(|_| ())
}
