#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod converter;

use converter::{
    collect_word_files, detect_best_engine, run_batch_conversion, BatchSettings, ConflictPolicy,
    EnginePreference, ItemStatus, ProgressEvent, QueueItem, ResolvedEngine,
};
use crossbeam_channel::{unbounded, Receiver};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, ProgressBar, RichText, Stroke,
};
use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

fn main() -> eframe::Result<()> {
    let startup_paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

    let native_options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([880.0, 640.0])
            .with_min_inner_size([660.0, 480.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        "DocxDrop — Batch Word to PDF",
        native_options,
        Box::new(move |cc| Ok(Box::new(DocxDropApp::new(cc, startup_paths)))),
    )
}

struct DocxDropApp {
    settings: BatchSettings,
    queue: Vec<QueueItem>,
    next_id: usize,
    is_converting: bool,
    cancel_flag: Option<Arc<AtomicBool>>,
    rx: Option<Receiver<ProgressEvent>>,
    engine_status: String,
    detected_engine: ResolvedEngine,
    status_banner: String,
}

impl DocxDropApp {
    fn new(cc: &eframe::CreationContext<'_>, startup_paths: Vec<PathBuf>) -> Self {
        let mut settings: BatchSettings = cc
            .storage
            .and_then(|s| eframe::get_value(s, eframe::APP_KEY))
            .unwrap_or_default();

        if settings.output_dir.trim().is_empty() {
            if let Some(first) = startup_paths.first() {
                if let Some(parent) = if first.is_dir() {
                    Some(first.as_path())
                } else {
                    first.parent()
                } {
                    settings.output_dir = parent.to_string_lossy().to_string();
                }
            }
        }

        let (detected_engine, _) = detect_best_engine(settings.engine_preference);
        let engine_status = format_engine_badge(detected_engine);

        let mut app = Self {
            settings,
            queue: Vec::new(),
            next_id: 1,
            is_converting: false,
            cancel_flag: None,
            rx: None,
            engine_status,
            detected_engine,
            status_banner: String::from("Drop Word files or folders anywhere onto this window."),
        };

        if !startup_paths.is_empty() {
            app.ingest_paths(&startup_paths);
        }

        app
    }

    fn refresh_engine(&mut self) {
        let (detected, _) = detect_best_engine(self.settings.engine_preference);
        self.detected_engine = detected;
        self.engine_status = format_engine_badge(detected);
    }

    fn ingest_paths(&mut self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        let existing: HashSet<PathBuf> =
            self.queue.iter().map(|q| q.source_path.clone()).collect();
        let added = collect_word_files(paths, &existing, &mut self.next_id);
        let count = added.len();

        if self.settings.output_dir.trim().is_empty() {
            if let Some(first) = added.first() {
                let default_out = first.root_base.join("PDF_Output");
                self.settings.output_dir = default_out.to_string_lossy().to_string();
            }
        }

        self.queue.extend(added);
        if count > 0 {
            self.status_banner = format!(
                "Added {count} Word document{} to queue.",
                if count == 1 { "" } else { "s" }
            );
        } else {
            self.status_banner =
                String::from("No new .docx, .doc, or .rtf files found in selection.");
        }
    }

    fn start_conversion(&mut self) {
        if self.is_converting || self.queue.is_empty() {
            return;
        }
        if self.settings.output_dir.trim().is_empty() {
            self.status_banner = String::from("Please choose an output folder first.");
            return;
        }

        let pending: Vec<QueueItem> = self
            .queue
            .iter()
            .filter(|item| item.status == ItemStatus::Queued || item.status == ItemStatus::Error)
            .cloned()
            .collect();

        if pending.is_empty() {
            self.status_banner = String::from("No queued files left to convert.");
            return;
        }

        for item in &mut self.queue {
            if item.status == ItemStatus::Error {
                item.status = ItemStatus::Queued;
                item.message = String::from("Queued");
            }
        }

        let (tx, rx) = unbounded();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel_clone = Arc::clone(&cancel_flag);
        let settings_clone = self.settings.clone();

        self.is_converting = true;
        self.cancel_flag = Some(cancel_flag);
        self.rx = Some(rx);
        self.status_banner = format!("Converting {} file(s)...", pending.len());

        std::thread::spawn(move || {
            run_batch_conversion(pending, settings_clone, cancel_clone, tx);
        });
    }

    fn poll_progress(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else {
            return;
        };

        let mut finished = false;
        while let Ok(event) = rx.try_recv() {
            match event {
                ProgressEvent::EngineSelected(label) => {
                    self.status_banner = format!("Converting using {label}...");
                }
                ProgressEvent::Started { id } => {
                    if let Some(item) = self.queue.iter_mut().find(|i| i.id == id) {
                        item.status = ItemStatus::Converting;
                        item.message = String::from("Converting...");
                    }
                }
                ProgressEvent::Finished {
                    id,
                    status,
                    output_path,
                    duration_ms,
                    message,
                } => {
                    if let Some(item) = self.queue.iter_mut().find(|i| i.id == id) {
                        item.status = status;
                        item.output_path = output_path;
                        item.duration_ms = Some(duration_ms);
                        item.message = message;
                    }
                }
                ProgressEvent::BatchComplete { cancelled } => {
                    finished = true;
                    let done_count = self
                        .queue
                        .iter()
                        .filter(|i| i.status == ItemStatus::Done)
                        .count();
                    let err_count = self
                        .queue
                        .iter()
                        .filter(|i| i.status == ItemStatus::Error)
                        .count();
                    self.status_banner = if cancelled {
                        format!("Cancelled. {done_count} converted, {err_count} errors.")
                    } else {
                        format!("Finished: {done_count} converted, {err_count} errors.")
                    };
                }
            }
        }

        if finished {
            self.is_converting = false;
            self.cancel_flag = None;
            self.rx = None;
        } else if self.is_converting {
            ctx.request_repaint();
        }
    }
}

impl eframe::App for DocxDropApp {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, &self.settings);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_progress(ctx);

        // Handle OS drag-and-drop onto the window
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() && !self.is_converting {
            self.ingest_paths(&dropped);
        }

        let is_hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());

        let mut visuals = egui::Visuals::light();
        visuals.panel_fill = Color32::from_rgb(248, 250, 252);
        visuals.window_fill = Color32::WHITE;
        ctx.set_visuals(visuals);

        // Top Bar
        egui::TopBottomPanel::top("top_bar")
            .frame(
                Frame::new()
                    .fill(Color32::WHITE)
                    .inner_margin(Margin::symmetric(16, 12))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(226, 232, 240))),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("DocxDrop")
                            .size(18.0)
                            .strong()
                            .color(Color32::from_rgb(15, 23, 42)),
                    );
                    ui.label(
                        RichText::new("Batch Word to PDF")
                            .size(13.0)
                            .color(Color32::from_rgb(100, 116, 139)),
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let badge_color = match self.detected_engine {
                            ResolvedEngine::Unavailable => Color32::from_rgb(220, 38, 38),
                            _ => Color32::from_rgb(22, 163, 74),
                        };
                        ui.label(RichText::new(&self.engine_status).size(12.0).color(badge_color));
                    });
                });
            });

        // Bottom Conversion Footer
        egui::TopBottomPanel::bottom("bottom_bar")
            .frame(
                Frame::new()
                    .fill(Color32::WHITE)
                    .inner_margin(Margin::symmetric(16, 12))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(226, 232, 240))),
            )
            .show(ctx, |ui| {
                let total = self.queue.len();
                let completed = self
                    .queue
                    .iter()
                    .filter(|i| {
                        matches!(
                            i.status,
                            ItemStatus::Done | ItemStatus::Skipped | ItemStatus::Error
                        )
                    })
                    .count();
                let progress = if total > 0 {
                    completed as f32 / total as f32
                } else {
                    0.0
                };

                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(380.0);
                        ui.label(
                            RichText::new(&self.status_banner)
                                .size(12.5)
                                .color(Color32::from_rgb(51, 65, 85)),
                        );
                        ui.add_space(4.0);
                        ui.add(
                            ProgressBar::new(progress)
                                .text(format!("{completed} / {total} processed"))
                                .desired_width(380.0),
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.is_converting {
                            if ui.button("Cancel").clicked() {
                                if let Some(flag) = &self.cancel_flag {
                                    flag.store(true, Ordering::Relaxed);
                                }
                            }
                        } else {
                            let can_convert = !self.queue.is_empty()
                                && !self.settings.output_dir.trim().is_empty()
                                && self.detected_engine != ResolvedEngine::Unavailable;

                            let convert_btn = egui::Button::new(
                                RichText::new("Convert to PDF")
                                    .color(Color32::WHITE)
                                    .strong(),
                            )
                            .fill(if can_convert {
                                Color32::from_rgb(194, 65, 12)
                            } else {
                                Color32::from_rgb(148, 163, 184)
                            })
                            .min_size(egui::vec2(138.0, 34.0));

                            if ui.add_enabled(can_convert, convert_btn).clicked() {
                                self.start_conversion();
                            }

                            if ui
                                .add_enabled(
                                    !self.queue.is_empty(),
                                    egui::Button::new("Clear Queue").min_size(egui::vec2(92.0, 34.0)),
                                )
                                .clicked()
                            {
                                self.queue.clear();
                                self.status_banner =
                                    String::from("Queue cleared. Drop Word files to begin.");
                            }
                        }
                    });
                });
            });

        // Main Workspace
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(248, 250, 252))
                    .inner_margin(Margin::same(16)),
            )
            .show(ctx, |ui| {
                // Output Directory & Conversion Settings Card
                Frame::new()
                    .fill(Color32::WHITE)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(226, 232, 240)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Output Folder:")
                                    .strong()
                                    .color(Color32::from_rgb(15, 23, 42)),
                            );
                            let edit = egui::TextEdit::singleline(&mut self.settings.output_dir)
                                .hint_text("Choose where PDF files will be saved...")
                                .desired_width(ui.available_width() - 210.0);
                            ui.add_enabled(!self.is_converting, edit);

                            if ui
                                .add_enabled(!self.is_converting, egui::Button::new("Browse..."))
                                .clicked()
                            {
                                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                    self.settings.output_dir = folder.to_string_lossy().to_string();
                                }
                            }

                            let out_exists = !self.settings.output_dir.trim().is_empty()
                                && PathBuf::from(&self.settings.output_dir).exists();
                            if ui
                                .add_enabled(out_exists, egui::Button::new("Open Folder"))
                                .clicked()
                            {
                                open_in_file_explorer(&self.settings.output_dir);
                            }
                        });

                        ui.add_space(10.0);

                        ui.horizontal_wrapped(|ui| {
                            ui.add_enabled_ui(!self.is_converting, |ui| {
                                ui.checkbox(
                                    &mut self.settings.mirror_subfolders,
                                    "Mirror subfolder structure",
                                );

                                ui.separator();
                                ui.label("If PDF exists:");
                                egui::ComboBox::from_id_salt("conflict_policy")
                                    .selected_text(self.settings.conflict_policy.label())
                                    .show_ui(ui, |ui| {
                                        for policy in [
                                            ConflictPolicy::Overwrite,
                                            ConflictPolicy::SkipExisting,
                                            ConflictPolicy::AutoRename,
                                        ] {
                                            ui.selectable_value(
                                                &mut self.settings.conflict_policy,
                                                policy,
                                                policy.label(),
                                            );
                                        }
                                    });

                                ui.separator();
                                ui.label("Engine:");
                                let prev_engine = self.settings.engine_preference;
                                egui::ComboBox::from_id_salt("engine_pref")
                                    .selected_text(self.settings.engine_preference.label())
                                    .show_ui(ui, |ui| {
                                        for pref in [
                                            EnginePreference::Auto,
                                            EnginePreference::WordCom,
                                            EnginePreference::LibreOffice,
                                        ] {
                                            ui.selectable_value(
                                                &mut self.settings.engine_preference,
                                                pref,
                                                pref.label(),
                                            );
                                        }
                                    });
                                if self.settings.engine_preference != prev_engine {
                                    self.refresh_engine();
                                }
                            });
                        });
                    });

                ui.add_space(12.0);

                // Dropzone + Queue List
                let drop_stroke = if is_hovering_files {
                    Stroke::new(2.0, Color32::from_rgb(194, 65, 12))
                } else {
                    Stroke::new(1.0, Color32::from_rgb(226, 232, 240))
                };

                Frame::new()
                    .fill(if is_hovering_files {
                        Color32::from_rgb(255, 247, 237)
                    } else {
                        Color32::WHITE
                    })
                    .stroke(drop_stroke)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Word Files ({})", self.queue.len()))
                                    .strong()
                                    .color(Color32::from_rgb(15, 23, 42)),
                            );
                            ui.label(
                                RichText::new("Drag & drop .docx / .doc files or folders here")
                                    .size(12.0)
                                    .color(Color32::from_rgb(100, 116, 139)),
                            );

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add_enabled(
                                        !self.is_converting,
                                        egui::Button::new("+ Add Folder"),
                                    )
                                    .clicked()
                                {
                                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                        self.ingest_paths(&[folder]);
                                    }
                                }
                                if ui
                                    .add_enabled(
                                        !self.is_converting,
                                        egui::Button::new("+ Add Files"),
                                    )
                                    .clicked()
                                {
                                    if let Some(files) = rfd::FileDialog::new()
                                        .add_filter("Word Documents", &["docx", "doc", "rtf"])
                                        .pick_files()
                                    {
                                        self.ingest_paths(&files);
                                    }
                                }
                            });
                        });

                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(6.0);

                        if self.queue.is_empty() {
                            ui.centered_and_justified(|ui| {
                                ui.vertical_centered(|ui| {
                                    ui.add_space(48.0);
                                    ui.label(
                                        RichText::new("Drop your Word files or folders here")
                                            .size(16.0)
                                            .strong()
                                            .color(Color32::from_rgb(30, 41, 59)),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(
                                            "Supports .docx, .doc, and .rtf. Subfolders are scanned automatically.",
                                        )
                                        .size(13.0)
                                        .color(Color32::from_rgb(100, 116, 139)),
                                    );
                                    ui.add_space(48.0);
                                });
                            });
                        } else {
                            let avail_h = ui.available_height();
                            egui::ScrollArea::vertical()
                                .max_height(avail_h)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    egui::Grid::new("queue_grid")
                                        .num_columns(4)
                                        .striped(true)
                                        .spacing([16.0, 8.0])
                                        .min_col_width(80.0)
                                        .show(ui, |ui| {
                                            ui.label(RichText::new("Document").strong().size(12.0));
                                            ui.label(RichText::new("Subfolder").strong().size(12.0));
                                            ui.label(RichText::new("Size").strong().size(12.0));
                                            ui.label(RichText::new("Status").strong().size(12.0));
                                            ui.end_row();

                                            for item in &self.queue {
                                                ui.label(
                                                    RichText::new(&item.file_name)
                                                        .color(Color32::from_rgb(15, 23, 42)),
                                                );
                                                let subdir_text = if item
                                                    .relative_subdir
                                                    .as_os_str()
                                                    .is_empty()
                                                {
                                                    "—".to_string()
                                                } else {
                                                    item.relative_subdir.to_string_lossy().to_string()
                                                };
                                                ui.label(
                                                    RichText::new(subdir_text)
                                                        .size(12.0)
                                                        .color(Color32::from_rgb(100, 116, 139)),
                                                );
                                                ui.label(
                                                    RichText::new(format_bytes(item.size_bytes))
                                                        .size(12.0)
                                                        .color(Color32::from_rgb(100, 116, 139)),
                                                );

                                                let (status_color, label) = match item.status {
                                                    ItemStatus::Queued => {
                                                        (Color32::from_rgb(100, 116, 139), "Queued".to_string())
                                                    }
                                                    ItemStatus::Converting => {
                                                        (Color32::from_rgb(194, 65, 12), "Converting...".to_string())
                                                    }
                                                    ItemStatus::Done => (
                                                        Color32::from_rgb(22, 163, 74),
                                                        format!(
                                                            "Done ({} ms)",
                                                            item.duration_ms.unwrap_or(0)
                                                        ),
                                                    ),
                                                    ItemStatus::Skipped => {
                                                        (Color32::from_rgb(217, 119, 6), "Skipped".to_string())
                                                    }
                                                    ItemStatus::Error => (
                                                        Color32::from_rgb(220, 38, 38),
                                                        format!("Error: {}", item.message),
                                                    ),
                                                };
                                                ui.label(
                                                    RichText::new(label)
                                                        .size(12.0)
                                                        .color(status_color),
                                                );
                                                ui.end_row();
                                            }
                                        });
                                });
                        }
                    });
            });
    }
}

fn format_engine_badge(engine: ResolvedEngine) -> String {
    match engine {
        ResolvedEngine::WordCom => "Engine ready: Microsoft Word (1:1 Layout)".to_string(),
        ResolvedEngine::LibreOffice => "Engine ready: LibreOffice Headless".to_string(),
        ResolvedEngine::Unavailable => {
            "Engine missing: Install Microsoft Word or LibreOffice".to_string()
        }
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn open_in_file_explorer(dir: &str) {
    #[cfg(windows)]
    {
        let _ = Command::new("explorer").arg(dir).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(dir).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(dir).spawn();
    }
}
