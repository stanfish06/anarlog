use super::*;

fn to_md(json: serde_json::Value) -> String {
    let mdast = tiptap_json_to_mdast(&json);
    mdast_to_markdown(&mdast).unwrap()
}

#[test]
fn test_tiptap_to_markdown() {
    let json = serde_json::json!({
        "type": "doc",
        "content": [
            {
                "type": "heading",
                "attrs": { "level": 1 },
                "content": [{ "type": "text", "text": "Title" }]
            },
            {
                "type": "paragraph",
                "content": [{ "type": "text", "text": "Hello, world!" }]
            },
            {
                "type": "heading",
                "attrs": { "level": 2 },
                "content": [{ "type": "text", "text": "Formatting" }]
            },
            {
                "type": "paragraph",
                "content": [
                    { "type": "text", "text": "This is " },
                    { "type": "text", "text": "bold", "marks": [{ "type": "bold" }] },
                    { "type": "text", "text": " and " },
                    { "type": "text", "text": "italic", "marks": [{ "type": "italic" }] },
                    { "type": "text", "text": " and " },
                    { "type": "text", "text": "code", "marks": [{ "type": "code" }] },
                    { "type": "text", "text": " text." }
                ]
            },
            {
                "type": "heading",
                "attrs": { "level": 2 },
                "content": [{ "type": "text", "text": "Lists" }]
            },
            {
                "type": "bulletList",
                "content": [
                    {
                        "type": "listItem",
                        "content": [{
                            "type": "paragraph",
                            "content": [{ "type": "text", "text": "Bullet 1" }]
                        }]
                    },
                    {
                        "type": "listItem",
                        "content": [{
                            "type": "paragraph",
                            "content": [{ "type": "text", "text": "Bullet 2" }]
                        }]
                    }
                ]
            },
            {
                "type": "orderedList",
                "attrs": { "start": 1 },
                "content": [
                    {
                        "type": "listItem",
                        "content": [{
                            "type": "paragraph",
                            "content": [{ "type": "text", "text": "First" }]
                        }]
                    },
                    {
                        "type": "listItem",
                        "content": [{
                            "type": "paragraph",
                            "content": [{ "type": "text", "text": "Second" }]
                        }]
                    }
                ]
            },
            {
                "type": "heading",
                "attrs": { "level": 2 },
                "content": [{ "type": "text", "text": "Other" }]
            },
            {
                "type": "blockquote",
                "content": [{
                    "type": "paragraph",
                    "content": [{ "type": "text", "text": "A quote" }]
                }]
            },
            {
                "type": "codeBlock",
                "attrs": { "language": "rust" },
                "content": [{ "type": "text", "text": "fn main() {}" }]
            },
            { "type": "horizontalRule" },
            {
                "type": "paragraph",
                "content": [
                    { "type": "text", "text": "A ", "marks": [{ "type": "link", "attrs": { "href": "https://example.com" } }] },
                    { "type": "text", "text": "link", "marks": [{ "type": "link", "attrs": { "href": "https://example.com" } }] }
                ]
            }
        ]
    });

    insta::assert_snapshot!(to_md(json), @"
    # Title

    Hello, world!

    ## Formatting

    This is **bold** and *italic* and `code` text.

    ## Lists

    - Bullet 1
    - Bullet 2

    1. First
    2. Second

    ## Other

    > A quote

    ```rust
    fn main() {}
    ```

    ***

    [A link](https://example.com)
    ");
}

#[test]
fn test_task_list() {
    let json = serde_json::json!({
        "type": "doc",
        "content": [
            {
                "type": "taskList",
                "content": [
                    {
                        "type": "taskItem",
                        "attrs": { "checked": false },
                        "content": [{
                            "type": "paragraph",
                            "content": [{ "type": "text", "text": "unchecked task" }]
                        }]
                    },
                    {
                        "type": "taskItem",
                        "attrs": { "checked": true },
                        "content": [{
                            "type": "paragraph",
                            "content": [{ "type": "text", "text": "checked task" }]
                        }]
                    }
                ]
            }
        ]
    });

    insta::assert_snapshot!(to_md(json), @r"
    - [ ] unchecked task
    - [x] checked task
    ");
}

#[test]
fn test_image() {
    let json = serde_json::json!({
        "type": "doc",
        "content": [
            {
                "type": "paragraph",
                "content": [
                    {
                        "type": "image",
                        "attrs": {
                            "src": "https://example.com/image.png",
                            "alt": "example image",
                            "title": "Example"
                        }
                    }
                ]
            }
        ]
    });

    insta::assert_snapshot!(to_md(json), @r#"![example image](https://example.com/image.png "Example")"#);
}

#[test]
fn test_md_to_tiptap_basic() {
    let md = "# Hello\n\nWorld";
    let json = md_to_tiptap_json(md).unwrap();

    assert_eq!(json["type"], "doc");
    assert_eq!(json["content"][0]["type"], "heading");
    assert_eq!(json["content"][0]["attrs"]["level"], 1);
    assert_eq!(json["content"][1]["type"], "paragraph");
}

#[test]
fn test_md_to_tiptap_task_list() {
    let md = "- [ ] unchecked\n- [x] checked";
    let json = md_to_tiptap_json(md).unwrap();

    assert_eq!(json["content"][0]["type"], "taskList");
    assert_eq!(json["content"][0]["content"][0]["type"], "taskItem");
    assert_eq!(json["content"][0]["content"][0]["attrs"]["checked"], false);
    assert_eq!(json["content"][0]["content"][1]["attrs"]["checked"], true);
}

#[test]
fn test_nested_lists_deep() {
    let json = serde_json::json!({
        "type": "doc",
        "content": [
            {
                "type": "bulletList",
                "content": [
                    {
                        "type": "listItem",
                        "content": [
                            {
                                "type": "paragraph",
                                "content": [{ "type": "text", "text": "Level 1 item 1" }]
                            },
                            {
                                "type": "bulletList",
                                "content": [
                                    {
                                        "type": "listItem",
                                        "content": [
                                            {
                                                "type": "paragraph",
                                                "content": [{ "type": "text", "text": "Level 2 item 1" }]
                                            },
                                            {
                                                "type": "bulletList",
                                                "content": [
                                                    {
                                                        "type": "listItem",
                                                        "content": [
                                                            {
                                                                "type": "paragraph",
                                                                "content": [{ "type": "text", "text": "Level 3 item 1" }]
                                                            },
                                                            {
                                                                "type": "bulletList",
                                                                "content": [
                                                                    {
                                                                        "type": "listItem",
                                                                        "content": [{
                                                                            "type": "paragraph",
                                                                            "content": [{ "type": "text", "text": "Level 4 item 1" }]
                                                                        }]
                                                                    }
                                                                ]
                                                            }
                                                        ]
                                                    },
                                                    {
                                                        "type": "listItem",
                                                        "content": [{
                                                            "type": "paragraph",
                                                            "content": [{ "type": "text", "text": "Level 3 item 2" }]
                                                        }]
                                                    }
                                                ]
                                            }
                                        ]
                                    },
                                    {
                                        "type": "listItem",
                                        "content": [{
                                            "type": "paragraph",
                                            "content": [{ "type": "text", "text": "Level 2 item 2" }]
                                        }]
                                    }
                                ]
                            }
                        ]
                    },
                    {
                        "type": "listItem",
                        "content": [{
                            "type": "paragraph",
                            "content": [{ "type": "text", "text": "Level 1 item 2" }]
                        }]
                    }
                ]
            }
        ]
    });

    insta::assert_snapshot!(to_md(json), @r"
    - Level 1 item 1
      - Level 2 item 1
        - Level 3 item 1
          - Level 4 item 1
        - Level 3 item 2
      - Level 2 item 2
    - Level 1 item 2
    ");
}

#[test]
fn test_mixed_task_and_regular_lists() {
    let json = serde_json::json!({
        "type": "doc",
        "content": [
            {
                "type": "bulletList",
                "content": [
                    {
                        "type": "listItem",
                        "content": [{
                            "type": "paragraph",
                            "content": [{ "type": "text", "text": "Regular bullet item" }]
                        }]
                    },
                    {
                        "type": "listItem",
                        "content": [
                            {
                                "type": "paragraph",
                                "content": [{ "type": "text", "text": "Another bullet" }]
                            },
                            {
                                "type": "taskList",
                                "content": [
                                    {
                                        "type": "taskItem",
                                        "attrs": { "checked": false },
                                        "content": [{
                                            "type": "paragraph",
                                            "content": [{ "type": "text", "text": "Nested task item" }]
                                        }]
                                    },
                                    {
                                        "type": "taskItem",
                                        "attrs": { "checked": true },
                                        "content": [{
                                            "type": "paragraph",
                                            "content": [{ "type": "text", "text": "Completed nested task" }]
                                        }]
                                    }
                                ]
                            }
                        ]
                    }
                ]
            },
            {
                "type": "taskList",
                "content": [
                    {
                        "type": "taskItem",
                        "attrs": { "checked": false },
                        "content": [{
                            "type": "paragraph",
                            "content": [{ "type": "text", "text": "Top-level task" }]
                        }]
                    }
                ]
            }
        ]
    });

    insta::assert_snapshot!(to_md(json), @r"
    - Regular bullet item
    - Another bullet
      - [ ] Nested task item
      - [x] Completed nested task

    * [ ] Top-level task
    ");
}

#[test]
fn test_complex_inline_formatting() {
    let json = serde_json::json!({
        "type": "doc",
        "content": [
            {
                "type": "paragraph",
                "content": [
                    { "type": "text", "text": "Text with " },
                    {
                        "type": "text",
                        "text": "bold and italic",
                        "marks": [{ "type": "bold" }, { "type": "italic" }]
                    },
                    { "type": "text", "text": " combined." }
                ]
            },
            {
                "type": "paragraph",
                "content": [
                    {
                        "type": "text",
                        "text": "Bold with ",
                        "marks": [{ "type": "bold" }]
                    },
                    {
                        "type": "text",
                        "text": "nested italic",
                        "marks": [{ "type": "bold" }, { "type": "italic" }]
                    },
                    {
                        "type": "text",
                        "text": " inside",
                        "marks": [{ "type": "bold" }]
                    },
                    { "type": "text", "text": " normal text." }
                ]
            },
            {
                "type": "paragraph",
                "content": [
                    {
                        "type": "text",
                        "text": "Bold link",
                        "marks": [
                            { "type": "bold" },
                            { "type": "link", "attrs": { "href": "https://example.com" } }
                        ]
                    },
                    { "type": "text", "text": " and " },
                    {
                        "type": "text",
                        "text": "italic code",
                        "marks": [{ "type": "italic" }, { "type": "code" }]
                    }
                ]
            }
        ]
    });

    insta::assert_snapshot!(to_md(json), @r"
    Text with ***bold and italic*** combined.

    **Bold with *nested italic* inside** normal text.

    **[Bold link](https://example.com)** and *`italic code`*
    ");
}

#[test]
fn test_links_with_special_characters() {
    let json = serde_json::json!({
        "type": "doc",
        "content": [
            {
                "type": "paragraph",
                "content": [
                    {
                        "type": "text",
                        "text": "Link with query params",
                        "marks": [{
                            "type": "link",
                            "attrs": { "href": "https://example.com/path?foo=bar&baz=qux" }
                        }]
                    }
                ]
            },
            {
                "type": "paragraph",
                "content": [
                    {
                        "type": "text",
                        "text": "Link with fragment",
                        "marks": [{
                            "type": "link",
                            "attrs": { "href": "https://example.com/page#section-1" }
                        }]
                    }
                ]
            },
            {
                "type": "paragraph",
                "content": [
                    {
                        "type": "text",
                        "text": "Link with encoded spaces",
                        "marks": [{
                            "type": "link",
                            "attrs": { "href": "https://example.com/path%20with%20spaces" }
                        }]
                    }
                ]
            },
            {
                "type": "paragraph",
                "content": [
                    {
                        "type": "text",
                        "text": "Link with title",
                        "marks": [{
                            "type": "link",
                            "attrs": {
                                "href": "https://example.com",
                                "title": "Example Site"
                            }
                        }]
                    }
                ]
            }
        ]
    });

    insta::assert_snapshot!(to_md(json), @r#"
    [Link with query params](https://example.com/path?foo=bar&baz=qux)

    [Link with fragment](https://example.com/page#section-1)

    [Link with encoded spaces](https://example.com/path%20with%20spaces)

    [Link with title](https://example.com "Example Site")
    "#);
}

#[test]
fn test_task_list_with_formatting() {
    let json = serde_json::json!({
        "type": "doc",
        "content": [
            {
                "type": "taskList",
                "content": [
                    {
                        "type": "taskItem",
                        "attrs": { "checked": false },
                        "content": [{
                            "type": "paragraph",
                            "content": [
                                { "type": "text", "text": "Task with " },
                                { "type": "text", "text": "bold", "marks": [{ "type": "bold" }] },
                                { "type": "text", "text": " text" }
                            ]
                        }]
                    },
                    {
                        "type": "taskItem",
                        "attrs": { "checked": true },
                        "content": [{
                            "type": "paragraph",
                            "content": [
                                { "type": "text", "text": "Task with " },
                                { "type": "text", "text": "italic", "marks": [{ "type": "italic" }] },
                                { "type": "text", "text": " and " },
                                { "type": "text", "text": "code", "marks": [{ "type": "code" }] }
                            ]
                        }]
                    },
                    {
                        "type": "taskItem",
                        "attrs": { "checked": false },
                        "content": [{
                            "type": "paragraph",
                            "content": [
                                { "type": "text", "text": "Task with " },
                                {
                                    "type": "text",
                                    "text": "link",
                                    "marks": [{ "type": "link", "attrs": { "href": "https://example.com" } }]
                                }
                            ]
                        }]
                    },
                    {
                        "type": "taskItem",
                        "attrs": { "checked": true },
                        "content": [{
                            "type": "paragraph",
                            "content": [
                                {
                                    "type": "text",
                                    "text": "Bold and italic task",
                                    "marks": [{ "type": "bold" }, { "type": "italic" }]
                                }
                            ]
                        }]
                    }
                ]
            }
        ]
    });

    insta::assert_snapshot!(to_md(json), @r"
    - [ ] Task with **bold** text
    - [x] Task with *italic* and `code`
    - [ ] Task with [link](https://example.com)
    - [x] ***Bold and italic task***
    ");
}

#[test]
fn test_blockquote_nesting() {
    let json = serde_json::json!({
        "type": "doc",
        "content": [
            {
                "type": "blockquote",
                "content": [
                    {
                        "type": "paragraph",
                        "content": [{ "type": "text", "text": "First level quote" }]
                    },
                    {
                        "type": "blockquote",
                        "content": [
                            {
                                "type": "paragraph",
                                "content": [{ "type": "text", "text": "Second level quote" }]
                            },
                            {
                                "type": "blockquote",
                                "content": [{
                                    "type": "paragraph",
                                    "content": [{ "type": "text", "text": "Third level quote" }]
                                }]
                            }
                        ]
                    }
                ]
            }
        ]
    });

    insta::assert_snapshot!(to_md(json), @r"
    > First level quote
    >
    > > Second level quote
    > >
    > > > Third level quote
    ");
}

#[test]
fn test_blockquote_with_formatting() {
    let json = serde_json::json!({
        "type": "doc",
        "content": [
            {
                "type": "blockquote",
                "content": [
                    {
                        "type": "paragraph",
                        "content": [
                            { "type": "text", "text": "Quote with " },
                            { "type": "text", "text": "bold", "marks": [{ "type": "bold" }] },
                            { "type": "text", "text": " and " },
                            { "type": "text", "text": "italic", "marks": [{ "type": "italic" }] },
                            { "type": "text", "text": " and " },
                            { "type": "text", "text": "code", "marks": [{ "type": "code" }] }
                        ]
                    },
                    {
                        "type": "paragraph",
                        "content": [
                            { "type": "text", "text": "Multiple paragraphs in quote" }
                        ]
                    },
                    {
                        "type": "bulletList",
                        "content": [
                            {
                                "type": "listItem",
                                "content": [{
                                    "type": "paragraph",
                                    "content": [{ "type": "text", "text": "List inside quote" }]
                                }]
                            }
                        ]
                    }
                ]
            }
        ]
    });

    insta::assert_snapshot!(to_md(json), @r"
    > Quote with **bold** and *italic* and `code`
    >
    > Multiple paragraphs in quote
    >
    > - List inside quote
    ");
}

#[test]
fn test_special_characters_in_text() {
    let json = serde_json::json!({
        "type": "doc",
        "content": [
            {
                "type": "paragraph",
                "content": [{ "type": "text", "text": "Text with emoji: 🎉 🚀 ✨" }]
            },
            {
                "type": "paragraph",
                "content": [{ "type": "text", "text": "Unicode: café, naïve, 中文, العربية" }]
            },
            {
                "type": "paragraph",
                "content": [{ "type": "text", "text": "Special chars: & < > \" ' `" }]
            },
            {
                "type": "paragraph",
                "content": [{ "type": "text", "text": "Math symbols: × ÷ ≠ ≤ ≥ ∞" }]
            },
            {
                "type": "paragraph",
                "content": [{ "type": "text", "text": "Punctuation: — – … « »" }]
            }
        ]
    });

    insta::assert_snapshot!(to_md(json), @r#"
    Text with emoji: 🎉 🚀 ✨

    Unicode: café, naïve, 中文, العربية

    Special chars: & < > " ' `

    Math symbols: × ÷ ≠ ≤ ≥ ∞

    Punctuation: — – … « »
    "#);
}

#[test]
fn test_roundtrip_basic_formatting() {
    let md = "**bold** and *italic* and `code`";
    let json = md_to_tiptap_json(md).unwrap();
    let result = to_md(json);
    assert_eq!(result.trim(), md);
}

#[test]
fn test_roundtrip_lists() {
    let md = "- Item 1\n- Item 2\n- Item 3";
    let json = md_to_tiptap_json(md).unwrap();
    let result = to_md(json);
    assert_eq!(result.trim(), md);
}

#[test]
fn test_roundtrip_task_list() {
    let md = "- [ ] Task 1\n- [x] Task 2\n- [ ] Task 3";
    let json = md_to_tiptap_json(md).unwrap();
    let result = to_md(json);
    assert_eq!(result.trim(), md);
}

#[test]
fn test_roundtrip_headings() {
    let md = "# H1\n\n## H2\n\n### H3";
    let json = md_to_tiptap_json(md).unwrap();
    let result = to_md(json);
    assert_eq!(result.trim(), md);
}

#[test]
fn test_roundtrip_blockquote() {
    let md = "> This is a quote";
    let json = md_to_tiptap_json(md).unwrap();
    let result = to_md(json);
    assert_eq!(result.trim(), md);
}

#[test]
fn test_roundtrip_code_block() {
    let md = "```rust\nfn main() {}\n```";
    let json = md_to_tiptap_json(md).unwrap();
    let result = to_md(json);
    assert_eq!(result.trim(), md);
}

#[test]
fn test_roundtrip_complex_document() {
    let md = "# Title\n\nParagraph with **bold** and *italic*.\n\n- Item 1\n- Item 2\n\n> A quote";
    let json = md_to_tiptap_json(md).unwrap();
    let result = to_md(json);
    assert_eq!(result.trim(), md);
}

#[test]
fn test_listitem_always_starts_with_paragraph() {
    let json = md_to_tiptap_json("1. Item").unwrap();
    let list_item = &json["content"][0]["content"][0];
    assert_eq!(list_item["type"], "listItem");
    assert_eq!(list_item["content"][0]["type"], "paragraph");

    let json = md_to_tiptap_json("- Item").unwrap();
    let list_item = &json["content"][0]["content"][0];
    assert_eq!(list_item["type"], "listItem");
    assert_eq!(list_item["content"][0]["type"], "paragraph");

    let json = md_to_tiptap_json("- [ ] Task").unwrap();
    let task_item = &json["content"][0]["content"][0];
    assert_eq!(task_item["type"], "taskItem");
    assert_eq!(task_item["content"][0]["type"], "paragraph");
}

#[test]
fn test_empty_listitem_has_paragraph() {
    let json = md_to_tiptap_json("1. ").unwrap();
    let list_item = &json["content"][0]["content"][0];
    assert_eq!(list_item["type"], "listItem");
    assert!(
        list_item["content"]
            .as_array()
            .map(|a| !a.is_empty())
            .unwrap_or(false)
    );
    assert_eq!(list_item["content"][0]["type"], "paragraph");
}

fn assert_schema_valid(md: &str) {
    let json = md_to_tiptap_json(md).unwrap();
    let errors = validate_tiptap_json(&json);
    assert!(
        errors.is_empty(),
        "schema validation failed for markdown:\n{md}\n\nproduced JSON:\n{json:#}\n\nerrors:\n{}",
        errors
            .iter()
            .map(|e| e.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn test_schema_valid_simple_paragraph() {
    assert_schema_valid("Hello, world!");
}

#[test]
fn test_schema_valid_heading() {
    assert_schema_valid("# Heading 1\n\n## Heading 2\n\n### Heading 3");
}

#[test]
fn test_schema_valid_bullet_list() {
    assert_schema_valid("- Item 1\n- Item 2\n- Item 3");
}

#[test]
fn test_schema_valid_ordered_list() {
    assert_schema_valid("1. First\n2. Second\n3. Third");
}

#[test]
fn test_schema_valid_task_list() {
    assert_schema_valid("- [ ] Todo\n- [x] Done");
}

#[test]
fn test_schema_valid_nested_bullet_list() {
    assert_schema_valid("- Parent\n  - Child 1\n  - Child 2\n- Another parent");
}

#[test]
fn test_schema_valid_deeply_nested_list() {
    assert_schema_valid("- Level 1\n  - Level 2\n    - Level 3\n      - Level 4");
}

#[test]
fn test_schema_valid_list_without_text_only_sublist() {
    assert_schema_valid("-\n  - Sub item");
}

#[test]
fn test_schema_valid_nested_ordered_in_bullet() {
    assert_schema_valid("- Bullet\n  1. Ordered child\n  2. Another");
}

#[test]
fn test_schema_valid_blockquote() {
    assert_schema_valid("> A quote\n>\n> Another paragraph");
}

#[test]
fn test_schema_valid_code_block() {
    assert_schema_valid("```rust\nfn main() {}\n```");
}

#[test]
fn test_schema_valid_horizontal_rule() {
    assert_schema_valid("Before\n\n---\n\nAfter");
}

#[test]
fn test_schema_valid_image() {
    assert_schema_valid("![alt](https://example.com/img.png)");
}

#[test]
fn test_schema_valid_inline_formatting() {
    assert_schema_valid("**bold** and *italic* and `code` and ~~strike~~");
}

#[test]
fn test_schema_valid_bold_wrapping_code() {
    assert_schema_valid("**`code`**");
}

#[test]
fn test_schema_valid_italic_wrapping_code() {
    assert_schema_valid("*`code`*");
}

#[test]
fn test_schema_valid_strike_wrapping_code() {
    assert_schema_valid("~~`code`~~");
}

#[test]
fn test_bold_code_produces_only_code_mark() {
    let json = md_to_tiptap_json("**`code`**").unwrap();
    let text_node = &json["content"][0]["content"][0];
    assert_eq!(text_node["type"], "text");
    assert_eq!(text_node["text"], "code");
    let marks = text_node["marks"].as_array().unwrap();
    assert_eq!(marks.len(), 1, "expected only code mark, got: {:?}", marks);
    assert_eq!(marks[0]["type"], "code");
}

#[test]
fn test_italic_code_produces_only_code_mark() {
    let json = md_to_tiptap_json("*`code`*").unwrap();
    let text_node = &json["content"][0]["content"][0];
    let marks = text_node["marks"].as_array().unwrap();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0]["type"], "code");
}

#[test]
fn test_strike_code_produces_only_code_mark() {
    let json = md_to_tiptap_json("~~`code`~~").unwrap();
    let text_node = &json["content"][0]["content"][0];
    let marks = text_node["marks"].as_array().unwrap();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0]["type"], "code");
}

#[test]
fn test_schema_valid_links() {
    assert_schema_valid("[link text](https://example.com)");
}

#[test]
fn test_schema_valid_complex_document() {
    assert_schema_valid(
        "# Title\n\n\
         Some text with **bold** and *italic*.\n\n\
         - Item 1\n  - Nested\n- Item 2\n\n\
         > A blockquote\n\n\
         ```js\nconsole.log('hi');\n```\n\n\
         ---\n\n\
         1. First\n2. Second\n\n\
         - [ ] Task 1\n- [x] Task 2\n\n\
         ![img](https://example.com/img.png)\n\n\
         Final paragraph.",
    );
}

#[test]
fn test_schema_valid_list_item_with_nested_task_list() {
    assert_schema_valid("- Parent\n  - [ ] Sub-task\n  - [x] Done sub-task");
}

#[test]
fn test_schema_valid_blockquote_with_list() {
    assert_schema_valid("> - Item in quote\n> - Another item");
}

#[test]
fn test_schema_valid_empty_list_items() {
    assert_schema_valid("- \n- \n- ");
}

#[test]
fn test_schema_valid_list_with_code_block() {
    assert_schema_valid("- Item\n\n  ```\n  code\n  ```\n\n- Next");
}

#[test]
fn test_schema_valid_multibyte_chars_no_panic() {
    let json = serde_json::json!({
        "type": "doc",
        "content": [{
            "type": "bulletList",
            "content": [
                {
                    "type": "listItem",
                    "content": [{
                        "type": "paragraph",
                        "content": [{
                            "type": "text",
                            "text": "Sad music track began playing on one side, noted aloud as \u{201C}"
                        }]
                    }]
                },
                {
                    "type": "listItem",
                    "content": [{
                        "type": "paragraph",
                        "content": [{
                            "type": "text",
                            "text": "\"Projet 'A à Z' sans supervision\"\u{00A0}"
                        }]
                    }]
                }
            ]
        }]
    });

    let result = tiptap_json_to_md(&json);
    assert!(result.is_ok(), "should not panic on multi-byte chars");
}

#[test]
fn test_mention_to_markdown() {
    let json = serde_json::json!({
        "type": "doc",
        "content": [{
            "type": "paragraph",
            "content": [
                { "type": "text", "text": "Talk to " },
                {
                    "type": "mention-@",
                    "attrs": { "id": "human-1", "type": "human", "label": "Alice" }
                },
                { "type": "text", "text": " about the project" }
            ]
        }]
    });

    let md = to_md(json);
    assert!(
        md.contains(
            r#"<mention data-id="human-1" data-type="human" data-label="Alice"></mention>"#
        )
    );
    assert!(md.contains("Talk to "));
    assert!(md.contains(" about the project"));
}

#[test]
fn test_mention_from_markdown() {
    let md = r#"Talk to <mention data-id="human-1" data-type="human" data-label="Alice"></mention> about the project"#;
    let json = md_to_tiptap_json(md).unwrap();

    let paragraph = &json["content"][0];
    assert_eq!(paragraph["type"], "paragraph");

    let content = paragraph["content"].as_array().unwrap();
    let mention = content.iter().find(|n| n["type"] == "mention-@").unwrap();
    assert_eq!(mention["attrs"]["id"], "human-1");
    assert_eq!(mention["attrs"]["type"], "human");
    assert_eq!(mention["attrs"]["label"], "Alice");
}

#[test]
fn test_mention_roundtrip() {
    let original = serde_json::json!({
        "type": "doc",
        "content": [{
            "type": "paragraph",
            "content": [
                { "type": "text", "text": "Talk to " },
                {
                    "type": "mention-@",
                    "attrs": { "id": "human-1", "type": "human", "label": "Alice" }
                },
                { "type": "text", "text": " about the project" }
            ]
        }]
    });

    let md = to_md(original);
    let restored = md_to_tiptap_json(&md).unwrap();

    let content = restored["content"][0]["content"].as_array().unwrap();
    let mention = content.iter().find(|n| n["type"] == "mention-@").unwrap();
    assert_eq!(mention["attrs"]["id"], "human-1");
    assert_eq!(mention["attrs"]["type"], "human");
    assert_eq!(mention["attrs"]["label"], "Alice");
}

#[test]
fn test_multiple_mentions_in_paragraph() {
    let json = serde_json::json!({
        "type": "doc",
        "content": [{
            "type": "paragraph",
            "content": [
                {
                    "type": "mention-@",
                    "attrs": { "id": "human-1", "type": "human", "label": "Alice" }
                },
                { "type": "text", "text": " and " },
                {
                    "type": "mention-@",
                    "attrs": { "id": "session-1", "type": "session", "label": "Meeting" }
                }
            ]
        }]
    });

    let md = to_md(json);
    assert!(md.contains(r#"data-label="Alice"#));
    assert!(md.contains(r#"data-label="Meeting"#));

    let restored = md_to_tiptap_json(&md).unwrap();
    let content = restored["content"][0]["content"].as_array().unwrap();
    let mentions: Vec<_> = content
        .iter()
        .filter(|n| n["type"] == "mention-@")
        .collect();
    assert_eq!(mentions.len(), 2);
    assert_eq!(mentions[0]["attrs"]["label"], "Alice");
    assert_eq!(mentions[1]["attrs"]["label"], "Meeting");
}

#[test]
fn test_mention_schema_validation() {
    let json = serde_json::json!({
        "type": "doc",
        "content": [{
            "type": "paragraph",
            "content": [
                { "type": "text", "text": "Hello " },
                {
                    "type": "mention-@",
                    "attrs": { "id": "human-1", "type": "human", "label": "Alice" }
                }
            ]
        }]
    });

    let errors = validate_tiptap_json(&json);
    assert!(
        errors.is_empty(),
        "mention nodes should be valid inline content: {:?}",
        errors
    );
}

#[test]
fn unicode_minus_with_markdown_punctuation_does_not_panic_or_corrupt_text() {
    let text = "−*a−*";
    let json = serde_json::json!({
        "type": "doc",
        "content": [{
            "type": "paragraph",
            "content": [{ "type": "text", "text": text }]
        }]
    });

    // `*a−*` is emphasis (`−` is Unicode punctuation), so the asterisks stay escaped.
    let md = tiptap_json_to_md(&json).unwrap();
    assert_eq!(md_to_tiptap_json(&md).unwrap(), json, "markdown:\n{md}");
}

/// JSON -> Markdown -> JSON must give back the same document; returns the Markdown.
fn roundtrip(json: serde_json::Value) -> String {
    let md = tiptap_json_to_md(&json).unwrap();
    let back = md_to_tiptap_json(&md).unwrap();
    assert_eq!(back, json, "markdown:\n{md}");
    let errors = validate_tiptap_json(&back);
    assert!(errors.is_empty(), "{errors:?}");
    md
}

fn doc(content: serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "type": "doc", "content": content })
}

fn para(content: serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "type": "paragraph", "content": content })
}

#[test]
fn note_with_strikethrough_converts() {
    let json = doc(serde_json::json!([para(serde_json::json!([
        { "type": "text", "text": "done", "marks": [{ "type": "strike" }] },
        { "type": "text", "text": " and open" }
    ]))]));

    insta::assert_snapshot!(roundtrip(json), @"~~done~~ and open");
}

#[test]
fn roundtrip_underline_and_highlight() {
    let json = doc(serde_json::json!([para(serde_json::json!([
        { "type": "text", "text": "under", "marks": [{ "type": "underline" }] },
        { "type": "text", "text": " and " },
        { "type": "text", "text": "marked", "marks": [{ "type": "bold" }, { "type": "highlight" }] },
        { "type": "text", "text": " text", "marks": [{ "type": "highlight" }] }
    ]))]));

    insta::assert_snapshot!(roundtrip(json), @"<u>under</u> and ==**marked** text==");
}

#[test]
fn roundtrip_overlapping_marks_nest() {
    let json = doc(serde_json::json!([para(serde_json::json!([
        { "type": "text", "text": "Bold with ", "marks": [{ "type": "bold" }] },
        { "type": "text", "text": "nested italic", "marks": [{ "type": "bold" }, { "type": "italic" }] },
        { "type": "text", "text": " inside", "marks": [{ "type": "bold" }] },
        { "type": "text", "text": " and " },
        { "type": "text", "text": "a link", "marks": [{ "type": "link", "attrs": { "href": "https://example.com" } }] }
    ]))]));

    insta::assert_snapshot!(roundtrip(json), @"**Bold with *nested italic* inside** and [a link](https://example.com)");
}

#[test]
fn roundtrip_literal_markup_characters() {
    let json = doc(serde_json::json!([
        para(serde_json::json!([{ "type": "text", "text": "snake_case and a * b" }])),
        para(serde_json::json!([{ "type": "text", "text": "*not italic* and ~~not struck~~" }])),
        para(serde_json::json!([{ "type": "text", "text": "a == b == c and <u>raw</u>" }])),
        para(serde_json::json!([{ "type": "text", "text": "1. not a list" }])),
        para(serde_json::json!([{ "type": "text", "text": "costs $5 or $10" }]))
    ]));

    insta::assert_snapshot!(roundtrip(json), @r#"
    snake_case and a * b

    \*not italic\* and \~\~not struck\~\~

    a =\= b =\= c and \<u>raw\</u>

    1\. not a list

    costs \$5 or \$10
    "#);
}

#[test]
fn roundtrip_empty_paragraphs() {
    let json = doc(serde_json::json!([
        { "type": "paragraph" },
        para(serde_json::json!([{ "type": "text", "text": "a" }])),
        { "type": "paragraph" },
        { "type": "paragraph" },
        para(serde_json::json!([{ "type": "text", "text": "b" }])),
        { "type": "paragraph" }
    ]));

    assert_eq!(roundtrip(json), "\na\n\n\n\nb\n\n");
}

#[test]
fn roundtrip_table() {
    let cell = |typ: &str, content: serde_json::Value| serde_json::json!({ "type": typ, "content": content });
    let json = doc(serde_json::json!([{
        "type": "table",
        "content": [
            { "type": "tableRow", "content": [
                cell("tableHeader", serde_json::json!([para(serde_json::json!([{ "type": "text", "text": "Name" }]))])),
                cell("tableHeader", serde_json::json!([para(serde_json::json!([{ "type": "text", "text": "Notes", "marks": [{ "type": "bold" }] }]))]))
            ]},
            { "type": "tableRow", "content": [
                cell("tableCell", serde_json::json!([para(serde_json::json!([{ "type": "text", "text": "a | b" }]))])),
                cell("tableCell", serde_json::json!([
                    para(serde_json::json!([
                        { "type": "text", "text": "line" },
                        { "type": "hardBreak" },
                        { "type": "text", "text": "x|y", "marks": [{ "type": "code" }] }
                    ])),
                    para(serde_json::json!([{ "type": "text", "text": "second" }]))
                ]))
            ]},
            { "type": "tableRow", "content": [
                cell("tableCell", serde_json::json!([{ "type": "paragraph" }])),
                cell("tableCell", serde_json::json!([para(serde_json::json!([{ "type": "text", "text": "end" }]))]))
            ]}
        ]
    }]));

    insta::assert_snapshot!(roundtrip(json), @r#"
    | Name | **Notes** |
    | --- | --- |
    | a \| b | line<br>`x\|y`<br><br>second |
    |  | end |
    "#);
}

#[test]
fn roundtrip_images_and_file_attachments() {
    let json = doc(serde_json::json!([
        { "type": "image", "attrs": {
            "attachmentId": "0f8b7a3e-5c1d-4e2f-9a6b-1c2d3e4f5a6b",
            "alt": "diagram",
            "title": "Flow",
            "editorWidth": 60
        }},
        { "type": "image", "attrs": { "src": "https://example.com/a.png", "editorWidth": 80 } },
        { "type": "image", "attrs": { "sharedAttachmentId": "shared-1" } },
        { "type": "fileAttachment", "attrs": {
            "attachmentId": "0f8b7a3e-5c1d-4e2f-9a6b-1c2d3e4f5a6c",
            "name": "report.pdf"
        }},
        { "type": "fileAttachment", "attrs": { "sharedAttachmentId": "shared-2", "name": "deck.key" } }
    ]));

    insta::assert_snapshot!(roundtrip(json), @r#"
    ![diagram](attachment://0f8b7a3e-5c1d-4e2f-9a6b-1c2d3e4f5a6b "char-editor-width=60|Flow")

    ![](https://example.com/a.png "char-editor-width=80")

    ![](shared-attachment://shared-1)

    [report.pdf](attachment://0f8b7a3e-5c1d-4e2f-9a6b-1c2d3e4f5a6c)

    [deck.key](shared-attachment://shared-2)
    "#);
}

#[test]
fn roundtrip_app_link_session_and_clip() {
    let json = doc(serde_json::json!([
        para(serde_json::json!([
            { "type": "text", "text": "See " },
            { "type": "appLink", "attrs": {
                "provider": "github",
                "kind": "pull",
                "url": "https://github.com/o/r/pull/12",
                "owner": "o",
                "repo": "r",
                "number": 12
            }},
            { "type": "text", "text": " with " },
            { "type": "mention-@", "attrs": { "id": "p1", "type": "human", "label": "Ann \"A\" Lee" } }
        ])),
        { "type": "session", "attrs": { "sessionId": "s1", "status": "in_progress", "checked": false },
          "content": [para(serde_json::json!([{ "type": "text", "text": "Weekly sync" }]))] },
        { "type": "session", "attrs": { "sessionId": "s2" } },
        { "type": "clip", "attrs": { "src": "https://www.youtube.com/embed/abc" } }
    ]));

    insta::assert_snapshot!(roundtrip(json), @r#"
    See <app-link data-provider="github" data-kind="pull" data-url="https://github.com/o/r/pull/12" data-owner="o" data-repo="r" data-number="12"></app-link> with <mention data-id="p1" data-type="human" data-label="Ann &quot;A&quot; Lee"></mention>

    <session data-session-id="s1" data-status="in_progress" data-checked="false">Weekly sync</session>

    <session data-session-id="s2"></session>

    <Clip src="https://www.youtube.com/embed/abc" />
    "#);
}

#[test]
fn roundtrip_task_item_identity() {
    let json = doc(serde_json::json!([{
        "type": "taskList",
        "content": [
            { "type": "taskItem",
              "attrs": { "checked": false, "status": "in_progress", "taskId": "t1", "taskItemId": "t1-item" },
              "content": [para(serde_json::json!([{ "type": "text", "text": "Ship beta" }]))] },
            { "type": "taskItem",
              "attrs": { "checked": true },
              "content": [para(serde_json::json!([{ "type": "text", "text": "Plain" }]))] }
        ]
    }]));

    insta::assert_snapshot!(roundtrip(json), @r#"
    - [ ] <task data-status="in_progress" data-task-id="t1" data-task-item-id="t1-item"></task>Ship beta
    - [x] Plain
    "#);
}

#[test]
fn roundtrip_math_and_code_info() {
    let json = doc(serde_json::json!([
        { "type": "codeBlock", "attrs": { "language": "math" },
          "content": [{ "type": "text", "text": "\\int_0^1 x\\,dx" }] },
        { "type": "codeBlock", "attrs": { "language": "rust title=\"main.rs\"" },
          "content": [{ "type": "text", "text": "fn main() {}" }] }
    ]));

    insta::assert_snapshot!(roundtrip(json), @r#"
    $$
    \int_0^1 x\,dx
    $$

    ```rust title="main.rs"
    fn main() {}
    ```
    "#);
}

#[test]
fn markdown_without_tiptap_nodes_keeps_text() {
    let md = "Inline $a*b*c$ math[^1] and <kbd>Ctrl</kbd>.\n\n[^1]: The **note**.\n\n> [!NOTE]\n> Heads up\n\n$$\nE = mc^2\n$$\n";
    let json = md_to_tiptap_json(md).unwrap();

    insta::assert_snapshot!(tiptap_json_to_md(&json).unwrap(), @r#"
    Inline \$a\*b\*c\$ math\[^1] and \<kbd>Ctrl\</kbd>.

    \[^1]: The **note**.

    > \[!NOTE]
    > Heads up

    $$
    E = mc^2
    $$
    "#);
}
