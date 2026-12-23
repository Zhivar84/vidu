use crate::media::{classify_source, display_title, MediaKind};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RepeatMode {
    #[default]
    Off,
    One,
    All,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    pub fn label_fa(self) -> &'static str {
        match self {
            Self::Off => "تکرار: خاموش",
            Self::All => "تکرار: همه",
            Self::One => "تکرار: یکی",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistItem {
    pub id: u64,
    pub source: String,
    pub title: String,
    pub kind: MediaKind,
}

impl PlaylistItem {
    pub fn new(id: u64, source: impl Into<String>) -> Self {
        let source = source.into();
        let title = display_title(&source);
        let kind = classify_source(&source);
        Self {
            id,
            source,
            title,
            kind,
        }
    }
}

/// Compact, bounded playlist store designed to stay tiny in RAM.
#[derive(Debug, Clone, Default)]
pub struct Playlist {
    items: Vec<PlaylistItem>,
    current: Option<usize>,
    next_id: u64,
    pub repeat: RepeatMode,
    max_items: usize,
}

impl Playlist {
    pub const DEFAULT_MAX_ITEMS: usize = 2_000;

    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            current: None,
            next_id: 1,
            repeat: RepeatMode::Off,
            max_items: Self::DEFAULT_MAX_ITEMS,
        }
    }

    pub fn with_max_items(max_items: usize) -> Self {
        Self {
            max_items: max_items.max(1),
            ..Self::new()
        }
    }

    pub fn items(&self) -> &[PlaylistItem] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn current_index(&self) -> Option<usize> {
        self.current
    }

    pub fn current_item(&self) -> Option<&PlaylistItem> {
        self.current.and_then(|idx| self.items.get(idx))
    }

    /// Appends a playable item, returning its playlist index.
    pub fn push(&mut self, source: impl Into<String>) -> usize {
        if self.items.len() >= self.max_items {
            self.items.remove(0);
            if let Some(idx) = self.current {
                self.current = idx.checked_sub(1);
            }
        }
        let item = PlaylistItem::new(self.next_id, source);
        self.next_id = self.next_id.wrapping_add(1);
        self.items.push(item);
        let idx = self.items.len() - 1;
        if self.current.is_none() {
            self.current = Some(idx);
        }
        idx
    }

    /// Replaces the current playlist with a single item and selects index 0.
    pub fn replace_single(&mut self, source: impl Into<String>) -> &PlaylistItem {
        self.items.clear();
        self.items.push(PlaylistItem::new(self.next_id, source));
        self.next_id = self.next_id.wrapping_add(1);
        self.current = Some(0);
        &self.items[0]
    }

    pub fn select(&mut self, index: usize) -> Option<&PlaylistItem> {
        if index < self.items.len() {
            self.current = Some(index);
            self.items.get(index)
        } else {
            None
        }
    }

    pub fn remove(&mut self, index: usize) -> Option<PlaylistItem> {
        if index >= self.items.len() {
            return None;
        }
        let removed = self.items.remove(index);
        self.current = match self.current {
            Some(_) if self.items.is_empty() => None,
            Some(cur) if index < cur => Some(cur - 1),
            Some(cur) if index == cur => Some(cur.min(self.items.len() - 1)),
            other => other,
        };
        Some(removed)
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.current = None;
    }

    /// Advances to the next item respecting [`RepeatMode`].
    pub fn advance_next(&mut self, natural_eof: bool) -> Option<&PlaylistItem> {
        if self.items.is_empty() {
            return None;
        }
        let cur = self.current.unwrap_or(0);
        let next = if natural_eof && self.repeat == RepeatMode::One {
            cur
        } else if cur + 1 < self.items.len() {
            cur + 1
        } else if self.repeat == RepeatMode::All || (!natural_eof && self.repeat == RepeatMode::One) {
            0
        } else {
            return None;
        };
        self.current = Some(next);
        self.items.get(next)
    }

    pub fn advance_prev(&mut self) -> Option<&PlaylistItem> {
        if self.items.is_empty() {
            return None;
        }
        let cur = self.current.unwrap_or(0);
        let prev = if cur > 0 {
            cur - 1
        } else if self.repeat == RepeatMode::All {
            self.items.len() - 1
        } else {
            0
        };
        self.current = Some(prev);
        self.items.get(prev)
    }
}
