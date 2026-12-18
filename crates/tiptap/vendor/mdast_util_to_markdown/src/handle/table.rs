//! JS equivalent: https://github.com/syntax-tree/mdast-util-gfm-table/blob/main/lib/index.js
//!
//! Rows are written without column padding (`| a | b |`), matching the web
//! editor's serializer, so converted notes diff cleanly between clients.

use super::Handle;
use crate::{
    construct_name::ConstructName,
    state::{Info, State},
};
use alloc::{string::String, vec::Vec};
use markdown::{
    mdast::{AlignKind, Node, Table, TableCell, TableRow},
    message::Message,
};

impl Handle for Table {
    fn handle(
        &self,
        state: &mut State,
        _info: &Info,
        _parent: Option<&Node>,
        _node: &Node,
    ) -> Result<alloc::string::String, Message> {
        state.enter(ConstructName::Table);
        let mut rows = Vec::with_capacity(self.children.len());
        for row in &self.children {
            if let Node::TableRow(table_row) = row {
                rows.push(row_cells(table_row, state)?);
            }
        }
        state.exit();

        if rows.is_empty() {
            return Ok(String::new());
        }

        // GFM needs every row to have as many cells as the delimiter row.
        let columns = rows
            .iter()
            .map(Vec::len)
            .chain([self.align.len(), 1])
            .max()
            .unwrap_or(1);

        let mut value = String::new();
        for (index, cells) in rows.iter_mut().enumerate() {
            cells.resize(columns, String::new());
            if index > 0 {
                value.push('\n');
            }
            value.push_str(&row_line(cells));
            if index == 0 {
                value.push('\n');
                let delimiters: Vec<String> = (0..columns)
                    .map(|column| {
                        String::from(match self.align.get(column) {
                            Some(AlignKind::Left) => ":--",
                            Some(AlignKind::Right) => "--:",
                            Some(AlignKind::Center) => ":-:",
                            _ => "---",
                        })
                    })
                    .collect();
                value.push_str(&row_line(&delimiters));
            }
        }

        Ok(value)
    }
}

impl Handle for TableRow {
    fn handle(
        &self,
        state: &mut State,
        _info: &Info,
        _parent: Option<&Node>,
        _node: &Node,
    ) -> Result<alloc::string::String, Message> {
        Ok(row_line(&row_cells(self, state)?))
    }
}

impl Handle for TableCell {
    fn handle(
        &self,
        state: &mut State,
        _info: &Info,
        _parent: Option<&Node>,
        node: &Node,
    ) -> Result<alloc::string::String, Message> {
        state.enter(ConstructName::TableCell);
        state.enter(ConstructName::Phrasing);
        let value = state.container_phrasing(node, &Info::new(" ", " "));
        state.exit();
        state.exit();
        value
    }
}

fn row_cells(row: &TableRow, state: &mut State) -> Result<Vec<String>, Message> {
    state.enter(ConstructName::TableRow);
    let mut cells = Vec::with_capacity(row.children.len());
    for cell in &row.children {
        cells.push(state.handle(cell, &Info::new(" ", " "), None)?);
    }
    state.exit();
    Ok(cells)
}

fn row_line(cells: &[String]) -> String {
    let mut line = String::from("|");
    for cell in cells {
        line.push(' ');
        line.push_str(cell);
        line.push_str(" |");
    }
    line
}
