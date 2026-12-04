//! JS equivalent: https://github.com/syntax-tree/mdast-util-gfm-strikethrough/blob/main/lib/index.js

use super::Handle;
use crate::{
    construct_name::ConstructName,
    state::{Info, State},
};
use alloc::format;
use markdown::{
    mdast::{Delete, Node},
    message::Message,
};

impl Handle for Delete {
    fn handle(
        &self,
        state: &mut State,
        info: &Info,
        _parent: Option<&Node>,
        node: &Node,
    ) -> Result<alloc::string::String, Message> {
        state.enter(ConstructName::Strikethrough);
        let value = format!("~~{}~~", state.container_phrasing(node, info)?);
        state.exit();
        Ok(value)
    }
}

pub fn peek_delete() -> char {
    '~'
}
