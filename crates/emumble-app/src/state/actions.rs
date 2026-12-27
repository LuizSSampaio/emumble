//! UI actions dispatched from pure Rune views and tests into [`AppState`].

mod action;
mod bookmarks;
mod chat;
mod dispatch;
mod helpers;
mod panels;
mod settings;
mod stage;
mod tree;

pub use action::UiAction;

use super::AppState;
