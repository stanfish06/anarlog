use std::sync::Arc;

use gpui::{TestAppContext, VisualTestContext};

use super::MarkdownPreview;

fn frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    frame(cx);
}

#[gpui::test]
fn edits_above_keep_rendered_blocks_and_scrolling_maps_source_lines(cx: &mut TestAppContext) {
    cx.update(crate::ui::theme::UiFonts::init);
    let (preview, cx) = cx.add_window_view(|_, cx| MarkdownPreview::new(cx));
    let tail: String = (0..60).map(|n| format!("Paragraph {n}.\n\n")).collect();
    let source = format!(
        "# Title\n\nInline $x^2$ here.\n\n```mermaid\nflowchart LR\n  A --> B\n```\n\n{tail}"
    );
    preview.update(cx, |preview, cx| {
        preview.set_source(source.clone().into(), cx)
    });
    settle(cx);
    let (keys, images) = preview.read_with(cx, |preview, _| {
        (
            preview
                .blocks
                .iter()
                .map(|block| block.key)
                .collect::<Vec<_>>(),
            preview.images.values().cloned().collect::<Vec<_>>(),
        )
    });
    assert_eq!(keys.len(), 63);
    assert_eq!(images.len(), 2);

    // A paragraph inserted above shifts lines but keeps every block's key and decoded image.
    preview.update(cx, |preview, cx| {
        preview.set_source(format!("New.\n\n{source}").into(), cx)
    });
    settle(cx);
    preview.read_with(cx, |preview, _| {
        let shifted: Vec<u64> = preview.blocks[1..].iter().map(|block| block.key).collect();
        assert_eq!(shifted, keys);
        assert_eq!(preview.blocks[2].lines.start, 4);
        for image in &images {
            assert!(preview.images.values().any(|kept| Arc::ptr_eq(kept, image)));
        }
    });

    preview.update(cx, |preview, cx| preview.scroll_to_line(4, cx));
    settle(cx);
    assert_eq!(
        preview.read_with(cx, |preview, _| preview.top_visible_line()),
        Some(4)
    );
}

#[gpui::test]
fn converted_note_atoms_draw_and_attachment_images_wait_for_the_embedder(cx: &mut TestAppContext) {
    cx.update(crate::ui::theme::UiFonts::init);
    let (preview, cx) = cx.add_window_view(|_, cx| MarkdownPreview::new(cx));
    let source = concat!(
        "Ask <mention data-id=\"h1\" data-type=\"human\" data-label=\"Ann\"></mention> about ",
        "<app-link data-provider=\"github\" data-kind=\"issue\" data-owner=\"o\" data-repo=\"r\" ",
        "data-number=\"7\" data-url=\"https://github.com/o/r/issues/7\"></app-link> and [spec.pdf](attachment://a1).\n\n",
        "![chart](attachment://a2 \"char-editor-width=60|Q3\")\n",
    );
    preview.update(cx, |preview, cx| preview.set_source(source.into(), cx));
    settle(cx);
    assert_eq!(
        preview.read_with(cx, |preview, _| preview.attachment_ids()),
        ["a2"]
    );
}
