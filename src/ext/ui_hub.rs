//! Redesigned Extensions Hub UI:
//! - Browse, search, toggle, launch, and configure all 7 native Rust built-in extensions.
//! - Manage imported VS Code `.vsix` / unpacked JSON color themes and snippets.

use eframe::egui::{self, Color32, Margin, Sense, Stroke, Ui, Vec2};

use crate::app::{Activity, OxideApp};
use crate::ext::ui_shared::{
    badge_pill, card_border, card_fill, empty_state, filter_chip, hairline, icon_btn, pill_button,
    search_input, segmented_tabs, toggle_switch, with_alpha,
};
use crate::ext::{ExtensionId, WorkbenchView};
use crate::icons::{self, ci};
use crate::theme::Theme;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum HubFilter {
    #[default]
    All,
    Builtin,
    Enabled,
    Vsix,
}

pub fn show_hub(app: &mut OxideApp, ui: &mut Ui) {
    let theme = app.theme.clone();
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 7.0);

            // Header strip
            let enabled_count = ExtensionId::ALL
                .iter()
                .filter(|id| app.ext.is_enabled(**id))
                .count();
            ui.horizontal(|ui| {
                icons::codicon(
                    ui.painter(),
                    ui.cursor().left_top() + Vec2::new(8.0, 9.0),
                    ci::EXTENSIONS,
                    15.0,
                    theme.accent,
                );
                ui.add_space(18.0);
                ui.label(
                    egui::RichText::new("EXTENSIONS")
                        .strong()
                        .size(11.5)
                        .color(theme.text),
                );
                badge_pill(
                    ui,
                    &format!("{enabled_count}/{}", ExtensionId::ALL.len()),
                    theme.accent,
                    theme.dark,
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_btn(ui, &theme, ci::ADD, "Load VSIX or Extension Folder…", None)
                        .clicked()
                    {
                        app.show_add_extension = true;
                    }
                    if icon_btn(
                        ui,
                        &theme,
                        ci::REFRESH,
                        "Re-check system CLI tools (git, docker, curl, sqlite3)",
                        None,
                    )
                    .clicked()
                    {
                        app.ext.tools = crate::ext::ToolAvailability::detect();
                    }
                });
            });

            // Search bar
            let full_w = ui.available_width();
            search_input(
                ui,
                &theme,
                "ext-hub-search",
                &mut app.ext_search,
                "Search extensions & capabilities…",
                Some(ci::SEARCH),
                full_w,
            );

            // Filter tabs
            let mut filter = app.ext.hub_filter;
            segmented_tabs(
                ui,
                &theme,
                "ext-hub-filter",
                &[
                    (HubFilter::All, "All", None),
                    (HubFilter::Builtin, "Built-in", None),
                    (HubFilter::Enabled, "Active", None),
                    (HubFilter::Vsix, "VSIX", None),
                ],
                &mut filter,
            );
            app.ext.hub_filter = filter;

            if let Some(error) = &app.extension_error {
                ui.colored_label(theme.error, error);
            }

            hairline(ui, &theme);

            let query = app.ext_search.trim().to_lowercase();
            let show_builtin = matches!(
                filter,
                HubFilter::All | HubFilter::Builtin | HubFilter::Enabled
            );
            let show_vsix = matches!(filter, HubFilter::All | HubFilter::Vsix);

            let mut selected_theme: Option<String> = None;
            let mut remove_vsix: Option<String> = None;

            egui::ScrollArea::vertical()
                .id_salt("ext-hub-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 8.0;

                    if show_builtin {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("NATIVE EXTENSIONS")
                                    .strong()
                                    .size(10.0)
                                    .color(theme.dim),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.add_space(4.0);
                                    ui.label(
                                        egui::RichText::new("Pure Rust · Native")
                                            .size(10.0)
                                            .color(theme.dim),
                                    );
                                },
                            );
                        });

                        let mut matched_any = false;
                        for id in ExtensionId::ALL {
                            let enabled = app.ext.is_enabled(id);
                            if filter == HubFilter::Enabled && !enabled {
                                continue;
                            }
                            if !query.is_empty() {
                                let hay = format!(
                                    "{} {} {} {} {}",
                                    id.name(),
                                    id.short_name(),
                                    id.category(),
                                    id.tagline(),
                                    id.highlights().join(" ")
                                )
                                .to_lowercase();
                                if !hay.contains(&query) {
                                    continue;
                                }
                            }
                            matched_any = true;
                            builtin_card(app, ui, &theme, id);
                        }
                        if !matched_any && !show_vsix {
                            empty_state(
                                ui,
                                &theme,
                                ci::SEARCH,
                                "No Matching Extensions",
                                "Try another search keyword or switch to All.",
                            );
                        }
                    }

                    if show_vsix {
                        if show_builtin {
                            ui.add_space(4.0);
                            hairline(ui, &theme);
                        }
                        ui.label(
                            egui::RichText::new("VSIX COLOR THEMES & SNIPPETS")
                                .strong()
                                .size(10.0)
                                .color(theme.dim),
                        );
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if pill_button(
                                ui,
                                &theme,
                                "Load VSIX…",
                                Some(ci::ADD),
                                true,
                                true,
                            )
                            .on_hover_text("Load a local .vsix package or folder containing package.json")
                            .clicked()
                            {
                                app.show_add_extension = true;
                            }
                            if pill_button(
                                ui,
                                &theme,
                                "Import VS Code",
                                Some(ci::CLOUD_DOWNLOAD),
                                false,
                                true,
                            )
                            .on_hover_text("Import compatible JSON color themes & snippets from VS Code")
                            .clicked()
                            {
                                app.import_vscode_extensions();
                            }
                        });

                        for ext in &app.extensions {
                            if !query.is_empty()
                                && !format!(
                                    "{} {} {}",
                                    ext.display_name, ext.publisher, ext.description
                                )
                                .to_lowercase()
                                .contains(&query)
                            {
                                continue;
                            }
                            egui::Frame::NONE
                                .fill(card_fill(&theme))
                                .stroke(Stroke::new(1.0_f32, card_border(&theme)))
                                .corner_radius(8.0)
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 3.0;
                                    ui.label(
                                        egui::RichText::new(&ext.display_name)
                                            .strong()
                                            .size(12.5)
                                            .color(theme.text),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} · {}",
                                            ext.publisher, ext.version
                                        ))
                                        .size(11.0)
                                        .color(theme.dim),
                                    );
                                    if !ext.description.is_empty() {
                                        ui.label(
                                            egui::RichText::new(&ext.description)
                                                .size(11.0)
                                                .color(theme.dim),
                                        );
                                    }
                                    if !ext.snippets.is_empty() {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} snippets · Ctrl+Space to insert",
                                                ext.snippets.len()
                                            ))
                                            .size(11.0)
                                            .color(theme.dim),
                                        );
                                    }
                                    for t in &ext.themes {
                                        if ui
                                            .selectable_label(
                                                app.extension_theme.as_ref() == Some(&t.id),
                                                &t.label,
                                            )
                                            .clicked()
                                        {
                                            selected_theme = Some(t.id.clone());
                                        }
                                    }
                                    if ext.needs_host {
                                        ui.label(
                                            egui::RichText::new(
                                                "Theme/snippet data loaded (JS code not executed).",
                                            )
                                            .color(theme.warning)
                                            .size(10.5),
                                        );
                                    }
                                    ui.add_space(2.0);
                                    if pill_button(
                                        ui,
                                        &theme,
                                        "Remove",
                                        Some(ci::TRASH),
                                        false,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        remove_vsix = Some(ext.id.clone());
                                    }
                                });
                        }

                        if app.extensions.is_empty() && filter == HubFilter::Vsix {
                            empty_state(
                                ui,
                                &theme,
                                ci::EXTENSIONS,
                                "No VSIX Packages Loaded",
                                "Load any local .vsix color theme or snippet pack, or click Import VS Code above.",
                            );
                        }
                    }
                });

            if let Some(id) = selected_theme {
                app.select_extension_theme(id);
            }
            if let Some(id) = remove_vsix {
                app.remove_extension(&id);
            }
        });
}

fn builtin_card(app: &mut OxideApp, ui: &mut Ui, theme: &Theme, id: ExtensionId) {
    let mut enabled = app.ext.is_enabled(id);
    let tint = id.tint(theme);
    let (tool_label, tool_ok) = app.ext.tools.badge_for(id);
    let config_open = app.ext.expanded_config == Some(id);

    egui::Frame::NONE
        .fill(card_fill(theme))
        .stroke(Stroke::new(
            1.0_f32,
            if enabled {
                with_alpha(tint, if theme.dark { 0.30 } else { 0.25 })
            } else {
                card_border(theme)
            },
        ))
        .corner_radius(8.0)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.0;

            // Top row: icon badge + title + enable switch
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::hover());
                ui.painter().rect_filled(
                    ir,
                    7.0,
                    with_alpha(
                        if enabled { tint } else { theme.dim },
                        if theme.dark { 0.18 } else { 0.14 },
                    ),
                );
                icons::codicon(
                    ui.painter(),
                    ir.center(),
                    id.icon(),
                    16.0,
                    if enabled { tint } else { theme.dim },
                );

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(
                        egui::RichText::new(id.name())
                            .strong()
                            .size(12.5)
                            .color(if enabled { theme.text } else { theme.dim }),
                    );
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        badge_pill(ui, id.category(), tint, theme.dark);
                        badge_pill(
                            ui,
                            tool_label,
                            if tool_ok {
                                theme.git_added
                            } else {
                                theme.warning
                            },
                            theme.dark,
                        );
                    });
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if toggle_switch(ui, theme, &mut enabled)
                        .on_hover_text(if enabled {
                            "Disable extension"
                        } else {
                            "Enable extension"
                        })
                        .changed()
                    {
                        app.ext.set_enabled(id, enabled);
                        if !enabled && id.activity() == Some(app.activity) {
                            app.activity = Activity::Explorer;
                        }
                        app.save_config();
                    }
                });
            });

            // Friendly description
            ui.label(
                egui::RichText::new(id.tagline())
                    .size(11.0)
                    .color(theme.dim),
            );

            // Feature highlight pills
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                for h in id.highlights() {
                    badge_pill(
                        ui,
                        h,
                        Color32::from_rgba_unmultiplied(
                            theme.dim.r(),
                            theme.dim.g(),
                            theme.dim.b(),
                            220,
                        ),
                        theme.dark,
                    );
                }
            });

            // Action row: Open + Configure
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if let Some(act) = id.activity() {
                    if pill_button(ui, theme, "Open", Some(ci::ARROW_RIGHT), enabled, enabled)
                        .clicked()
                    {
                        app.show_activity(act);
                        match id {
                            ExtensionId::RestClient => {
                                app.ext.active_workbench = Some(WorkbenchView::RestClient);
                            }
                            ExtensionId::Sqlite if app.ext.sqlite.active_db.is_some() => {
                                app.ext.active_workbench = Some(WorkbenchView::Sqlite);
                            }
                            _ => {}
                        }
                    }
                }
                if has_inline_config(id)
                    && pill_button(
                        ui,
                        theme,
                        if config_open { "Done" } else { "Settings" },
                        Some(ci::GEAR),
                        false,
                        enabled,
                    )
                    .clicked()
                {
                    app.ext.expanded_config = if config_open { None } else { Some(id) };
                }
            });

            // Expandable per-extension configuration drawer
            if config_open && enabled {
                hairline(ui, theme);
                show_extension_config(app, ui, theme, id);
            }
        });
}

fn has_inline_config(id: ExtensionId) -> bool {
    matches!(
        id,
        ExtensionId::GitLens | ExtensionId::Docker | ExtensionId::ErrorLens | ExtensionId::Sqlite
    )
}

fn show_extension_config(app: &mut OxideApp, ui: &mut Ui, theme: &Theme, id: ExtensionId) {
    let mut changed = false;
    match id {
        ExtensionId::GitLens => {
            changed |= ui
                .checkbox(&mut app.gitlens_blame, "Inline blame on active cursor line")
                .changed();
            changed |= ui
                .checkbox(
                    &mut app.ext.settings.gitlens.gutter_blame,
                    "File blame annotations in editor gutter",
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut app.ext.settings.gitlens.heatmap,
                    "Recency age heatmap bar in gutter",
                )
                .changed();
        }
        ExtensionId::Docker => {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("CLI Runtime:")
                        .size(11.5)
                        .color(theme.dim),
                );
                for rt in ["docker", "podman"] {
                    if filter_chip(
                        ui,
                        theme,
                        rt,
                        Some(theme.accent),
                        app.ext.settings.docker.runtime == rt,
                    )
                    .clicked()
                    {
                        app.ext.settings.docker.runtime = rt.to_string();
                        app.ext.docker.last_refresh = None;
                        changed = true;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Refresh (s):")
                        .size(11.5)
                        .color(theme.dim),
                );
                changed |= ui
                    .add(egui::Slider::new(
                        &mut app.ext.settings.docker.refresh_secs,
                        3..=30,
                    ))
                    .changed();
            });
        }
        ExtensionId::ErrorLens => {
            let s = &mut app.ext.settings.error_lens;
            changed |= ui
                .checkbox(&mut s.show_errors, "Show inline Errors")
                .changed();
            changed |= ui
                .checkbox(&mut s.show_warnings, "Show inline Warnings")
                .changed();
            changed |= ui
                .checkbox(&mut s.show_info, "Show inline Info/Hints")
                .changed();
            changed |= ui
                .checkbox(&mut s.highlight_line, "Soft row background highlight")
                .changed();
            changed |= ui
                .checkbox(&mut s.show_gutter_icons, "Gutter severity icons")
                .changed();
        }
        ExtensionId::Sqlite => {
            ui.checkbox(
                &mut app.ext.sqlite.read_only,
                "Default to Read-Only SQL execution mode",
            );
        }
        _ => {}
    }
    if changed {
        app.save_config();
    }
}
