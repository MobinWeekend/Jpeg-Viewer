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
        (NextImage, vec![plain(ArrowRight), plain(D)]),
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
        (ToggleGifPlay, vec![plain(Space)]),
        (GifSpeedHalf, vec![plain(OpenBracket)]),
        (GifSpeedUp, vec![plain(CloseBracket)]),
        (GifSpeedReset, vec![plain(P)]),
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
    ctx.input(|input| {
        for (command, bindings) in &bindings.keyboard {
            if bindings.iter().any(|binding| binding.matches(input)) {
                commands.push(*command);
            }
        }
    });
    commands
}
