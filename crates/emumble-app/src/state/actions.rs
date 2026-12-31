//! UI actions dispatched from pure Rune views and tests into [`AppState`].

mod action;
mod bookmarks;
mod chat;
mod chat_image;
mod dispatch;
mod helpers;
mod image_viewer;
mod layout;
mod notifications;
mod panels;
mod settings;
mod stage;
mod tree;
mod wizard;

pub use action::UiAction;

use super::AppState;
