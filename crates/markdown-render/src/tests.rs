//! Ported from the reference preview's `test/markdown.test.ts`, against the render tree.

use crate::{AlertKind, Block, Document, Inline, Options, Style, render};

fn doc(src: &str) -> Document {
    render(src, &Options::default())
}

/// Every inline in the document's paragraphs, headings and list items, in order.
fn inlines(document: &Document) -> Vec<Inline> {
    fn walk(block: &Block, out: &mut Vec<Inline>) {
        match block {
            Block::Paragraph(content) | Block::Heading { content, .. } => {
                out.extend(content.iter().cloned());
            }
            Block::List { items, .. } => {
                for item in items {
                    item.blocks.iter().for_each(|block| walk(block, out));
                }
            }
            Block::Quote(blocks) | Block::Alert { blocks, .. } => {
                blocks.iter().for_each(|block| walk(block, out));
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for block in &document.blocks {
        walk(&block.block, &mut out);
    }
    out
}

fn plain(document: &Document) -> String {
    inlines(document)
        .iter()
        .filter_map(|inline| match inline {
            Inline::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn styled(document: &Document, text: &str) -> Option<Style> {
    inlines(document)
        .into_iter()
        .find_map(|inline| match inline {
            Inline::Text { text: t, style, .. } if t == text => Some(style),
            _ => None,
        })
}

#[test]
fn full_note_numbers_across_blocks_resolves_forward_refs_and_applies_macro_lines() {
    let document = doc(r"See \eqref{eq:late} first.

\newcommand{\R}{\mathbb{R}}

\begin{equation}
x \in \R \label{eq:first}
\end{equation}

$$ y = 1 $$

\begin{align}
a &= b \label{eq:late}
\end{align}");
    assert_eq!(document.errors, 0);
    assert_eq!(document.equations, 3);
    assert!(inlines(&document).contains(&Inline::EqRef {
        label: "eq:late".into(),
        text: "(2)".into(),
        found: true,
    }));
    let math: Vec<&Vec<String>> = document
        .blocks
        .iter()
        .filter_map(|block| match &block.block {
            Block::Math { labels, math } => {
                assert!(math.result.is_ok());
                Some(labels)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        math,
        [
            &vec!["eq:first".to_owned()],
            &vec![],
            &vec!["eq:late".to_owned()]
        ]
    );
    // The definition line renders nothing.
    assert_eq!(document.blocks.len(), 4);
    assert!(!plain(&document).contains("newcommand"));
}

#[test]
fn inline_math_follows_pandoc_dollar_rules_and_escapes() {
    let document = doc(r"Costs $5 and $10. Inline $a_1 * b_1$ and \(x^2\). Literal \$x$.");
    let text = plain(&document);
    assert!(text.contains("Costs $5 and $10."), "{text}");
    assert!(text.contains("$x$"), "{text}");
    let formulas: Vec<String> = inlines(&document)
        .into_iter()
        .filter_map(|inline| match inline {
            Inline::Math { math, .. } => Some(math.tex),
            _ => None,
        })
        .collect();
    assert_eq!(formulas, ["a_1 * b_1", "x^2"]);
}

#[test]
fn math_errors_become_error_nodes() {
    let document = doc(r"$\frac{1}$");
    assert_eq!(document.errors, 1);
    let found = inlines(&document);
    let [Inline::Math { math, .. }] = found.as_slice() else {
        panic!("expected one formula");
    };
    assert!(math.result.is_err());
}

#[test]
fn block_math_interrupts_paragraphs_and_works_inside_blockquotes() {
    let document = doc("before\n\\[\nx^2\n\\]\nafter\n\n> $$\n> y\n> $$");
    let kinds: Vec<&str> = document
        .blocks
        .iter()
        .map(|block| match &block.block {
            Block::Paragraph(_) => "p",
            Block::Math { .. } => "math",
            Block::Quote(blocks) if matches!(blocks.as_slice(), [Block::Math { .. }]) => {
                "quoted math"
            }
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["p", "math", "p", "quoted math"]);
    assert_eq!(document.blocks[1].lines, 1..4);
    assert_eq!(document.errors, 0);
}

#[test]
fn task_lists_carry_checked_state_and_source_lines() {
    let document = doc("intro\n\n- [x] done\n- [ ] todo");
    let list = &document.blocks[1];
    assert_eq!(list.lines.start, 2);
    let Block::List { items, .. } = &list.block else {
        panic!("expected a list");
    };
    let checked: Vec<Option<bool>> = items.iter().map(|item| item.checked).collect();
    assert_eq!(checked, [Some(true), Some(false)]);
    assert!(!plain(&document).contains("[ ]"));
}

#[test]
fn block_keys_survive_lines_inserted_above_and_duplicates_get_distinct_keys() {
    let a = doc("# Title\n\nPara one.\n\nPara two.");
    let b = doc("# Title\n\nNew para.\n\nPara one.\n\nPara two.");
    for block in &a.blocks {
        assert!(b.blocks.iter().any(|other| other.key == block.key));
    }
    assert_eq!(b.blocks.last().unwrap().lines.start, 6);
    let rules = doc("---\n\n---");
    assert_ne!(rules.blocks[0].key, rules.blocks[1].key);
}

#[test]
fn allowlisted_inline_html_styles_text_and_other_html_shows_as_text() {
    let document = doc(
        "<kbd>Ctrl</kbd> <img src=x onerror=\"alert(1)\"> <script>alert(1)</script>\n\n<div onclick=\"x\">block</div>",
    );
    assert!(styled(&document, "Ctrl").is_some_and(|style| style.kbd));
    let text = plain(&document);
    assert!(text.contains("<img src=x onerror=\"alert(1)\">"), "{text}");
    assert!(text.contains("<script>"), "{text}");
    assert!(text.contains("<div onclick=\"x\">block</div>"), "{text}");
}

#[test]
fn mermaid_fences_render_svg_and_bad_diagrams_report_errors() {
    let ok = doc("```mermaid\nflowchart LR\n  A --> B\n```");
    let Block::Diagram(Ok(svg)) = &ok.blocks[0].block else {
        panic!("expected a diagram, got {:?}", ok.blocks[0].block);
    };
    assert!(svg.data.starts_with(b"<svg"));
    assert!(svg.width > 0.0 && svg.height > 0.0);
    let bad = doc("```mermaid\nflowchart LR\n  A -->\n```");
    assert!(matches!(&bad.blocks[0].block, Block::Diagram(Err(_))));
}

#[test]
fn links_keep_their_destination() {
    let document = doc("[site](https://x.dev) and https://autolink.dev");
    let links: Vec<Option<String>> = inlines(&document)
        .into_iter()
        .filter_map(|inline| match inline {
            Inline::Text {
                link: Some(link), ..
            } => Some(Some(link)),
            _ => None,
        })
        .collect();
    assert_eq!(
        links,
        [
            Some("https://x.dev".to_owned()),
            Some("https://autolink.dev".to_owned())
        ]
    );
}

#[test]
fn emphasis_next_to_cjk_text_and_fullwidth_punctuation_renders() {
    for (src, bold, after) in [
        ("**稀疏（sparse）**检索器", "稀疏（sparse）", "检索器"),
        ("这是**“引用”**的例子", "“引用”", "的例子"),
        ("**bold** text", "bold", " text"),
    ] {
        let document = doc(src);
        assert!(
            styled(&document, bold).is_some_and(|style| style.bold),
            "{src}"
        );
        assert_eq!(styled(&document, after), Some(Style::default()), "{src}");
    }
}

#[test]
fn github_alerts_take_their_kind_and_title() {
    let document = doc("> [!WARNING] Mind the gap\n> Body text");
    let Block::Alert {
        kind,
        title,
        blocks,
    } = &document.blocks[0].block
    else {
        panic!("expected an alert");
    };
    assert_eq!(
        (*kind, title.as_str()),
        (AlertKind::Warning, "Mind the gap")
    );
    assert_eq!(plain(&doc("Body text")), {
        let [Block::Paragraph(content)] = blocks.as_slice() else {
            panic!("expected the body paragraph");
        };
        match content.as_slice() {
            [Inline::Text { text, .. }] => text.clone(),
            other => panic!("{other:?}"),
        }
    });
}

#[test]
fn footnotes_are_numbered_by_first_reference_and_gathered_at_the_end() {
    let document = doc("A[^b] then[^a].\n\n[^a]: First defined.\n[^b]: Second defined.");
    let Block::Footnotes(notes) = &document.blocks.last().unwrap().block else {
        panic!("expected footnotes");
    };
    let order: Vec<(&str, usize)> = notes
        .iter()
        .map(|note| (note.label.as_str(), note.number))
        .collect();
    assert_eq!(order, [("b", 1), ("a", 2)]);
}

#[test]
fn fenced_code_is_highlighted_for_known_languages_only() {
    let rust = doc("```rust\nfn main() {}\n```");
    let Block::Code { spans, .. } = &rust.blocks[0].block else {
        panic!("expected code");
    };
    assert!(spans.len() > 1);
    let unknown = doc("```nosuchlang\nfn main() {}\n```");
    let Block::Code { spans, .. } = &unknown.blocks[0].block else {
        panic!("expected code");
    };
    assert!(spans.is_empty());
}

#[test]
fn converted_note_marks_tags_and_attachments_render_as_atoms() {
    let document = doc(concat!(
        "<u>under</u> ==lit== ~~gone~~ a == b\n\n",
        "- [ ] Call <task data-status=\"todo\" data-task-id=\"t1\"></task>\n\n",
        "Ask <mention data-id=\"h1\" data-type=\"human\" data-label=\"Ann &amp; Bo\"></mention> about ",
        "<session data-session-id=\"s1\" data-status=\"done\">Kickoff</session> and ",
        "[spec.pdf](attachment://a1).\n\n",
        "<Clip src=\"https://example.com/c.mp4\" />\n\n",
        "![chart](shared-attachment://a2 \"char-editor-width=60|Q3\")\n\n",
        "| a |\n| - |\n| x<br>y |\n\n",
        "```math\nE = mc^2\n```\n",
    ));
    assert_eq!(styled(&document, "under").map(|s| s.underline), Some(true));
    assert_eq!(styled(&document, "lit").map(|s| s.highlight), Some(true));
    assert_eq!(styled(&document, "gone").map(|s| s.strike), Some(true));
    assert!(plain(&document).contains(" a == b"), "{}", plain(&document));

    let tags: Vec<(String, String, Option<String>)> = inlines(&document)
        .iter()
        .filter_map(|inline| match inline {
            Inline::Tag { name, label, .. } => Some((
                name.clone(),
                label.clone(),
                inline
                    .attr("label")
                    .or(inline.attr("id"))
                    .map(str::to_owned),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        tags,
        [
            ("mention".into(), String::new(), Some("Ann & Bo".into())),
            ("session".into(), "Kickoff".into(), None),
            ("attachment".into(), "spec.pdf".into(), Some("a1".into())),
            ("clip".into(), String::new(), None),
        ]
    );
    // The task tag renders nothing; the checkbox stays.
    assert!(document.blocks.iter().any(|block| matches!(&block.block,
        Block::List { items, .. } if items[0].checked == Some(false))));
    assert!(!plain(&document).contains("task"));

    assert!(document.blocks.iter().any(|block| block.block
        == Block::Image {
            url: "shared-attachment://a2".into(),
            alt: "chart".into(),
            title: Some("Q3".into()),
            width: Some(60),
        }));
    assert!(document.blocks.iter().any(|block| matches!(&block.block,
        Block::Table { rows, .. } if rows[0][0].contains(&Inline::Break))));
    assert!(document.blocks.iter().any(|block| matches!(&block.block,
        Block::Math { math, .. } if math.result.is_ok() && math.tex.contains("mc^2"))));
}
