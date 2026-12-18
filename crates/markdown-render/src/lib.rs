//! Markdown to a render tree for the note preview: GFM, footnotes, GitHub alerts, CJK-friendly
//! emphasis, TeX math as SVG (RaTeX) with amsmath numbering and document-wide macros, Mermaid
//! diagrams as SVG, syntax-highlighted code, and an allowlist of inline HTML tags.
//!
//! The output is a list of top-level blocks, each with its source lines and a key that hashes only
//! its rendered content. A view can reuse whatever it built for a block whose key did not change,
//! so a keystroke re-renders one paragraph, and inserting lines above a block changes its line
//! range but not its key.

mod cache;
mod convert;
mod diagram;
mod highlight;
mod math;
mod source;
mod svg;
mod tex;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

pub use convert::attachment_id;
pub use math::EM_PX as MATH_EM_PX;

/// What a render depends on besides the source. The default is light with black formulas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Options {
    /// Dark code and diagram themes.
    pub dark: bool,
    /// Formula color as `0xRRGGBB`; formulas are images, so they cannot inherit the text color.
    pub foreground: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Document {
    pub blocks: Vec<TopBlock>,
    /// Formulas rendered, and how many of them failed.
    pub equations: usize,
    pub errors: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TopBlock {
    /// Hash of `block`; identical blocks get distinct keys by occurrence.
    pub key: u64,
    /// Source lines, end exclusive, for scroll sync.
    pub lines: Range<usize>,
    pub block: Block,
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub enum Block {
    Paragraph(Vec<Inline>),
    Heading {
        level: u8,
        content: Vec<Inline>,
    },
    List {
        ordered: bool,
        start: u32,
        items: Vec<ListItem>,
    },
    Quote(Vec<Block>),
    /// GitHub alert: `> [!NOTE] Optional title`.
    Alert {
        kind: AlertKind,
        title: String,
        blocks: Vec<Block>,
    },
    Code {
        lang: Option<String>,
        text: String,
        /// Highlighted byte ranges of `text`; empty when the language is unknown.
        spans: Arc<[(Range<usize>, CodeStyle)]>,
    },
    /// A Mermaid fence: the diagram, or the parse error to show.
    Diagram(Result<Svg, String>),
    Math {
        math: Math,
        /// \label keys defined in this block, the targets of \eqref links.
        labels: Vec<String>,
    },
    Table {
        align: Vec<Align>,
        header: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    /// Referenced footnote definitions, in reference order, gathered at the end of the note.
    Footnotes(Vec<Footnote>),
    Rule,
    /// A paragraph holding only an image. Converted notes address attachments as
    /// `attachment://<id>` or `shared-attachment://<id>`.
    Image {
        url: String,
        alt: String,
        title: Option<String>,
        /// Width as a percentage of the text column, from the editor's
        /// `char-editor-width=NN|title` image title.
        width: Option<u16>,
    },
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub struct ListItem {
    /// `Some` for task list items.
    pub checked: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AlertKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub struct Footnote {
    pub label: String,
    pub number: usize,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CodeStyle {
    /// `0xRRGGBB`.
    pub color: u32,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub enum Inline {
    Text {
        text: String,
        style: Style,
        link: Option<String>,
    },
    Break,
    Math {
        math: Math,
        /// `$$..$$` inside a paragraph renders in display style.
        display: bool,
    },
    FootnoteRef {
        label: String,
        number: usize,
    },
    /// \eqref / \ref in prose: `text` is `(n)` or `n`, or `??` when `label` is undefined.
    EqRef {
        label: String,
        text: String,
        found: bool,
    },
    Image {
        url: String,
        alt: String,
        title: Option<String>,
        /// Percent of the text column; see [`Block::Image`].
        width: Option<u16>,
    },
    /// An atom that converted notes write as an HTML-style tag: `mention`, `app-link`,
    /// `session`, `task`, `attachment` or `clip` (lowercased). `attrs` drop the `data-` prefix;
    /// `label` is the text between the opening and closing tag.
    Tag {
        name: String,
        attrs: Vec<(String, String)>,
        label: String,
    },
}

impl Inline {
    /// Value of a tag attribute, without its `data-` prefix.
    pub fn attr(&self, key: &str) -> Option<&str> {
        match self {
            Inline::Tag { attrs, .. } => attrs
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str()),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub highlight: bool,
    pub code: bool,
    pub sub: bool,
    pub sup: bool,
    pub kbd: bool,
    pub small: bool,
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub struct Math {
    /// The formula, or the parse error to show in its place.
    pub result: Result<Svg, String>,
    /// The source TeX, shown when rendering failed.
    pub tex: String,
}

/// A rendered SVG document. Its own width/height are [`SVG_SCALE`] times the logical size below, so
/// drawing it at the logical size stays sharp on 2x displays.
#[derive(Clone, Debug)]
pub struct Svg {
    pub data: Arc<[u8]>,
    /// Logical size in pixels.
    pub width: f32,
    pub height: f32,
    /// Pixels below the text baseline, for inline formulas.
    pub depth: f32,
}

pub const SVG_SCALE: f32 = svg::SCALE;

// The sizes derive from the bytes, so the bytes identify the image.
impl PartialEq for Svg {
    fn eq(&self, other: &Self) -> bool {
        self.data == other.data
    }
}

impl Hash for Svg {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.data.hash(state);
    }
}

/// Renders a note. Never panics on any input: math and diagram errors become error nodes.
pub fn render(source: &str, options: &Options) -> Document {
    let scan = source::scan(source);
    let mut macros = tex::Macros::new();
    // Pass 1: macro definitions anywhere in the note's math apply to all of it.
    let mut prepared: Vec<String> = scan
        .items
        .iter()
        .map(|item| match item.kind {
            source::ItemKind::Ref { .. } => String::new(),
            _ => tex::extract_definitions(&item.tex, &mut macros),
        })
        .collect();
    // Pass 2: equation numbers and labels in document order, before any \eqref is rendered.
    let mut numbering = tex::Numbering::default();
    let mut labels = vec![Vec::new(); scan.items.len()];
    for (index, item) in scan.items.iter().enumerate() {
        if let source::ItemKind::Block { env } = &item.kind {
            let (tex, block_labels) =
                tex::number_block(env.as_deref(), &prepared[index], &mut numbering);
            prepared[index] = tex;
            labels[index] = block_labels;
        }
    }
    // Pass 3: the tree, rendering formulas, diagrams and code as they are reached.
    let mut converter = convert::Converter::new(convert::Context {
        items: &scan.items,
        tex: prepared,
        labels,
        numbering: &numbering,
        signature: tex::macro_signature(&macros),
        macros: &macros,
        options: *options,
    });
    let blocks = converter.document(&scan.source);

    let mut seen = std::collections::HashMap::<u64, u64>::new();
    let blocks = blocks
        .into_iter()
        .map(|(block, lines)| {
            let mut hasher = DefaultHasher::new();
            block.hash(&mut hasher);
            let hash = hasher.finish();
            // Identical blocks (two `---`) need distinct keys.
            let occurrence = seen.entry(hash).or_default();
            let key = if *occurrence == 0 {
                hash
            } else {
                let mut hasher = DefaultHasher::new();
                (hash, *occurrence).hash(&mut hasher);
                hasher.finish()
            };
            *occurrence += 1;
            TopBlock { key, lines, block }
        })
        .collect();
    Document {
        blocks,
        equations: converter.equations,
        errors: converter.errors,
    }
}

#[cfg(test)]
mod tests;
