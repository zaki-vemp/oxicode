//! Native pickers shared by menus, shortcuts, the palette and empty views.
use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Picker {
    Folder,
    Files,
    SaveAs,
    Vsix,
    ExtensionFolder,
    FontFile,
}

pub(super) type PickerTask = std::pin::Pin<Box<dyn std::future::Future<Output = Picked>>>;

pub(super) enum Picked {
    Folder(rfd::FileHandle),
    Files(Vec<rfd::FileHandle>),
    SaveAs(PathBuf, rfd::FileHandle),
    Extension(rfd::FileHandle),
    FontFile(rfd::FileHandle),
    Cancel,
}

struct Repaint(egui::Context);
impl std::task::Wake for Repaint {
    fn wake(self: Arc<Self>) {
        self.0.request_repaint();
    }
}

fn remember(recent: &mut Vec<PathBuf>, path: &Path) {
    recent.retain(|entry| entry != path);
    recent.insert(0, path.to_owned());
    recent.truncate(12);
}

impl OxideApp {
    pub(crate) fn pick(&mut self, picker: Picker) {
        if self.picker_task.is_some() || self.unsaved_action.is_some() {
            return;
        }
        if matches!(picker, Picker::SaveAs)
            && self
                .active
                .as_ref()
                .and_then(|path| self.workspace.as_ref()?.get(path))
                .is_none()
        {
            self.status("Open an editable file to use Save As.".into());
            return;
        }
        self.picker = Some(picker);
        self.ctx.request_repaint();
    }

    // Keep the native event loop responsive while the chooser is open.
    pub(super) fn show_picker(&mut self, frame: &eframe::Frame) {
        if let Some(action) = self.picker.take() {
            let dialog = rfd::AsyncFileDialog::new()
                .set_parent(frame)
                .set_directory(self.cwd());
            let source = self.active.clone();
            self.picker_task = Some(Box::pin(async move {
                let file = match action {
                    Picker::Folder => dialog.set_title("Open Folder").pick_folder().await,
                    Picker::Files => {
                        let files = dialog
                            .set_title("Open File")
                            .pick_files()
                            .await
                            .unwrap_or_default();
                        return Picked::Files(files);
                    }
                    Picker::SaveAs => {
                        let Some(source) = source else {
                            return Picked::Cancel;
                        };
                        let mut dialog = dialog.set_title("Save As");
                        if let Some(parent) = source.parent() {
                            dialog = dialog.set_directory(parent);
                        }
                        if let Some(name) = source.file_name() {
                            dialog = dialog.set_file_name(name.to_string_lossy());
                        }
                        return match dialog.save_file().await {
                            Some(dest) => Picked::SaveAs(source, dest),
                            None => Picked::Cancel,
                        };
                    }
                    Picker::Vsix => {
                        dialog
                            .set_title("Open VSIX")
                            .add_filter("VSIX", &["vsix"])
                            .pick_file()
                            .await
                    }
                    Picker::ExtensionFolder => {
                        dialog
                            .set_title("Open Extension Folder")
                            .pick_folder()
                            .await
                    }
                    Picker::FontFile => {
                        return match dialog
                            .set_title("Choose Editor Font")
                            .add_filter("Font Files", &["ttf", "otf", "ttc"])
                            .pick_file()
                            .await
                        {
                            Some(file) => Picked::FontFile(file),
                            None => Picked::Cancel,
                        };
                    }
                };
                match file {
                    Some(file) if matches!(action, Picker::Folder) => Picked::Folder(file),
                    Some(file) => Picked::Extension(file),
                    None => Picked::Cancel,
                }
            }));
        }
        let Some(task) = self.picker_task.as_mut() else {
            return;
        };
        let waker = std::task::Waker::from(Arc::new(Repaint(self.ctx.clone())));
        let std::task::Poll::Ready(result) = task
            .as_mut()
            .poll(&mut std::task::Context::from_waker(&waker))
        else {
            return;
        };
        self.picker_task = None;
        match result {
            Picked::Files(files) => {
                for file in files {
                    self.open_file(file.path());
                }
            }
            Picked::Folder(file) => self.open_folder(file.path()),
            Picked::SaveAs(source, dest) if self.active.as_ref() == Some(&source) => {
                self.save_as(&source, dest.path())
            }
            Picked::Extension(file) => {
                self.extension_path = file.path().display().to_string();
                self.extension_error = None;
            }
            Picked::FontFile(file) => {
                self.font_prefs.editor_font = crate::fonts::CUSTOM_FONT_LABEL.to_string();
                self.font_prefs.editor_font_custom_path = Some(file.path().to_path_buf());
                self.font_prefs.editor_weight = "Regular".to_string();
                self.save_config();
                self.status(format!("Loaded font {}", file.file_name()));
            }
            Picked::SaveAs(..) | Picked::Cancel => {}
        }
    }

    fn save_as(&mut self, source: &Path, dest: &Path) {
        if source == dest {
            self.save_active();
            return;
        }
        if self.tabs.iter().any(|tab| tab == dest) {
            self.status("Close the destination tab before replacing that file.".into());
            return;
        }
        let Some(ws) = self.workspace.as_mut() else {
            return;
        };
        if let Err(err) = ws.save_as(source, dest) {
            self.status(format!("Save As failed: {err}"));
            return;
        }
        if let Some(tab) = self.tabs.iter_mut().find(|p| *p == source) {
            *tab = dest.to_owned();
        }
        self.git_index.remove(source);
        self.highlight_cache = Default::default();
        self.symbol_cache = None;
        self.preview.invalidate();
        self.open_file(dest);
        self.refresh_file_list();
        self.status(format!("Saved {}", dest.display()));
    }

    pub(super) fn remember_path(&mut self, path: &Path) {
        if path.to_str().is_some() && self.recent.first().map(PathBuf::as_path) != Some(path) {
            remember(&mut self.recent, path);
        } else if self.workspace.as_ref().map(|ws| ws.root.as_path()) != Some(path) {
            return;
        }
        self.save_config();
    }

    pub(crate) fn recent_menu(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme.clone();
        ui.set_max_width(440.0);
        ui.set_min_width(260.0);
        crate::ui_menu::apply_style(ui, &theme);
        if self.recent.is_empty() {
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("No recent files or folders")
                            .color(theme.dim)
                            .size(12.0),
                    );
                });
            return;
        }
        let mut selected = None;
        for path in &self.recent {
            let text = path.display().to_string();
            let icon = if path.is_dir() { ci::FOLDER } else { ci::FILE };
            if crate::ui_menu::item(ui, &theme, Some(icon), &text, "", true)
                .on_hover_text(&text)
                .clicked()
            {
                selected = Some(path.clone());
            }
        }
        crate::ui_menu::separator(ui, &theme);
        if crate::ui_menu::danger_item(ui, &theme, ci::CLEAR_ALL, "Clear Recently Opened", true)
            .clicked()
        {
            self.recent.clear();
            self.save_config();
            ui.close();
        }
        if let Some(path) = selected {
            if path.is_dir() {
                self.open_folder(&path);
            } else if path.is_file() {
                self.open_file(&path);
            } else {
                self.status(format!("Path unavailable: {}", path.display()));
            }
            ui.close();
        }
    }
}

#[test]
fn recents_are_unique_bounded_and_most_recent_first() {
    let mut recent = vec![];
    for i in 0..15 {
        remember(&mut recent, Path::new(&i.to_string()));
    }
    remember(&mut recent, Path::new("6"));
    assert_eq!(recent.len(), 12);
    assert_eq!(recent[0], Path::new("6"));
    assert_eq!(recent[1], Path::new("14"));
    assert_eq!(recent.iter().filter(|p| **p == Path::new("6")).count(), 1);
}
