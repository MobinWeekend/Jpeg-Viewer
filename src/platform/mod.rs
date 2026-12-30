//! Operating-system integration that is independent of the visual theme.

pub mod file_icons;
pub mod instance;
pub mod monitors;
pub mod notice_sound;
pub mod power;

pub mod thumbnails;

#[cfg(target_os = "linux")]
pub mod linux_thumbnails;

// Linux native-window pointer-release recovery for Wayland and KDE X11.
#[cfg(target_os = "linux")]
pub mod linux_pointer_recovery;

pub mod pointer;
