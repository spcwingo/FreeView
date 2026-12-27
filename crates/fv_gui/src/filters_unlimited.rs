//! Filters Unlimited 2.0 - Filter selection dialog
//!
//! This module provides a GUI dialog for selecting from all 401 Filters Unlimited filters
//! organized by category with live preview support.
//!
//! Based on Filters Unlimited 2.0 by Andrew Caponi (AC Filter Studio)

use eframe::egui;

/// Filter categories matching Filters Unlimited 2.0
pub const FILTER_CATEGORIES: &[&str] = &[
    "Blur",
    "Sharpen",
    "Color",
    "Channel",
    "Artistic",
    "Special",
    "Distortion",
    "Retouch",
    "Effects",
];

/// Filter information matching Filters Unlimited 2.0 filter database
#[derive(Debug, Clone)]
pub struct FilterInfo {
    pub id: u32,
    pub name: String,
    pub category: String,
    pub params: Vec<String>,
}

/// Filters Unlimited dialog state
#[derive(Default)]
pub struct FiltersUnlimitedState {
    pub show_dialog: bool,
    pub selected_category: usize,
    pub selected_filter: Option<u32>,
    pub filter_search: String,
    /// Preview image pixel data
    pub preview_pixels: Option<Vec<u8>>,
    /// Parameter values for the current filter
    pub params: Vec<(String, f32)>,
    /// Whether preview is active (preview image shown instead of original)
    pub preview_active: bool,
    /// Selected filter ID being previewed
    pub preview_filter_id: Option<u32>,
    /// Parameter values for preview filter
    pub preview_params: Vec<(String, f32)>,
    /// Undo state tracking
    pub original_pixels: Option<Vec<u8>>,
    /// Has pending changes
    pub has_changes: bool,
}


impl FiltersUnlimitedState {
    /// Open the filter selection dialog
    pub fn open_dialog(&mut self) {
        self.show_dialog = true;
        self.selected_category = 0;
        self.selected_filter = None;
        self.filter_search.clear();
    }

    /// Close the dialog
    pub fn close(&mut self) {
        self.show_dialog = false;
        self.preview_active = false;
        self.has_changes = false;
    }

    /// Get filter info for a filter ID by searching the filter database
    pub fn get_filter_info(id: u32) -> Option<crate::FilterInfo> {
        crate::get_filter_by_id(id)
    }

    /// Get filter names for a category
    pub fn get_category_filters(category_idx: usize) -> Vec<(u32, String)> {
        let category = FILTER_CATEGORIES.get(category_idx);
        crate::get_all_filters()
            .iter()
            .filter_map(|f| {
                if Some(&f.category.as_str()) == category {
                    Some((f.id, f.name.clone()))
                } else {
                    None
                }
            })
            .collect()
    }
}

/// Render the Filters Unlimited dialog window
pub fn show_filters_unlimited_dialog(
    ctx: &eframe::egui::Context,
    state: &mut FiltersUnlimitedState,
) -> bool {
    if !state.show_dialog {
        return false;
    }

    let mut close_dialog = false;

    egui::Window::new("Filters Unlimited 401")
        .open(&mut state.show_dialog)
        .show(ctx, |ui| {
            ui.set_min_size(egui::vec2(400.0, 500.0));

            egui::TopBottomPanel::top("filters_unlimited_tabs").show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, category) in FILTER_CATEGORIES.iter().enumerate() {
                        let is_selected = state.selected_category == i;
                        if ui.selectable_label(is_selected, *category).clicked() {
                            state.selected_category = i;
                            state.selected_filter = None;
                        }
                    }
                });
            });

            egui::CentralPanel::default().show_inside(ui, |ui| {
                ui.set_min_height(400.0);

                ui.vertical(|ui| {
                    // Filter list
                    ui.label("Filters:");
                    egui::ScrollArea::vertical()
                        .max_height(250.0)
                        .show(ui, |ui| {
                            let filters = FiltersUnlimitedState::get_category_filters(state.selected_category);
                            for (id, name) in &filters {
                                let is_selected = state.selected_filter == Some(*id);
                                if ui.selectable_label(is_selected, name).clicked() {
                                    state.selected_filter = Some(*id);
                                    state.params.clear();
                                    // Initialize default parameters
                                    if let Some(info) = FiltersUnlimitedState::get_filter_info(*id) {
                                        let num_params = info.params.len().min(5);
                                        for i in 0..num_params {
                                            state.params.push((
                                                info.params[i].clone(),
                                                if i % 3 == 0 {
                                                    1.0
                                                } else {
                                                    0.5
                                                },
                                            ));
                                        }
                                    }
                                }
                            }
                        });

                    ui.separator();

                    // Parameter controls
                    ui.label("Parameters:");
                    if let Some(filter_id) = state.selected_filter
                        && let Some(info) = FiltersUnlimitedState::get_filter_info(filter_id) {
                            egui::ScrollArea::vertical()
                                .max_height(100.0)
                                .show(ui, |ui| {
                                    for (i, param_name) in info.params.iter().enumerate() {
                                        if let Some(param) = state.params.get_mut(i) {
                                            ui.add(egui::Slider::new(&mut param.1, 0.0..=2.0).text(param_name));
                                        }
                                    }
                                });
                        }

                    ui.separator();

                    // Preview checkbox
                    ui.checkbox(&mut state.preview_active, "Preview");

                    // Action buttons
                    ui.horizontal(|ui| {
                        if ui.button("Preview").clicked() {
                            state.preview_active = true;
                            state.preview_filter_id = state.selected_filter;
                        }
                        if ui.button("Apply").clicked() {
                            state.preview_active = false;
                            state.has_changes = false;
                        }
                        if ui.button("OK").clicked() {
                            close_dialog = true;
                        }
                        if ui.button("Cancel").clicked() {
                            state.preview_active = false;
                            close_dialog = true;
                        }
                    });

                    // Preview placeholder
                    if state.preview_active {
                        ui.separator();
                        ui.label("Preview:");
                        ui.label("(Preview would show filtered image here)");
                    }
                });
            });
        });

    close_dialog
}