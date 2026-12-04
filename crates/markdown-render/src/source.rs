//! Pre-pass that adapts the source to markdown-rs before the real parse. markdown-rs has no plugin
//! API, and its math constructs follow micromark's dollar rules (`$5 and $10` would be math) with
//! no \(..\), \[..\] or \begin{env}. So math is found here, with the reference's rules, and each
//! span is swapped for a placeholder that markdown-rs passes through as plain text:
//!
//! 1. Parse once to learn where code, raw HTML and link destinations are (math never starts
//!    there) and which byte ranges hold paragraphs, headings and table cells.
//! 2. Block math (`$$`, `\[`, `\begin{env}`) and macro-definition lines may start any line of a
//!    paragraph or heading, as the reference's block rule can interrupt a paragraph.
//! 3. Inline math (`$..$` with Pandoc's rules, `$$..$$`, `\(..\)`) and \eqref/\ref are found
//!    inside paragraphs, headings and table cells.
//! 4. CJK-friendly emphasis: where markdown-it-cjk-friendly would let a `*` or `~` run open or
//!    close but CommonMark's flanking rules would not, an invisible marker is inserted beside the
//!    run so markdown-rs reaches the same result.
//!
//! Placeholders keep the source's line count, so mdast positions stay valid source lines.

use std::ops::Range;
use std::sync::LazyLock;

use markdown::{ParseOptions, mdast::Node};
use regex::Regex;

use crate::tex::is_display_env;

/// Starts a placeholder; the item index follows in decimal digits.
pub const OPEN: char = '\u{10FFF0}';
/// Ends a placeholder.
pub const CLOSE: char = '\u{10FFF1}';
/// Fills each line a multi-line placeholder replaced, so the line count is unchanged. It keeps the
/// line a lazy continuation of the placeholder's paragraph.
pub const CONT: char = '\u{10FFF2}';
/// An invisible non-punctuation character that changes a delimiter run's flanking.
pub const FLANK: char = '\u{10FFF3}';

#[derive(Clone, Debug, PartialEq)]
pub enum ItemKind {
    Inline {
        display: bool,
    },
    /// Display math; `env` is the environment name, or `None` for `$$` and `\[`.
    Block {
        env: Option<String>,
    },
    /// Consecutive macro-definition lines: hidden, their macros apply to the whole note.
    Defs,
    /// \eqref / \ref in prose.
    Ref {
        eqref: bool,
        label: String,
    },
}

#[derive(Clone, Debug)]
pub struct Item {
    pub kind: ItemKind,
    pub tex: String,
    /// Source lines, end exclusive.
    pub lines: Range<usize>,
}

pub struct Scan {
    /// The source with placeholders and flank markers.
    pub source: String,
    pub items: Vec<Item>,
}

pub fn options() -> ParseOptions {
    let mut options = ParseOptions::gfm();
    // markdown-it, which the reference uses, strikes through only with `~~`.
    options.gfm_strikethrough_single_tilde = false;
    options
}

#[derive(Default)]
struct Regions {
    /// Paragraphs and headings: where block math may start.
    flow: Vec<Range<usize>>,
    /// Paragraphs, headings and table cells: where inline math may appear.
    inline: Vec<Range<usize>>,
    /// Code, raw HTML, images and link destinations: math never starts here.
    protected: Vec<Range<usize>>,
    /// Code blocks: block math never continues into one.
    code: Vec<Range<usize>>,
    /// ```math fences, which render as display math: byte range, TeX, lines.
    math_fences: Vec<(Range<usize>, String, Range<usize>)>,
}

fn span(node: &Node) -> Option<Range<usize>> {
    node.position()
        .map(|position| position.start.offset..position.end.offset)
}

fn collect(node: &Node, regions: &mut Regions) {
    let Some(range) = span(node) else {
        return;
    };
    match node {
        Node::Paragraph(_) | Node::Heading(_) => {
            regions.flow.push(range.clone());
            regions.inline.push(range);
        }
        Node::TableCell(_) => regions.inline.push(range),
        Node::Code(code) => {
            if code.lang.as_deref() == Some("math")
                && let Some(position) = node.position()
            {
                regions.math_fences.push((
                    range.clone(),
                    code.value.clone(),
                    position.start.line - 1..position.end.line,
                ));
            }
            regions.code.push(range.clone());
            regions.protected.push(range);
        }
        Node::InlineCode(_)
        | Node::Html(_)
        | Node::Image(_)
        | Node::ImageReference(_)
        | Node::Definition(_) => regions.protected.push(range),
        // A link's text may hold math; the rest of it (destination, title) may not.
        Node::Link(_) | Node::LinkReference(_) => {
            let mut start = range.start;
            for child in node.children().into_iter().flatten() {
                if let Some(child) = span(child) {
                    regions.protected.push(start..child.start);
                    start = child.end;
                }
            }
            regions.protected.push(start..range.end);
        }
        _ => {}
    }
    for child in node.children().into_iter().flatten() {
        collect(child, regions);
    }
}

/// The range holding `offset` in sorted, non-overlapping `ranges`.
fn containing(ranges: &[Range<usize>], offset: usize) -> Option<&Range<usize>> {
    let index = ranges.partition_point(|range| range.start <= offset);
    ranges[..index]
        .last()
        .filter(|range| range.contains(&offset))
}

/// Sorts `ranges` and merges overlapping ones, for [`containing`].
fn merged(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|range| range.start);
    let mut out: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match out.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => out.push(range),
        }
    }
    out
}

struct Lines<'a> {
    src: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn new(src: &'a str) -> Self {
        let starts = std::iter::once(0)
            .chain(src.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Self { src, starts }
    }

    fn len(&self) -> usize {
        self.starts.len()
    }

    /// Byte range of line `n` without its line ending.
    fn range(&self, n: usize) -> Range<usize> {
        let start = self.starts[n];
        let end = self
            .starts
            .get(n + 1)
            .map_or(self.src.len(), |next| next - 1);
        let end = if end > start && self.src.as_bytes()[end - 1] == b'\r' {
            end - 1
        } else {
            end
        };
        start..end
    }

    fn line_of(&self, offset: usize) -> usize {
        self.starts.partition_point(|&start| start <= offset) - 1
    }
}

/// Removes up to `quotes` blockquote markers, then up to `indent` spaces: the container prefix a
/// continuation line of a construct opened inside a blockquote or list item repeats.
fn strip_prefix(line: &str, quotes: usize, indent: usize) -> &str {
    let mut rest = line;
    for _ in 0..quotes {
        match rest.trim_start_matches([' ', '\t']).strip_prefix('>') {
            Some(after) => rest = after.strip_prefix(' ').unwrap_or(after),
            None => break,
        }
    }
    let spaces = rest.len() - rest.trim_start_matches(' ').len();
    &rest[spaces.min(indent)..]
}

static DEF_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\\(newcommand|renewcommand|providecommand|DeclareMathOperator|def)\b").unwrap()
});
static BEGIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\\begin\{([a-zA-Z]+\*?)\}").unwrap());
static REF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\\(eqref|ref)\{([^}]+)\}").unwrap());

struct Found {
    range: Range<usize>,
    item: Item,
}

pub fn scan(src: &str) -> Scan {
    // Placeholder characters typed into the note would be misread; they are private-use and never
    // meaningful in prose.
    let sanitized;
    let src = if src
        .chars()
        .any(|c| ('\u{10FFF0}'..='\u{10FFF3}').contains(&c))
    {
        sanitized = src.replace(|c| ('\u{10FFF0}'..='\u{10FFF3}').contains(&c), "\u{FFFD}");
        sanitized.as_str()
    } else {
        src
    };
    let mut regions = Regions::default();
    if let Ok(tree) = markdown::to_mdast(src, &options()) {
        collect(&tree, &mut regions);
    }
    regions.flow = merged(regions.flow);
    regions.code = merged(regions.code);
    regions.protected = merged(regions.protected);
    let lines = Lines::new(src);

    let mut found = blocks(src, &lines, &regions);
    // The fence is swapped for a placeholder like any block math, so it is numbered in order.
    for (range, tex, lines) in std::mem::take(&mut regions.math_fences) {
        found.push(Found {
            range,
            item: Item {
                kind: ItemKind::Block { env: None },
                tex,
                lines,
            },
        });
    }
    // Inline math never starts inside protected text or inside block math found above.
    let claimed = merged(
        found
            .iter()
            .map(|f| f.range.clone())
            .chain(regions.protected.iter().cloned())
            .collect(),
    );
    let mut inserts = Vec::new();
    for container in &regions.inline {
        inline(src, &lines, container, &claimed, &mut found, &mut inserts);
    }
    found.sort_by_key(|f| f.range.start);

    let mut edits: Vec<(Range<usize>, String)> = inserts
        .into_iter()
        .map(|at| (at..at, FLANK.to_string()))
        .collect();
    for (index, f) in found.iter().enumerate() {
        let newlines = src[f.range.clone()].matches('\n').count();
        let mut placeholder = format!("{OPEN}{index}{CLOSE}");
        for _ in 0..newlines {
            placeholder.push('\n');
            placeholder.push(CONT);
        }
        edits.push((f.range.clone(), placeholder));
    }
    // Zero-width inserts sort before a replacement starting at the same offset.
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    let mut source = String::with_capacity(src.len() + edits.len() * 8);
    let mut cursor = 0;
    for (range, text) in edits {
        if range.start < cursor {
            continue;
        }
        source.push_str(&src[cursor..range.start]);
        source.push_str(&text);
        cursor = range.end;
    }
    source.push_str(&src[cursor..]);
    Scan {
        source,
        items: found.into_iter().map(|f| f.item).collect(),
    }
}

/// Block math and definition lines, in line order.
fn blocks(src: &str, lines: &Lines, regions: &Regions) -> Vec<Found> {
    let mut found = Vec::new();
    // Where the first block construct could start on line `n`: the paragraph's own start on its
    // first line, or past the container prefix on its continuation lines.
    let start_of = |n: usize| -> Option<usize> {
        let line = lines.range(n);
        let next = regions.flow.partition_point(|r| r.start < line.start);
        let p = match regions.flow.get(next).filter(|r| r.start < line.end) {
            Some(range) => range.start,
            None => {
                let text = &src[line.clone()];
                line.start + (text.len() - text.trim_start_matches([' ', '\t', '>']).len())
            }
        };
        (containing(&regions.flow, p).is_some() && containing(&regions.protected, p).is_none())
            .then_some(p)
    };
    let mut n = 0;
    while n < lines.len() {
        let Some(p) = start_of(n) else {
            n += 1;
            continue;
        };
        let line = lines.range(n);
        let first = &src[p..line.end];
        let prefix = &src[line.start..p];
        let quotes = prefix.matches('>').count();
        let indent = strip_prefix(prefix, quotes, 0).chars().count();

        if DEF_LINE.is_match(first) {
            // Consecutive definition lines become one hidden item.
            let mut last = n;
            while last + 1 < lines.len()
                && start_of(last + 1)
                    .is_some_and(|q| DEF_LINE.is_match(&src[q..lines.range(last + 1).end]))
            {
                last += 1;
            }
            let tex = (n..=last)
                .map(|k| {
                    let range = lines.range(k);
                    if k == n {
                        first
                    } else {
                        strip_prefix(&src[range], quotes, indent)
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            found.push(Found {
                range: p..lines.range(last).end,
                item: Item {
                    kind: ItemKind::Defs,
                    tex,
                    lines: n..last + 1,
                },
            });
            n = last + 1;
            continue;
        }

        let (env, open_len, close): (Option<String>, usize, String) = if first.starts_with("$$") {
            (None, 2, "$$".into())
        } else if first.starts_with("\\[") {
            (None, 2, "\\]".into())
        } else if let Some(m) = BEGIN.captures(first).filter(|m| is_display_env(&m[1])) {
            (
                Some(m[1].to_owned()),
                m[0].len(),
                format!("\\end{{{}}}", &m[1]),
            )
        } else {
            n += 1;
            continue;
        };

        // Find the closing delimiter, possibly on the opening line.
        let mut parts = Vec::new();
        let mut rest = &first[open_len..];
        let mut end = n;
        let closed = loop {
            if let Some(at) = rest.find(&close) {
                parts.push(&rest[..at]);
                break true;
            }
            parts.push(rest);
            end += 1;
            if end >= lines.len() || containing(&regions.code, lines.range(end).start).is_some() {
                break false;
            }
            rest = strip_prefix(&src[lines.range(end)], quotes, indent);
        };
        if !closed {
            // Unclosed: leave it as text.
            n += 1;
            continue;
        }
        found.push(Found {
            range: p..lines.range(end).end,
            item: Item {
                kind: ItemKind::Block { env },
                tex: parts.join("\n"),
                lines: n..end + 1,
            },
        });
        n = end + 1;
    }
    found
}

/// Inline math, references and CJK flank markers inside one paragraph, heading or table cell.
fn inline(
    src: &str,
    lines: &Lines,
    container: &Range<usize>,
    claimed: &[Range<usize>],
    found: &mut Vec<Found>,
    inserts: &mut Vec<usize>,
) {
    let end = container.end.min(src.len());
    let quotes = src[lines.range(lines.line_of(container.start)).start..container.start]
        .matches('>')
        .count();
    let push = |found: &mut Vec<Found>, range: Range<usize>, kind: ItemKind, tex: &str| {
        // Continuation lines of a multi-line span repeat the container prefix.
        let tex = tex
            .split('\n')
            .enumerate()
            .map(|(i, line)| {
                if i == 0 {
                    line
                } else {
                    strip_prefix(line, quotes, usize::MAX)
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let lines = lines.line_of(range.start)..lines.line_of(range.end.saturating_sub(1)) + 1;
        found.push(Found {
            range,
            item: Item { kind, tex, lines },
        });
    };
    let bytes = src.as_bytes();
    let mut p = container.start;
    while p < end {
        if let Some(skip) = containing(claimed, p) {
            p = skip.end;
            continue;
        }
        match bytes[p] {
            b'\\' => {
                if let Some(m) = REF.captures(&src[p..end]) {
                    let len = m[0].len();
                    let kind = ItemKind::Ref {
                        eqref: &m[1] == "eqref",
                        label: m[2].trim().to_owned(),
                    };
                    push(found, p..p + len, kind, "");
                    p += len;
                } else if bytes.get(p + 1) == Some(&b'(')
                    && let Some(close) = src[p + 2..end].find("\\)")
                {
                    let close = p + 2 + close;
                    push(
                        found,
                        p..close + 2,
                        ItemKind::Inline { display: false },
                        &src[p + 2..close],
                    );
                    p = close + 2;
                } else {
                    // Skip the escaped character.
                    p += 1 + src[p + 1..].chars().next().map_or(0, char::len_utf8);
                }
            }
            b'$' if bytes.get(p + 1) == Some(&b'$') => match src[p + 2..end].find("$$") {
                Some(close) => {
                    let close = p + 2 + close;
                    push(
                        found,
                        p..close + 2,
                        ItemKind::Inline { display: true },
                        &src[p + 2..close],
                    );
                    p = close + 2;
                }
                None => p += 1,
            },
            b'$' => match dollar_close(src, p, end) {
                Some(close) => {
                    push(
                        found,
                        p..close + 1,
                        ItemKind::Inline { display: false },
                        &src[p + 1..close],
                    );
                    p = close + 1;
                }
                None => p += 1,
            },
            marker @ (b'*' | b'~') => {
                let run_end = p + bytes[p..end].iter().take_while(|&&b| b == marker).count();
                if let Some(at) = flank_marker(src, container.start, p, run_end) {
                    inserts.push(at);
                }
                p = run_end;
            }
            _ => p += src[p..].chars().next().map_or(1, char::len_utf8),
        }
    }
}

/// Pandoc's rules for `$...$`: no space after the opening `$`, no space before the closing one, and
/// no digit right after it. The span ends at the first unescaped `$`; if that one cannot close, it
/// is not math (`$5 and $10`).
fn dollar_close(src: &str, open: usize, end: usize) -> Option<usize> {
    let bytes = src.as_bytes();
    let after = src[open + 1..end].chars().next()?;
    if after.is_whitespace() {
        return None;
    }
    let mut close = open + 1 + src[open + 1..end].find('$')?;
    while bytes[close - 1] == b'\\' {
        close += 1 + src[close + 1..end].find('$')?;
    }
    let before = src[..close].chars().next_back()?;
    let next = src[close + 1..].chars().next();
    (close > open + 1 && !before.is_whitespace() && !next.is_some_and(|c| c.is_ascii_digit()))
        .then_some(close)
}

/// Where to insert [`FLANK`] so markdown-rs treats the `*`/`~` run at `start..end` as
/// markdown-it-cjk-friendly does: with no whitespace on either side and a CJK character on one
/// side, the run may both open and close. CommonMark refuses to open a run followed by
/// punctuation unless punctuation precedes it, and to close one preceded by punctuation unless
/// punctuation follows; a non-punctuation marker on that side lifts the refusal.
fn flank_marker(src: &str, container_start: usize, start: usize, end: usize) -> Option<usize> {
    let mut before = src[container_start..start].chars().rev();
    let mut last = before.next().unwrap_or(' ');
    let mut two_back = None;
    if ('\u{FE00}'..='\u{FE0E}').contains(&last) {
        // A variation selector: classify the character it modifies.
        let prev = before.next().unwrap_or(' ');
        two_back = Some((prev, last));
        if !prev.is_whitespace() {
            last = prev;
        }
    }
    let next = src[end..].chars().next().unwrap_or(' ');
    if last.is_whitespace() || next.is_whitespace() {
        return None;
    }
    let cjk = cjk::is_next(next)
        || match two_back {
            Some((prev, selector)) => cjk::is_two_previous(prev, selector),
            None => cjk::is_previous(last),
        };
    if !cjk {
        return None;
    }
    match (cjk::is_punctuation(last), cjk::is_punctuation(next)) {
        (false, true) => Some(end),
        (true, false) => Some(start),
        _ => None,
    }
}

/// Character classes from markdown-it-cjk-friendly.
mod cjk {
    use unicode_width::UnicodeWidthChar;

    /// East Asian Wide (minus emoji), Fullwidth and Halfwidth, plus Hangul. `None` for East Asian
    /// Ambiguous, which the callers resolve by context.
    fn base(c: char) -> Option<bool> {
        let code = u32::from(c);
        if code < 0x1100 {
            return Some(false);
        }
        let halfwidth = (0xFF61..=0xFFDC).contains(&code) || (0xFFE8..=0xFFEE).contains(&code);
        let hangul = (0x1100..=0x11FF).contains(&code)
            || (0x3130..=0x318F).contains(&code)
            || (0xA960..=0xA97F).contains(&code)
            || (0xAC00..=0xD7FF).contains(&code);
        if halfwidth || hangul {
            return Some(true);
        }
        match c.width() {
            Some(2) => Some(!is_emoji(code)),
            _ if is_ambiguous(code) => None,
            _ => Some(false),
        }
    }

    /// Emoji presentation characters, which are wide but not CJK.
    fn is_emoji(code: u32) -> bool {
        (0x2300..=0x2BFF).contains(&code) || (0x1F000..=0x1FAFF).contains(&code)
    }

    /// The East Asian Ambiguous characters that matter next to emphasis: quotation marks and
    /// general punctuation that CJK text uses.
    fn is_ambiguous(code: u32) -> bool {
        matches!(
            code,
            0x2018 | 0x2019 | 0x201C | 0x201D | 0x2026 | 0x2025 | 0x00B7
        )
    }

    pub fn is_previous(c: char) -> bool {
        // Ideographic variation selectors only follow CJK ideographs.
        base(c).unwrap_or_else(|| (0xE0100..=0xE01EF).contains(&u32::from(c)))
    }

    pub fn is_two_previous(c: char, selector: char) -> bool {
        base(c).unwrap_or(
            selector == '\u{FE01}'
                && matches!(c, '\u{2018}' | '\u{2019}' | '\u{201C}' | '\u{201D}'),
        )
    }

    pub fn is_next(c: char) -> bool {
        base(c).unwrap_or(false)
    }

    /// Unicode punctuation and symbols (P and S), by the blocks that hold them.
    pub fn is_punctuation(c: char) -> bool {
        let code = u32::from(c);
        c.is_ascii_punctuation()
            || matches!(code, 0xA1..=0xBF | 0xD7 | 0xF7)
            || (0x2010..=0x2027).contains(&code)
            || (0x2030..=0x205E).contains(&code)
            || (0x20A0..=0x20CF).contains(&code)
            || (0x2190..=0x2BFF).contains(&code)
            || (0x2E00..=0x2E7F).contains(&code)
            || matches!(code, 0x3001..=0x3004 | 0x3008..=0x3020 | 0x3030 | 0x303D..=0x303F | 0x30FB)
            || (0xFE10..=0xFE19).contains(&code)
            || (0xFE30..=0xFE6F).contains(&code)
            || matches!(code, 0xFF01..=0xFF0F | 0xFF1A..=0xFF20 | 0xFF3B..=0xFF40 | 0xFF5B..=0xFF65)
            || (0xFFE0..=0xFFEE).contains(&code)
    }
}
