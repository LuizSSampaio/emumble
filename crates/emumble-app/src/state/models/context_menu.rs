//! Floating and Rune pop-up context menu targets and state models.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

use emumble_core::{IdentityId, ServerId};
use rune::PopupMenuRequest;

use super::chat::ChatTab;

const MAX_CACHED_POPUP_MENUS: usize = 16;

static NEXT_POPUP_MENU_TOKEN: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static POPUP_MENUS: RefCell<BTreeMap<u64, PopupMenuRequest>> = const { RefCell::new(BTreeMap::new()) };
}

/// Read-only summary cards that expose copy-summary context menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SummaryCardKind {
    Audio,
    Mumble,
    Vdo,
}

/// Target surface that opened the app-managed floating context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextTarget {
    User(u32),
    Channel(u32),
    ChannelTree,
    ChatTab(ChatTab),
    ChatArea,
    ChatMessage(usize),
    StreamCard(String),
    VideoTile(String),
    VideoStage,
    ServerStatus,
    StatusBar,
    Notification(usize),
    Toast(u64),
    Bookmark(ServerId),
    BookmarkCredential {
        id: ServerId,
        index: usize,
    },
    TofuCert,
    Identity(IdentityId),
    BanEntry(usize),
    ColorScheme {
        id: String,
        builtin: bool,
    },
    ExternalLink {
        label: String,
        url: String,
    },
    CopyableValue {
        label: String,
        value: String,
    },
    LayoutTab {
        split_id: String,
        index: usize,
        panel_id: String,
    },
    SummaryCard(SummaryCardKind),
}

/// Open right-click context menu target and pointer anchor in window points.
#[derive(Clone, Debug, PartialEq)]
pub struct ContextMenuState {
    pub target: ContextTarget,
    pub position: [f32; 2],
}

impl ContextMenuState {
    pub fn new(target: ContextTarget, position: [f32; 2]) -> Self {
        Self {
            target,
            position: [finite_position(position[0]), finite_position(position[1])],
        }
    }
}

impl Eq for ContextMenuState {}

fn finite_position(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

/// `Send`-safe handle to an active Rune in-window pop-up menu request stored on the UI thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PopupMenuState {
    token: u64,
}

impl PopupMenuState {
    pub fn new(request: PopupMenuRequest) -> Self {
        let token = NEXT_POPUP_MENU_TOKEN.fetch_add(1, Ordering::Relaxed);
        POPUP_MENUS.with(|cell| {
            let mut map = cell.borrow_mut();
            map.retain(|_, req| req.is_open());
            while map.len() >= MAX_CACHED_POPUP_MENUS {
                if let Some(oldest) = map.keys().next().copied() {
                    map.remove(&oldest);
                }
            }
            map.insert(token, request);
        });
        Self { token }
    }

    pub fn request(&self) -> Option<PopupMenuRequest> {
        POPUP_MENUS.with(|cell| {
            let mut map = cell.borrow_mut();
            match map.get(&self.token) {
                Some(req) if req.is_open() => Some(req.clone()),
                Some(_) => {
                    map.remove(&self.token);
                    None
                }
                None => None,
            }
        })
    }

    pub fn is_open(&self) -> bool {
        self.request().is_some()
    }

    pub fn discard(self) {
        POPUP_MENUS.with(|cell| {
            cell.borrow_mut().remove(&self.token);
        });
    }
}
