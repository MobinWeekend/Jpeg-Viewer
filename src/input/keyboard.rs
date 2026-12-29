//! Keyboard shortcut defaults and command dispatch.

use eframe::egui;
use std::collections::HashMap;

use super::shortcuts::{InputBindings, KeyBinding, ViewerCommand};

pub(super) fn default_bindings() -> HashMap<ViewerCommand, Vec<KeyBinding>> {
    use ViewerCommand::*;
    use egui::Key::*;

    let plain = KeyBinding::plain;
    let ctrl = KeyBinding::ctrl;
    let ctrl_shift = KeyBinding::ctrl_shift;
    let ctrl_alt_shift = KeyBinding::ctrl_alt_shift;

    HashMap::from([
        (Settings, vec![plain(F5)]),
        (HelpWindow, vec![plain(F1)]),
        (NextImage, vec![plain(ArrowRight), plain(D), plain(Space)]),
        (PreviousImage, vec![plain(ArrowLeft), plain(A)]),
        (ZoomIn, vec![plain(Plus)]),
        (ZoomOut, vec![plain(Minus)]),
        (ResetZoom, vec![plain(W), plain(ArrowUp)]),
        (MakeFit, vec![plain(S), plain(ArrowDown), plain(Num0)]),
        (
            WrapWindowToImage,
            vec![KeyBinding {
                key: W,
                ctrl: Some(true),
                shift: Some(false),
                alt: Some(true),
            }],
        ),
        (OpenFile, vec![ctrl(O)]),
        (Print, vec![ctrl(P)]),
        (OpenFolder, vec![ctrl_shift(O)]),
        (OpenFolderTree, vec![ctrl_alt_shift(O)]),
        (ToggleFullscreen, vec![plain(F11), plain(Enter), plain(F)]),
        (ToggleGifPlay, vec![plain(P)]),
        (GifSpeedHalf, vec![plain(OpenBracket)]),
        (GifSpeedUp, vec![plain(CloseBracket)]),
        (GifSpeedReset, vec![plain(O)]),
        (ToggleSlideshow, vec![plain(L)]),
        (SlideshowSpeedUp, vec![plain(Period)]),
        (SlideshowSpeedDown, vec![plain(Comma)]),
        (CopyPath, vec![ctrl_shift(C)]),
        (CopyImage, vec![ctrl(C)]),
        (JumpToFirst, vec![plain(Home), ctrl(ArrowLeft), ctrl(A)]),
        (JumpToLast, vec![plain(End), ctrl(ArrowRight), ctrl(D)]),
        (ShowFileSidebar, vec![plain(T), plain(F3)]),
        (ToggleCompact, vec![plain(F4)]),
    ])
}

pub fn handle_keyboard(ctx: &egui::Context, bindings: &InputBindings) -> Vec<ViewerCommand> {
    if ctx.egui_wants_keyboard_input() {
        return Vec::new();
    }

    let mut commands = Vec::new();
    // Selected label text keeps the normal "copy text" behaviour.
    let text_selected = ctx
        .plugin::<egui::text_selection::LabelSelectionState>()
        .lock()
        .has_selection();
    ctx.input(|input| {
        // egui reports Ctrl+C (and Ctrl+Shift+C) as a copy event instead of a
        // key press, so the key bindings below never see them.
        let copy_requested = input
            .events
            .iter()
            .any(|event| matches!(event, egui::Event::Copy));
        if copy_requested && !text_selected {
            commands.push(if input.modifiers.shift {
                ViewerCommand::CopyPath
            } else {
                ViewerCommand::CopyImage
            });
        }
        for (command, bindings) in &bindings.keyboard {
            if bindings.iter().any(|binding| binding.matches(input)) {
                commands.push(*command);
            }
        }
    });
    commands
}


#[cfg(test)]
mod tests {
    use super::default_bindings;
    use crate::input::shortcuts::ViewerCommand;
    use eframe::egui::Key;

    #[test]
    fn navigation_and_gif_shortcuts_use_the_requested_keys() {
        let bindings = default_bindings();
        let key_for = |command| {
            bindings
                .get(&command)
                .and_then(|keys| keys.first())
                .map(|binding| binding.key)
        };

        assert!(bindings[&ViewerCommand::NextImage]
            .iter()
            .any(|binding| binding.key == Key::Space));
        assert_eq!(key_for(ViewerCommand::ToggleGifPlay), Some(Key::P));
        assert_eq!(key_for(ViewerCommand::GifSpeedReset), Some(Key::O));
        assert!(!bindings[&ViewerCommand::GifSpeedReset]
            .iter()
            .any(|binding| binding.key == Key::P));
    }
}
