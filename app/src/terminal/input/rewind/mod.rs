// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG; translated its hints.

//! Inline menu for selecting rewind points in a conversation.
//! Used by the `/rewind` slash command to let users select which point to rewind to.

mod data_source;
mod search_item;
mod view;

pub use data_source::SelectRewindPoint;
pub use view::{RewindMenuEvent, RewindMenuView};
use warpui::keymap::Keystroke;

use crate::terminal::input::inline_menu::{
    InlineMenuAction, InlineMenuMessageArgs, InlineMenuType, default_navigation_message_items,
};
use crate::terminal::input::message_bar::{Message, MessageItem};

impl InlineMenuAction for SelectRewindPoint {
    const MENU_TYPE: InlineMenuType = InlineMenuType::RewindMenu;

    fn produce_inline_menu_message<T>(args: InlineMenuMessageArgs<'_, Self, T>) -> Option<Message> {
        let mut items = vec![
            MessageItem::keystroke(Keystroke {
                key: "enter".to_owned(),
                ..Default::default()
            }),
            MessageItem::text(crate::t!("terminal-message-to-rewind")),
        ];

        items.extend(default_navigation_message_items(&args));
        Some(Message::new(items))
    }
}
