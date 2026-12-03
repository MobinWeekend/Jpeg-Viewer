pub(in crate::app::queues) mod layout;
mod sidebar;
mod thumbnail_card;

pub(super) use layout::{COMPACT_ENTRY_SIZE_THRESHOLD, GAP, entry_card_height, fit_cards};
