use crate::app::{ThumbnailCache, folder_image_entries_matching};
use crate::navigation::Navigation;
use eframe::egui;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub fn run_thumbnail_browser(initial_files: Vec<PathBuf>) -> eframe::Result<Option<PathBuf>> {
    let selected = Arc::new(Mutex::new(None));
    let navigation = Navigation::new(expand_thumbnail_inputs(initial_files), None);
    let first = (!navigation.entries().is_empty()).then_some(0);
    let app = ThumbnailBrowserApp {
        navigation,
        cache: ThumbnailCache::new(),
        selected: first,
        result: selected.clone(),
    };
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 720.0])
            .with_min_inner_size([480.0, 320.0]),
        ..Default::default()
    };
    eframe::run_native(
        "FreeView Thumbnails",
        native,
        Box::new(move |_cc| Ok(Box::new(app))),
    )?;
    Ok(selected.lock().expect("thumbnail selection lock").take())
}

fn expand_thumbnail_inputs(inputs: Vec<PathBuf>) -> Vec<PathBuf> {
    let include_hidden = fv_settings::global_settings()
        .read()
        .thumbnail_settings
        .show_hidden_files;
    inputs
        .into_iter()
        .flat_map(|path| {
            if path.is_dir() {
                folder_image_entries_matching(&path, include_hidden, None)
            } else {
                vec![path]
            }
        })
        .collect()
}

struct ThumbnailBrowserApp {
    navigation: Navigation,
    cache: ThumbnailCache,
    selected: Option<usize>,
    result: Arc<Mutex<Option<PathBuf>>>,
}

impl ThumbnailBrowserApp {
    fn open_selected(&self, ctx: &egui::Context) {
        let Some(path) = self
            .selected
            .and_then(|index| self.navigation.entries().get(index))
            .cloned()
        else {
            return;
        };
        *self.result.lock().expect("thumbnail selection lock") = Some(path);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

impl eframe::App for ThumbnailBrowserApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if ctx.input(|input| input.key_pressed(egui::Key::ArrowRight))
            && !self.navigation.entries().is_empty()
        {
            let next = self
                .selected
                .map(|index| (index + 1) % self.navigation.len())
                .unwrap_or(0);
            self.selected = Some(next);
        }
        if ctx.input(|input| input.key_pressed(egui::Key::ArrowLeft))
            && !self.navigation.entries().is_empty()
        {
            let previous = self
                .selected
                .map(|index| {
                    if index == 0 {
                        self.navigation.len() - 1
                    } else {
                        index - 1
                    }
                })
                .unwrap_or(0);
            self.selected = Some(previous);
        }
        if ctx.input(|input| input.key_pressed(egui::Key::Enter)) {
            self.open_selected(ctx);
        }
        egui::TopBottomPanel::top("thumbnail_browser_controls").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Open Folder…").clicked()
                    && let Some(folder) = rfd::FileDialog::new().pick_folder()
                {
                    let include_hidden = fv_settings::global_settings()
                        .read()
                        .thumbnail_settings
                        .show_hidden_files;
                    let entries = folder_image_entries_matching(&folder, include_hidden, None);
                    self.navigation = Navigation::new(entries, None);
                    self.selected = (!self.navigation.entries().is_empty()).then_some(0);
                }
                if ui
                    .add_enabled(self.selected.is_some(), egui::Button::new("Open in Viewer"))
                    .clicked()
                {
                    self.open_selected(ctx);
                }
                ui.label(format!("{} image(s)", self.navigation.len()));
                ui.label("Enter opens · Escape closes");
            });
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            let columns = (ui.available_width() / 180.0).floor().max(1.0) as usize;
            egui::ScrollArea::vertical().show(ui, |ui| {
                if !self.cache.generate_on_load {
                    ui.label("Thumbnail generation is disabled in Settings");
                    return;
                }
                egui::Grid::new("thumbnail_browser_grid")
                    .num_columns(columns)
                    .show(ui, |ui| {
                        for (index, path) in self.navigation.entries().iter().enumerate() {
                            let mut open = false;
                            ui.vertical(|ui| {
                                if let Some(handle) = self.cache.get(ctx, path) {
                                    let response = ui.add(
                                        egui::Image::new(&handle)
                                            .max_size(egui::vec2(160.0, 120.0))
                                            .sense(egui::Sense::click()),
                                    );
                                    if response.clicked() {
                                        self.selected = Some(index);
                                    }
                                    if response.double_clicked() {
                                        self.selected = Some(index);
                                        open = true;
                                    }
                                }
                                let response = ui.selectable_label(
                                    self.selected == Some(index),
                                    path.file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy()
                                        .to_string(),
                                );
                                if response.clicked() {
                                    self.selected = Some(index);
                                }
                                if response.double_clicked() {
                                    self.selected = Some(index);
                                    open = true;
                                }
                            });
                            if index % columns == columns - 1 {
                                ui.end_row();
                            }
                            if open {
                                self.open_selected(ctx);
                            }
                        }
                    });
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_inputs_expand_to_supported_images() {
        let directory =
            std::env::temp_dir().join(format!("freeview-thumbnail-input-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let image = directory.join("image.png");
        std::fs::write(&image, b"image").unwrap();
        std::fs::write(directory.join("notes.txt"), b"text").unwrap();
        let entries = expand_thumbnail_inputs(vec![directory.clone()]);
        assert_eq!(entries, vec![image]);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
