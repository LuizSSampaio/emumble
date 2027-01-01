//! Plain-text clipboard output for chat message selections.

use rune::{SelectedText, TextSelection};

#[derive(Clone, Copy)]
enum Slot {
    Sender,
    Line { message: usize, block: usize },
}

impl Slot {
    fn same_line(self, other: Self) -> bool {
        matches!(
            (self, other),
            (
                Self::Line {
                    message: first_message,
                    block: first_block,
                },
                Self::Line {
                    message: second_message,
                    block: second_block,
                },
            ) if first_message == second_message && first_block == second_block
        )
    }
}

pub(super) fn copy_message_text(selection: &TextSelection) -> Option<String> {
    let mut out = String::new();
    let mut previous: Option<Slot> = None;
    for text in selection.texts().iter().filter(|text| text.is_selected()) {
        let slot = slot_for(text)?;
        if previous.is_some_and(|previous| !previous.same_line(slot)) {
            out.push('\n');
        }
        out.push_str(text.text());
        previous = Some(slot);
    }
    (!out.is_empty()).then_some(out)
}

fn slot_for(text: &SelectedText) -> Option<Slot> {
    let parts: Vec<&str> = text.key()?.split('-').collect();
    match parts.as_slice() {
        ["chat", "message", "sender", _] => Some(Slot::Sender),
        ["chat", "span", message, block, ..] | ["chat", "block", "text", message, block] => {
            Some(Slot::Line {
                message: message.parse().ok()?,
                block: block.parse().ok()?,
            })
        }
        _ => None,
    }
}
