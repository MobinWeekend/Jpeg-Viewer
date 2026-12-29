// Overlay visibility management
use crate::app::types::ViewerApp;
use eframe::egui;
use std::time::Duration;

pub fn update_overlay_visibility(app: &mut ViewerApp, ctx: &egui::Context) {
    // Fullscreen is an intentional immersive view, but controls must remain reachable.
    // The desktop menu bar hides independently in fullscreen; navigation remains visible.
    /*
       if ctx.input(|input| input.viewport().fullscreen.unwrap_or(false)) {
           set_visible(app, ctx, true);
           ctx.set_cursor_icon(egui::CursorIcon::Default);
           return;
       }
    */
    // Masonry and Compare are working surfaces rather than immersive views:
    // their controls stay up in fullscreen and regardless of auto-hide.
    use crate::app::workspace::WorkspaceTabKind;
    if matches!(
        app.workspace.active_kind(),
        WorkspaceTabKind::Masonry | WorkspaceTabKind::Compare
    ) {
        set_visible(app, ctx, true);
        ctx.set_cursor_icon(egui::CursorIcon::Default);
        return;
    }

    if app.image_entries.is_empty() {
        return;
    }

    let settings = app.settings_manager.get().clone();
    if !crate::ui_theme::navigation_auto_hide_enabled(&settings, ctx) {
        set_visible(app, ctx, true);
        ctx.set_cursor_icon(egui::CursorIcon::Default);
        return;
    }

    // A context menu is part of the current interaction. Keep the navigation UI
    // visible for as long as the popup is open, even after the auto-hide timeout
    // expires or the pointer moves outside the main window to use the menu.
    // Reading pixel values means holding the pointer still, so the channel
    // inspector stays up (with a visible cursor) until it is closed.
    if egui::Popup::is_any_open(ctx) || app.inspect_mode {
        set_visible(app, ctx, true);
        ctx.set_cursor_icon(egui::CursorIcon::Default);
        return;
    }

    let (window_focused, mouse_over_window) = ctx.input(|i| {
        (
            i.viewport().focused.unwrap_or(false),
            i.pointer.hover_pos().is_some(),
        )
    });

    if !window_focused || !mouse_over_window {
        set_visible(app, ctx, false);
        ctx.set_cursor_icon(egui::CursorIcon::Default);
        return;
    }

    // Never hide controls from under the pointer. Toolbars, menus and floating
    // buttons live in layers above the background picture and panels.
    let over_controls = ctx
        .input(|input| input.pointer.hover_pos())
        .and_then(|pointer| ctx.layer_id_at(pointer))
        .is_some_and(|layer| layer.order != egui::Order::Background);
    if over_controls {
        set_visible(app, ctx, true);
        return;
    }

    let elapsed = app.last_interaction_time.elapsed();
    let hide_delay = Duration::from_millis(settings.navigation_ui_auto_hide_ms.clamp(500, 5000));

    // Hover alone is not activity: the previous implementation kept the toolbar
    // visible forever when the pointer was parked over one of its own controls.
    // Real pointer/key input refreshes last_interaction_time through the frame input tracker.
    let should_hide = !app.hamburger_menu_open && elapsed >= hide_delay;

    if should_hide {
        set_visible(app, ctx, false);
        // The pointer only disappears over the picture itself. Masonry and Home
        // are for pointing at things, and the sidebars lie outside the central view.
        let over_picture = !app.is_home_surface_active()
            && app.workspace.active_kind() != crate::app::workspace::WorkspaceTabKind::Masonry
            && ctx
                .input(|input| input.pointer.hover_pos())
                .is_some_and(|pointer| app.central_panel_rect.contains(pointer));
        ctx.set_cursor_icon(if over_picture {
            egui::CursorIcon::None
        } else {
            egui::CursorIcon::Default
        });
    } else {
        set_visible(app, ctx, true);
        ctx.set_cursor_icon(egui::CursorIcon::Default);
    }
}

pub fn set_visible(app: &mut ViewerApp, ctx: &egui::Context, visible: bool) {
    if app.overlay_visible != visible {
        app.overlay_visible = visible;
        ctx.request_repaint();
    }
}
