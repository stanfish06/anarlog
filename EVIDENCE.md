# EVIDENCE.md

Mapping from the reference project (`/Users/stan/Git/fractal-platform`) to Anarlog for the Markdown-first note editor, and the adaptations made.

## Preview renderer

| Reference | Anarlog | Adaptation |
| --- | --- | --- |
| `web/src/lib/markdown/render.ts` `mathBlock` / `mathInline` | `crates/markdown-render/src/source.rs` (`blocks`, `inline`, `dollar_close`) | markdown-rs has no plugin API, so math is swapped for placeholders before parsing and restored during conversion. |
| `renderTex` (KaTeX) | `crates/markdown-render/src/math.rs` `render` | RaTeX renders SVG instead of KaTeX HTML; macros are injected with `set_macro`; SVG is emitted at 2x. |
| `highlight` (highlight.js) | `crates/markdown-render/src/highlight.rs` | syntect + two-face (InspiredGithub / OneHalfDark) producing styled byte ranges. |
| mermaid fence (Pele) | `crates/markdown-render/src/diagram.rs` | mermaid-svg 0.8 (pure Rust); bounded cache of 256 entries. |
| `html_inline` allowlist | `crates/markdown-render/src/convert.rs` `ALLOWED_HTML` | Allowed tags restyle the following sibling text. |
| markdown-it-cjk-friendly | `crates/markdown-render/src/source.rs` `flank_marker`, `cjk` | Invisible markers change CommonMark flanking for delimiter runs next to CJK text. |
| markdown-it-github-alerts | `crates/markdown-render/src/convert.rs` `alert` | Detected from the blockquote's first paragraph. |
| markdown-it-footnote | `crates/markdown-render/src/convert.rs` `index`, `document` | Numbered by first reference, collected at the end. |
| `taskLists` | mdast `ListItem.checked` | Uses the parser's GFM task list support. |
| `web/src/lib/markdown/tex.ts` | `crates/markdown-render/src/tex.rs` (`extract_definitions`, `number_block`, `split_rows`, `resolve_refs`, `ref_text`) | Same algorithms; references render as `\text{(n)}` inside math. |
| block hashing and splitting in `renderMarkdown` | `crates/markdown-render/src/lib.rs` `render` keys | Hash of the block tree plus an occurrence suffix for duplicates. |
| `render.worker.ts`, `use-rendered.ts` | `apps/desktop-gpui/src/markdown_preview/mod.rs` `request_render`, `apply` | Background task; newest source wins; only changed blocks are replaced. |
| `web/src/lib/scroll-sync.ts` | `MarkdownPreview::scroll_to_line`, `top_visible_line` | Interpolates within a block by its measured height. |
| `test/markdown.test.ts` | `crates/markdown-render` tests | Ported the cases that apply (numbering, refs, macros, inline math rules, errors, task lists, block keys, HTML allowlist, mermaid). |

## Editor modes

| Reference | Anarlog | Adaptation |
| --- | --- | --- |
| `web/src/components/workspace/editor-pane.tsx` `MODES` (edit / split / preview), scroll driver | `apps/desktop-gpui/src/editor/` Markdown source mode (agent C branch) | GPUI source editor instead of CodeMirror; notes stored as `body_format = "markdown"`. |
| `workspace.tsx` shortcuts (Cmd+E preview toggle, Cmd+\\ split toggle) | same shortcuts in the desktop note pane | Mode is remembered in app settings. |

## Anarlog-specific (no reference counterpart)

- `crates/tiptap`: lossless TipTap JSON to Markdown conversion so existing notes convert on open; syntax matches the web editor's serializer (`packages/editor/src/markdown`).
- Converted-note atoms (`<mention>`, `<app-link>`, `<session>`, `<task>`, `<Clip>`, `attachment://`) are rendered by `crates/markdown-render/src/convert.rs`.
