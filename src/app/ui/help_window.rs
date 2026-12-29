use crate::app::types::ViewerApp;
use eframe::egui;

const PROJECT_URL: &str = "https://github.com/MobinWeekend/Jpeg-Viewer";
const RELEASES_URL: &str = "https://github.com/MobinWeekend/Jpeg-Viewer/releases";
const INSTAGRAM_URL: &str = "https://www.instagram.com/artofweekend/";
const X_URL: &str = "https://x.com/ArtOfWeekend";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
enum HelpTab {
    #[default]
    Overview,
    Keyboard,
    Mouse,
    Tips,
    PrintingConversion,
    CargoVersions,
    About,
}

fn is_keyboard_key_token(token: &str) -> bool {
    let token = token.trim();
    if token.is_empty() {
        return false;
    }

    let normalized = token.to_ascii_lowercase();
    if matches!(
        normalized.as_str(),
        "ctrl"
            | "control"
            | "shift"
            | "alt"
            | "super"
            | "meta"
            | "win"
            | "cmd"
            | "command"
            | "option"
            | "home"
            | "end"
            | "pageup"
            | "pagedown"
            | "enter"
            | "return"
            | "space"
            | "escape"
            | "esc"
            | "delete"
            | "backspace"
            | "tab"
            | "insert"
            | "capslock"
            | "printscreen"
            | "pause"
            | "◀"
            | "▶"
            | "←"
            | "→"
            | "↑"
            | "↓"
    ) {
        return true;
    }

    if let Some(function_number) = normalized.strip_prefix('f') {
        if let Ok(number) = function_number.parse::<u8>() {
            if (1..=24).contains(&number) {
                return true;
            }
        }
    }

    // Single letters, digits, and punctuation represent physical keys too.
    token.chars().count() == 1
}

fn render_keycap(ui: &mut egui::Ui, key: &str) {
    let visuals = ui.visuals().clone();
    let fill = if visuals.widgets.inactive.bg_fill == egui::Color32::TRANSPARENT {
        visuals.faint_bg_color
    } else {
        visuals.widgets.inactive.bg_fill
    };
    let outline = visuals.widgets.noninteractive.bg_stroke;
    let foreground = visuals.text_color();
    let font_id = egui::FontId::monospace(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(key.to_owned(), font_id, foreground);

    // A single physical key must never collapse into a narrow text badge. Keep
    // all keycaps at least square; longer keys (Ctrl, Shift, F12, etc.) expand
    // horizontally only as much as their label requires.
    let desired_size = egui::vec2((galley.size().x + 10.0).max(24.0), 24.0);
    let (rect, response) = ui.allocate_exact_size(desired_size, egui::Sense::hover());
    let key_fill = if response.hovered() {
        visuals.widgets.hovered.bg_fill
    } else {
        fill
    };
    let keycap_corner_radius = crate::ui_theme::widget_corner_radius(ui.ctx());
    ui.painter()
        .rect_filled(rect, keycap_corner_radius, key_fill);
    ui.painter().rect_stroke(
        rect,
        keycap_corner_radius,
        egui::Stroke::new(outline.width.max(0.8), outline.color),
        egui::epaint::StrokeKind::Inside,
    );
    ui.painter().galley(
        egui::pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        foreground,
    );
}

fn render_shortcut_label(ui: &mut egui::Ui, shortcut: &str, key_width: f32) {
    // A bare plus is itself a shortcut key, not a combination separator.
    let contains_keycap = shortcut.trim() == "+"
        || shortcut
            .split(|character| character == '/' || character == '+')
            .any(is_keyboard_key_token);

    if !contains_keycap {
        ui.add_sized(
            [key_width, 0.0],
            egui::Label::new(
                egui::RichText::new(shortcut)
                    .strong()
                    .size(12.5)
                    .color(ui.visuals().hyperlink_color),
            )
            .wrap(),
        );
        return;
    }

    let estimated_width = shortcut
        .split(|character| character == '/' || character == '+')
        .map(str::trim)
        .map(|token| {
            let token_width = token.chars().count() as f32 * 6.8 + 8.0;
            token_width
        })
        .sum::<f32>()
        + shortcut.matches('+').count() as f32 * 7.0
        + shortcut.matches('/').count() as f32 * 7.0;
    let row_height = if estimated_width > key_width {
        40.0
    } else {
        24.0
    };

    ui.allocate_ui_with_layout(
        egui::vec2(key_width, row_height),
        egui::Layout::top_down(egui::Align::Min),
        |key_ui| {
            key_ui.spacing_mut().item_spacing.x = 2.0;
            key_ui.horizontal_wrapped(|row| {
                row.spacing_mut().item_spacing.x = 2.0;
                if shortcut.trim() == "+" {
                    render_keycap(row, "+");
                    return;
                }

                for (alternative_index, alternative) in shortcut.split('/').enumerate() {
                    if alternative_index > 0 {
                        row.label(egui::RichText::new("/").size(10.5).weak());
                    }

                    for (token_index, token) in alternative.split('+').enumerate() {
                        let token = token.trim();
                        if token.is_empty() {
                            continue;
                        }
                        if token_index > 0 {
                            row.label(egui::RichText::new("+").size(10.5).weak());
                        }
                        if is_keyboard_key_token(token) {
                            render_keycap(row, token);
                        } else {
                            row.label(egui::RichText::new(token).size(11.0).weak());
                        }
                    }
                }
            });
        },
    );
}

/// Widest comfortable line of help text, in points.
const READING_WIDTH: f32 = 720.0;
const BODY_SIZE: f32 = 14.0;

fn help_heading(ui: &mut egui::Ui, title: &str) {
    ui.add_space(14.0);
    ui.label(egui::RichText::new(title).size(16.0).strong());
    ui.add_space(6.0);
}

fn help_paragraph(ui: &mut egui::Ui, text: &str) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(text)
                .size(BODY_SIZE)
                .line_height(Some(BODY_SIZE * 1.5)),
        )
        .wrap(),
    );
}

/// A marker with wrapped text beside it, so later lines stay indented.
fn help_item(ui: &mut egui::Ui, marker: &str, text: &str) {
    ui.horizontal_top(|ui| {
        ui.add_sized(
            [18.0, BODY_SIZE * 1.5],
            egui::Label::new(
                egui::RichText::new(marker)
                    .size(BODY_SIZE)
                    .strong()
                    .color(ui.visuals().hyperlink_color),
            ),
        );
        ui.vertical(|ui| help_paragraph(ui, text));
    });
    ui.add_space(6.0);
}

fn render_help_bullet(ui: &mut egui::Ui, text: &str) {
    help_item(ui, "•", text);
}

fn help_nav_item(
    ui: &mut egui::Ui,
    active_tab: &mut HelpTab,
    tab: HelpTab,
    icon: crate::app::ui::SvgIcon,
    label: &str,
) {
    let selected = *active_tab == tab;
    let response =
        crate::ui_theme::vertical_tab(ui, label, selected, |ui, icon_rect, foreground| {
            crate::app::ui::paint_svg_icon(ui, icon_rect, icon, foreground);
        });
    if response.clicked() {
        *active_tab = tab;
    }
}

impl ViewerApp {
    pub fn render_help_window(&mut self, ctx: &egui::Context) {
        if !self.show_help_menu {
            return;
        }
        let generation = crate::app::ui::desktop_menu_bar_generation_for_help(ctx);
        let viewport_id = egui::ViewportId::from_hash_of(("jpeg_viewer_help_window", generation));
        let default_size = egui::vec2(900.0, 650.0);
        let initialized_id =
            egui::Id::unique(("jpeg_viewer_help_viewport_initialized", generation));
        let initialized = ctx.data(|data| data.get_temp::<bool>(initialized_id).unwrap_or(false));
        let mut builder = egui::ViewportBuilder::default()
            .with_app_id("com.jpegviewer.JpegViewer")
            .with_icon(crate::application_window_icon_data())
            .with_title("Help & About · JPEG Viewer")
            .with_min_inner_size([600.0, 450.0])
            .with_resizable(true)
            .with_decorations(true)
            // Help is an opaque utility window, independent of the main
            // viewer's glass/backdrop configuration.
            .with_transparent(false)
            .with_clamp_size_to_monitor_size(true);
        if !initialized {
            // Supply geometry only once so users can freely move and resize the
            // native window without the builder resetting it on the next frame.
            builder = builder
                .with_inner_size(default_size)
                .with_position(crate::app::settings_menu::centered_on_main_monitor(
                    ctx,
                    default_size,
                ))
                .with_active(true);
            ctx.data_mut(|data| data.insert_temp(initialized_id, true));
        }
        let mut close_requested = false;
        let tab_id = egui::Id::unique(("jpeg_viewer_help_tab", generation));
        let mut active_tab = ctx
            .data(|data| data.get_temp::<HelpTab>(tab_id))
            .unwrap_or_default();
        let previous_tab = active_tab;

        ctx.show_viewport_immediate(viewport_id, builder, |ui, _class| {
                let viewport_ctx = ui.ctx().clone();
                let escape = !viewport_ctx.egui_wants_keyboard_input()
                    && viewport_ctx.input(|input| input.key_pressed(egui::Key::Escape));
                if escape || viewport_ctx.input(|input| input.viewport().close_requested()) {
                    close_requested = true;
                    viewport_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }

                // Keep Help fully opaque even while the root viewport clears
                // transparently for the main window's backdrop or Pop-outs.
                let [r, g, b, _] = ui.visuals().panel_fill.to_srgba_unmultiplied();
                ui.painter().rect_filled(
                    ui.max_rect(),
                    crate::ui_theme::square_corner_radius(ui.ctx()),
                    egui::Color32::from_rgb(r, g, b),
                );

                // Give Help a consistent top and side inset. Keep the existing
                // footer/bottom spacing unchanged.
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: 16,
                        right: 16,
                        top: 16,
                        bottom: 0,
                    })
                    .show(ui, |ui| {
                        let available = ui.available_size_before_wrap();
                        let width = available.x.max(1.0);
                        let border = ui.visuals().widgets.noninteractive.bg_stroke.color;
                        let weak_text = ui.visuals().weak_text_color();

                        ui.horizontal(|header| {
                            header.spacing_mut().item_spacing.x = 10.0;
                            let (logo_rect, _) = header.allocate_exact_size(
                                egui::vec2(48.0, 48.0),
                                egui::Sense::hover(),
                            );
                            crate::app::ui::paint_application_icon(header, logo_rect);
                            header.vertical(|brand| {
                                brand.label(
                                    egui::RichText::new("JPEG Viewer")
                                        .size(16.0)
                                        .strong(),
                                );
                                brand.label(
                                    egui::RichText::new("by Mobin Sasanpour")
                                        .size(14.0)
                                );
                            });
                            header.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |meta| {
                                    egui::Frame::new()
                                        .fill(meta.visuals().faint_bg_color)
                                        .stroke(egui::Stroke::new(0.7, border))
                                        .corner_radius(crate::ui_theme::widget_corner_radius(meta.ctx()))
                                        .inner_margin(egui::Margin::symmetric(10, 4))
                                        .show(meta, |meta| {
                                            meta.label(
                                                egui::RichText::new(format!(
                                                    "v{}",
                                                    env!("CARGO_PKG_VERSION")
                                                ))
                                                .monospace()
                                                .size(12.0)
                                                .color(meta.visuals().weak_text_color()),
                                            );
                                        });
                                },
                            );
                });

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);

                // Whatever is left once the footer links have their row.
                let body_height = (ui.available_height() - 34.0).max(180.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(width, body_height),
                    egui::Layout::left_to_right(egui::Align::Min),
                    |body| {
                        let nav_width = 184.0_f32.min((body.available_width() * 0.34).max(150.0));
                        egui::Frame::new()
                            .fill(body.visuals().extreme_bg_color)
                            .stroke(egui::Stroke::new(0.7, border))
                            .corner_radius(crate::ui_theme::widget_corner_radius(body.ctx()))
                            .inner_margin(egui::Margin::same(8))
                            .show(body, |nav| {
                                // The content area is laid out horizontally;
                                // use a top-down child layout for the left nav.
                                nav.with_layout(egui::Layout::top_down(egui::Align::Min), |nav| {
                                    nav.set_min_width(nav_width);
                                    nav.set_max_width(nav_width);
                                    nav.label(egui::RichText::new("HELP & SUPPORT").small().strong().weak());
                                    nav.add_space(7.0);
                                    help_nav_item(nav, &mut active_tab, HelpTab::Overview, crate::app::ui::SvgIcon::Home, "Overview");
                                    help_nav_item(nav, &mut active_tab, HelpTab::Keyboard, crate::app::ui::SvgIcon::Input, "Keyboard");
                                    help_nav_item(nav, &mut active_tab, HelpTab::Mouse, crate::app::ui::SvgIcon::Inspect, "Mouse & touch");
                                    help_nav_item(nav, &mut active_tab, HelpTab::Tips, crate::app::ui::SvgIcon::Image, "Tips & workflows");
                                    help_nav_item(nav, &mut active_tab, HelpTab::PrintingConversion, crate::app::ui::SvgIcon::Printer, "Printing & conversion");
                                    nav.add_space(7.0);
                                    nav.separator();
                                    nav.add_space(5.0);
                                    help_nav_item(nav, &mut active_tab, HelpTab::CargoVersions, crate::app::ui::SvgIcon::SettingsFile, "Cargo versions");
                                    help_nav_item(nav, &mut active_tab, HelpTab::About, crate::app::ui::SvgIcon::AppLogo, "About JPEG Viewer");
                                });
                            });

                        body.add_space(12.0);
                        body.vertical(|content| {
                            let content_width = content.available_width();
                            content.set_min_width(content_width);
                            let (heading, subtitle) = match active_tab {
                                HelpTab::Overview => (
                                    "A focused viewer for your image library",
                                    "Browse, compare, organize, and make quick edits without leaving the viewer.",
                                ),
                                HelpTab::Keyboard => (
                                    "Keyboard shortcuts",
                                    "Quick reference for navigation, zoom, display, workspace, and file actions.",
                                ),
                                HelpTab::Mouse => (
                                    "Mouse & touch controls",
                                    "Pointer gestures for navigation, zooming, panning, and window control.",
                                ),
                                HelpTab::Tips => (
                                    "Tips & workflows",
                                    "Settings and small workflow improvements for everyday use.",
                                ),
                                HelpTab::PrintingConversion => (
                                    "Printing & batch conversion",
                                    "Build print layouts, inspect halftone output, export PDFs, and convert Masonry selections.",
                                ),
                                HelpTab::CargoVersions => (
                                    "Cargo & build versions",
                                    "The pinned Rust toolchain and resolved GUI/windowing crate versions used by this build.",
                                ),
                                HelpTab::About => (
                                    "About JPEG Viewer",
                                    "A GPU-accelerated Rust image viewer focused on a clean, responsive viewing experience.",
                                ),
                            };
                            content.label(egui::RichText::new(heading).size(22.0).strong());
                            content.label(egui::RichText::new(subtitle).size(13.5).color(weak_text));
                            content.add_space(8.0);
                            content.separator();
                            egui::ScrollArea::vertical()
                                .id_salt(("jpeg_viewer_help_content", generation, active_tab))
                                .auto_shrink([false, false])
                                .show(content, |scroll| {
                                    let width = (scroll.available_width() - 16.0).min(READING_WIDTH);
                                    scroll.vertical(|article| {
                                        article.set_width(width);
                                        article.add_space(4.0);
                                        match active_tab {
                                            HelpTab::Overview => Self::render_help_overview(article),
                                            HelpTab::Keyboard => Self::render_keyboard_help(article),
                                            HelpTab::Mouse => Self::render_mouse_help(article),
                                            HelpTab::Tips => Self::render_help_tips(article),
                                            HelpTab::PrintingConversion => Self::render_printing_conversion_help(article),
                                            HelpTab::CargoVersions => Self::render_cargo_versions(article),
                                            HelpTab::About => Self::render_about(article),
                                        }
                                        let next = match active_tab {
                                            HelpTab::Overview => Some((HelpTab::Keyboard, "Keyboard")),
                                            HelpTab::Keyboard => Some((HelpTab::Mouse, "Mouse & touch")),
                                            HelpTab::Mouse => Some((HelpTab::Tips, "Tips & workflows")),
                                            HelpTab::Tips => Some((HelpTab::PrintingConversion, "Printing & conversion")),
                                            _ => None,
                                        };
                                        if let Some((tab, label)) = next {
                                            article.add_space(16.0);
                                            if crate::app::ui::button(article, format!("Next: {label} →").as_str()).clicked() {
                                                active_tab = tab;
                                            }
                                        }
                                        article.add_space(12.0);
                                    });
                                });
                        });
                    },
                );

                ui.add_space(5.0);
                ui.horizontal(|footer| {
                    footer.label(
                        egui::RichText::new("Project")
                            .small()
                            .weak(),
                    );
                    footer.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |links| {
                            for (label, url) in [
                                ("Releases ↗", RELEASES_URL),
                                ("GitHub ↗", PROJECT_URL),
                            ] {
                                let response = links.add(
                                    egui::Button::new(
                                        egui::RichText::new(label)
                                            .size(11.5)
                                            .color(links.visuals().hyperlink_color),
                                    )
                                    .fill(egui::Color32::TRANSPARENT)
                                    .stroke(egui::Stroke::NONE),
                                );
                                if response.clicked() {
                                    open_external(url, label);
                                }
                            }
                        },
                    );
                });
                    });
                crate::app::ui::render_visibility_recovery_shield(&viewport_ctx);
            });

        if active_tab != previous_tab {
            ctx.data_mut(|data| data.insert_temp(tab_id, active_tab));
        }
        if close_requested {
            self.show_help_menu = false;
            ctx.data_mut(|data| data.remove::<bool>(initialized_id));
        }
    }

    fn render_help_overview(ui: &mut egui::Ui) {
        help_heading(ui, "Start here");
        for (number, step) in [
            "Drag an image, folder or archive (ZIP, 7z, RAR) into the window.",
            "Move between images with the arrow keys or the scroll wheel.",
            "Double-click to fit the image, and again to see it at 100%.",
            "Press F5 for Settings, and F1 to come back to this guide.",
        ]
        .iter()
        .enumerate()
        {
            help_item(ui, &format!("{}.", number + 1), step);
        }

        for (title, items) in [
            (
                "Browse",
                &[
                    "Common raster, animated, vector and camera RAW formats, including files inside archives.",
                    "Masonry galleries with folder sections, multi-select and search by name or tags.",
                    "Workspace tabs, image pop-outs and side-by-side Compare with synchronised zoom.",
                ][..],
            ),
            (
                "Organise",
                &[
                    "Browse, Queue, Favorites and Info tabs in the sidebar.",
                    "Save viewing queues as .jvq files.",
                    "Rename, move, copy, trash, locate or open files in another program.",
                ][..],
            ),
            (
                "Edit and export",
                &[
                    "Crop, rotate, flip, resize, correct perspective and adjust colour, with undo.",
                    "Print layouts, PDF export and batch conversion.",
                ][..],
            ),
            (
                "Make it yours",
                &[
                    "Desktop looks, accent colours, interface scaling and window behaviour.",
                    "Slideshow timing, transitions and motion.",
                ][..],
            ),
        ] {
            help_heading(ui, title);
            for item in items {
                render_help_bullet(ui, item);
            }
        }
    }

    fn render_about(ui: &mut egui::Ui) {
        ui.add_space(2.0);
        help_heading(ui, "Credits");
        help_paragraph(
            ui,
            "Created by Mobin Sasanpour. Built with the Rust ecosystem, eframe, and egui, alongside the image decoding and platform libraries listed in the project manifests.",
        );
        ui.add_space(10.0);
        help_heading(ui, "Project");
        help_paragraph(
            ui,
            "Source code, releases, issue tracking, and project contributions are hosted on GitHub.",
        );
        ui.add_space(7.0);
        ui.horizontal_wrapped(|ui| {
            for (label, url) in [
                ("GitHub repository ↗", PROJECT_URL),
                ("Download releases ↗", RELEASES_URL),
            ] {
                let response = ui.add(egui::Button::new(label));
                if response.clicked() {
                    open_external(url, label);
                }
            }
        });
        ui.add_space(10.0);
        help_heading(ui, "Social");
        ui.horizontal_wrapped(|ui| {
            for (label, url) in [("Instagram ↗", INSTAGRAM_URL), ("X (Twitter) ↗", X_URL)] {
                let response = ui.add(egui::Button::new(label));
                if response.clicked() {
                    open_external(url, label);
                }
            }
        });
        ui.add_space(4.0);
    }

    fn render_cargo_versions(ui: &mut egui::Ui) {
        ui.add_space(2.0);
        help_heading(ui, "Versions used by this project");
        ui.add_space(7.0);

        let rust_version = env!("JPEG_VIEWER_RUST_VERSION");
        let eframe_version = env!("JPEG_VIEWER_EFRAME_VERSION");
        let egui_version = env!("JPEG_VIEWER_EGUI_VERSION");
        let winit_version = env!("JPEG_VIEWER_WINIT_VERSION");

        egui::Frame::group(ui.style())
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.label(egui::RichText::new("Rust toolchain").strong().size(13.5));
                Self::render_version_row(ui, "Rust", rust_version, "Pinned in rust-toolchain.toml");
            });
        ui.add_space(7.0);

        egui::Frame::group(ui.style())
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new("GUI & windowing crates")
                        .strong()
                        .size(13.5),
                );
                ui.add_space(3.0);
                Self::render_version_row(ui, "eframe", eframe_version, "Resolved in Cargo.lock");
                Self::render_version_row(ui, "egui", egui_version, "Resolved in Cargo.lock");
                Self::render_version_row(ui, "winit", winit_version, "Resolved in Cargo.lock");
            });
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(
                "Rust is pinned in rust-toolchain.toml. The crate versions are resolved from Cargo.lock. Cargo itself is supplied with the Rust toolchain and is not separately pinned by this project.",
            )
            .small()
            .weak(),
        );
    }

    fn render_version_row(ui: &mut egui::Ui, name: &str, version: &str, source: &str) {
        ui.horizontal(|row| {
            row.vertical(|details| {
                details.label(egui::RichText::new(name).size(12.5).strong());
                details.label(egui::RichText::new(source).size(10.5).weak());
            });
            row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |value| {
                egui::Frame::new()
                    .fill(value.visuals().faint_bg_color)
                    .stroke(egui::Stroke::new(
                        0.7,
                        value.visuals().widgets.noninteractive.bg_stroke.color,
                    ))
                    .corner_radius(crate::ui_theme::widget_corner_radius(value.ctx()))
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(value, |value| {
                        value.label(egui::RichText::new(version).monospace().size(12.5).strong());
                    });
            });
        });
        ui.add_space(5.0);
    }

    fn render_keyboard_help(ui: &mut egui::Ui) {
        let filter_id = egui::Id::unique("help_shortcut_filter");
        let mut filter = ui
            .ctx()
            .data(|data| data.get_temp::<String>(filter_id))
            .unwrap_or_default();
        ui.add(
            egui::TextEdit::singleline(&mut filter)
                .hint_text("🔍 Filter shortcuts, e.g. zoom or Ctrl")
                .margin(egui::Margin::symmetric(10, 7))
                .desired_width(f32::INFINITY),
        );
        ui.ctx()
            .data_mut(|data| data.insert_temp(filter_id, filter.clone()));
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("Shortcuts are paused while you type in a text field.")
                .small()
                .weak(),
        );
        ui.add_space(8.0);

        let needle = filter.trim().to_lowercase();
        let mut matched = false;
        let mut group = |ui: &mut egui::Ui, title: &str, id: &str, rows: &[(&str, &str)]| {
            let rows: Vec<(&str, &str)> = rows
                .iter()
                .copied()
                .filter(|(key, description)| {
                    needle.is_empty()
                        || key.to_lowercase().contains(&needle)
                        || description.to_lowercase().contains(&needle)
                })
                .collect();
            if !rows.is_empty() {
                matched = true;
                Self::render_shortcut_group(ui, title, id, &rows);
            }
        };

        group(
            ui,
            "Navigation",
            "help_navigation",
            &[
                ("◀ / ▶", "Previous / Next image"),
                ("A / D", "Previous / Next image"),
                ("Space", "Next image"),
                ("Home", "Jump to first image"),
                ("End", "Jump to last image"),
                ("Ctrl+◀ / Ctrl+▶", "Jump to first / last image"),
            ],
        );
        group(
            ui,
            "Zoom & view",
            "help_zoom_view",
            &[
                ("+ / -", "Zoom in / Zoom out"),
                ("W / ↑", "Reset zoom to 100%"),
                ("S / ↓ / 0", "Fit image to window"),
                ("Ctrl+Alt+W", "Wrap window around the current image"),
                ("Scroll", "Navigate images; Ctrl + scroll zooms"),
                ("Double-left-click", "Fit, then switch between fit and 100%"),
            ],
        );
        group(
            ui,
            "Display & general",
            "help_display",
            &[
                ("F11 / F / Enter", "Toggle fullscreen"),
                ("F5", "Open Settings"),
                ("T / F3", "Toggle file sidebar"),
                ("F1", "Open this help window"),
                ("Escape", "Exit fullscreen / Close window"),
            ],
        );
        group(
            ui,
            "Workspace tabs",
            "help_workspace_tabs",
            &[
                ("Ctrl+PageUp / PageDown", "Switch to previous / next tab"),
                (
                    "Ctrl+Shift+PageUp / PageDown",
                    "Move active tab left / right",
                ),
                (
                    "Ctrl+Shift+Left / Right",
                    "Alternative tab-reordering shortcuts",
                ),
                ("Drag tab", "Reorder workspace tabs"),
                ("+", "Choose an image for a separate workspace tab"),
            ],
        );
        group(
            ui,
            "GIF controls",
            "help_gif",
            &[
                ("P", "Play / Pause GIF animation"),
                ("[", "Slow down GIF (0.5x speed)"),
                ("]", "Speed up GIF (2x speed)"),
                ("O", "Reset GIF speed to 1x"),
            ],
        );
        group(
            ui,
            "Slideshow",
            "help_slideshow",
            &[
                ("L", "Toggle slideshow on/off"),
                (",", "Slower speed (longer interval)"),
                (".", "Faster speed (shorter interval)"),
                (
                    "Settings",
                    "Choose interval, loop, transition, motion, and strength",
                ),
            ],
        );
        group(
            ui,
            "Collections & editing",
            "help_collections",
            &[
                ("Sidebar", "Browse List, Queue, Favorites, or Info"),
                ("Queue", "Build and save a viewing sequence as a .jvq file"),
                ("Favorites", "Keep a persistent, reorderable image list"),
                (
                    "Edit mode",
                    "Crop, rotate, flip, adjust color, undo/redo, and export",
                ),
            ],
        );
        group(
            ui,
            "File management",
            "help_file_management",
            &[
                ("Ctrl+O", "Open file dialog"),
                ("Ctrl+Shift+O", "Open folder dialog"),
                ("F2", "Rename current filesystem image"),
                ("Delete", "Move current image to trash"),
                ("Ctrl+C", "Copy the image to the clipboard"),
                ("Ctrl+F", "Search in Masonry"),
                ("Ctrl+P", "Print"),
                ("Ctrl+Shift+C", "Copy file path to clipboard"),
            ],
        );
        if !matched {
            help_paragraph(ui, "No shortcut matches that filter.");
        }
    }

    fn render_mouse_help(ui: &mut egui::Ui) {
        ui.add_space(2.0);

        Self::render_shortcut_group(
            ui,
            "Image navigation & zoom",
            "help_mouse_navigation",
            &[
                ("Scroll", "Navigate between images"),
                ("Ctrl + Scroll", "Zoom in / out"),
                ("Right Drag", "Zoom in / out"),
                (
                    "Double-click Left on image",
                    "Fit, then switch between fit and 100%",
                ),
                (
                    "Touchpad scroll",
                    "Navigate images; Ctrl + scroll zooms unless inverted in Settings",
                ),
            ],
        );
        Self::render_shortcut_group(
            ui,
            "Pointer & window",
            "help_mouse_window",
            &[
                ("Left Drag on image", "Pan image (cursor: grab / grabbing)"),
                ("Left Drag outside image", "Move window in windowed mode"),
                ("Double-click Left", "Open file dialog (on empty screen)"),
                ("Middle Click", "Toggle fullscreen"),
                (
                    "Alt + Left Drag",
                    "Move window from anywhere in the application (toggle in General settings)",
                ),
                (
                    "Shift + Left Drag",
                    "Resize the nearest window corner from anywhere in the application (toggle in General settings)",
                ),
                (
                    "Custom frame corners",
                    "Resize the window when native decorations are disabled",
                ),
            ],
        );
        Self::render_shortcut_group(
            ui,
            "Sidebar & lists",
            "help_mouse_lists",
            &[
                (
                    "Sidebar thumbnails",
                    "Select to open; drag to reorder Queue/Favorites entries",
                ),
                (
                    "Entry number",
                    "Enter a position to move the item in supported lists",
                ),
            ],
        );
    }

    fn render_help_tips(ui: &mut egui::Ui) {
        for (title, tips) in [
            (
                "Opening images",
                &[
                    "Use File → Open Folder + Subfolders to include every nested folder.",
                    "Settings → General → Input can make dropped folders include their subfolders.",
                    "Pass files on the command line: jpeg_viewer image.jpg image2.png",
                    "Run only one instance (Settings → General → Startup) sends later launches to the open window. Restart after changing it.",
                    "Use Remap missing root when the folder of a saved queue has moved.",
                ][..],
            ),
            (
                "Finding images in Masonry",
                &[
                    "Press Ctrl+F to search. Small typos are fine.",
                    "Search tags and details, for example camera:canon, rating>=4, size>2mb or landscape.",
                    "Use the Tags filter for Favorites, map data, System tags, and exclusion headers; every selected tag must match.",
                    "Put - before a term to exclude it. The ? beside the search box lists everything.",
                ][..],
            ),
            (
                "Viewing and appearance",
                &[
                    "Panning always keeps at least 20% of the image on screen.",
                    "Ctrl+Alt+W wraps the window around the current image once.",
                    "Settings → Look changes the desktop style. Blur and glass depend on your system.",
                    "Turn off native window decorations to use the custom frame and its resize edges.",
                ][..],
            ),
            (
                "Files and performance",
                &[
                    "If a file extension does not match its content, the toolbar may offer to rename it.",
                    "For high memory use with very large images, adjust the Advanced settings.",
                ][..],
            ),
        ] {
            help_heading(ui, title);
            for tip in tips {
                render_help_bullet(ui, tip);
            }
        }
    }

    fn render_printing_conversion_help(ui: &mut egui::Ui) {
        ui.add_space(2.0);
        help_heading(ui, "Print images");
        render_help_bullet(
            ui,
            "Open printing with File → Print, Ctrl+P, or Print… from an image context menu. In Masonry, use Print selected in the selection toolbar or right-click a selected tile and choose Print… to print the selection.",
        );
        render_help_bullet(
            ui,
            "The print window prepares a full-resolution, multipage layout. Choose One, Two, or Four photos per page, Contact sheet (20 per page), Custom grid, Best Fit, Masonry Grid, or Nesting.",
        );
        render_help_bullet(
            ui,
            "Best Fit groups photos into rows and cells to use page space efficiently. Masonry Grid distributes photos across a chosen number of rows or columns. Nesting packs variable-size photo cells using physical size limits and can target a maximum page count.",
        );
        render_help_bullet(
            ui,
            "Best Fit, Masonry Grid, and Nesting support automatic rotation. Their gap controls set the spacing between photos; fixed-grid layouts use the shared gap setting as well.",
        );

        ui.add_space(5.0);
        help_heading(ui, "Paper, margins & physical size");
        render_help_bullet(
            ui,
            "Choose A3, A4, A5, B5, US Letter, US Legal, Tabloid, Photo 4 × 6, Photo 5 × 7, or custom paper dimensions. Orientation is selected as Portrait or Landscape.",
        );
        render_help_bullet(
            ui,
            "The measurement selector switches paper dimensions, margins, gaps, and photo physical sizes between millimetres and inches. Borderless / full-bleed layout uses the entire page area; the printer and selected media must also support borderless output or hardware margins can clip the edges.",
        );
        render_help_bullet(
            ui,
            "Actual size for all photos places source pixels at the selected Output DPI (300 DPI by default). Change the switch and press Set. Per-photo physical sizing also has a Set button; dimensions can be locked to the source aspect ratio.",
        );
        render_help_bullet(
            ui,
            "Allow upscaling to fit enlarges small photos. Fill each photo cell completely (crop overflow) covers the cell and crops excess image content while keeping page margins and photo gaps. Position controls choose which part of a cropped image remains visible.",
        );
        render_help_bullet(
            ui,
            "Nesting can use minimum and maximum physical photo sizes and a maximum page count. If the requested page count cannot be met without violating the minimum size, the preview warns and keeps all photos. Actual Size takes precedence over Nesting size and page-limit scaling; the printable page area still constrains oversized cells.",
        );

        ui.add_space(5.0);
        help_heading(ui, "Colour, halftone & output");
        render_help_bullet(
            ui,
            "Brightness and contrast can apply to the whole document or only the selected photo. Grayscale is independent of Halftone AM screen: colour mode simulates separate C, M, Y, and K screens, while grayscale mode uses a single K screen.",
        );
        render_help_bullet(
            ui,
            "Choose Round, Square, Diamond, or Line dots. Screen cell spacing is measured in printer dots (3–128), not millimetres; the approximate lines-per-inch value depends on Output DPI. Click a photo in the preview to inspect a magnified 64 × 64 output-pixel halftone sample.",
        );
        render_help_bullet(
            ui,
            "The halftone proof is an RGB-simulated AM screen, not calibrated CMYK plate separation or a press-certified proof. For commercial production, use the print provider's RIP and ICC profile and agree on screen ruling, angles, dot shape, and dot-gain compensation.",
        );
        render_help_bullet(
            ui,
            "Output DPI is configurable from 72 to 1200. Non-halftone pages use JPEG with adjustable quality; halftone pages use lossless PNG to preserve dot edges. Choose Print… for the system print interface or Save as PDF… for a multipage PDF. For Actual Size, use matching paper and 100% / Actual Size scaling in the system print dialog.",
        );

        ui.add_space(8.0);
        ui.separator();
        help_heading(ui, "Batch convert from masonry");
        render_help_bullet(
            ui,
            "Open Masonry and enter selection mode with Select or Ctrl-click a tile. Select all adds every image matching the current search and extension filters; Invert selection toggles only those filtered images. Existing selections outside the active filters are preserved.",
        );
        Self::render_shortcut_group(
            ui,
            "Masonry selection shortcuts",
            "help_masonry_batch_selection",
            &[
                ("Ctrl+A", "Select all images matching the current filters"),
                ("Ctrl+I", "Invert selection within the current filters"),
                ("Right-click", "Open the image context menu"),
            ],
        );
        render_help_bullet(
            ui,
            "Right-click a selected tile and choose Batch Convert… to convert the selection. If the clicked tile is not selected, the dialog starts with that image only. You can include or exclude individual files before starting.",
        );
        render_help_bullet(
            ui,
            "Available formats are PNG, JPEG, WebP, TIFF, BMP, TGA, and QOI. JPEG has a quality control. Maximum width and height can be enabled independently; limits preserve aspect ratio and do not enlarge images that are already smaller.",
        );
        render_help_bullet(
            ui,
            "Choose 1–32 worker threads. Each worker converts one file at a time; active workers are capped by the number of selected files. More workers may improve throughput but increase memory use.",
        );
        render_help_bullet(
            ui,
            "Save beside each source, into one chosen target folder, or into a named subfolder beside each source. Archive entries are exported beside their containing archive. Existing files are never overwritten; conflicts receive a numbered suffix.",
        );
        render_help_bullet(
            ui,
            "Generated names include the conversion format, such as photo_topng.png. If the dimensions were limited, the resulting size is included, such as photo_topng_limited-1920x1080.png. Animated images are converted from their first decoded frame; keep the conversion window open until the batch finishes.",
        );
    }

    fn render_shortcut_group(ui: &mut egui::Ui, title: &str, id: &str, rows: &[(&str, &str)]) {
        egui::Frame::group(ui.style())
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new(title).strong().size(15.0));
                ui.add_space(8.0);
                let key_width = (ui.available_width() * 0.42).clamp(112.0, 220.0);
                egui::Grid::new(id)
                    .num_columns(2)
                    .spacing([14.0, 8.0])
                    .show(ui, |ui| {
                        for (key, description) in rows {
                            render_shortcut_label(ui, key, key_width);
                            ui.add(
                                egui::Label::new(egui::RichText::new(*description).size(13.5))
                                    .wrap(),
                            );
                            ui.end_row();
                        }
                    });
            });
        ui.add_space(10.0);
    }

    pub fn toggle_help_menu(&mut self, ctx: &egui::Context) {
        if self.show_help_menu {
            let generation = crate::app::ui::desktop_menu_bar_generation_for_help(ctx);
            let id = egui::ViewportId::from_hash_of(("jpeg_viewer_help_window", generation));
            ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Focus);
            ctx.request_repaint();
            return;
        }
        crate::app::ui::bump_help_window_generation(ctx);
        self.show_help_menu = true;
        ctx.request_repaint();
    }
}

fn open_external(url: &str, label: &str) {
    if let Err(error) = open::that(url) {
        eprintln!("Could not open {label}: {error}");
    }
}
