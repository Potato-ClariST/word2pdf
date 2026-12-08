#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod converter;

use converter::{
    collect_word_files, detect_best_engine, run_batch_conversion, BatchSettings, ConflictPolicy,
    EnginePreference, ItemStatus, ProgressEvent, QueueItem, ResolvedEngine, UiLanguage,
};
use crossbeam_channel::{unbounded, Receiver};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Frame, Layout,
    Margin, ProgressBar, RichText, Stroke,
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
            .with_inner_size([900.0, 650.0])
            .with_min_inner_size([680.0, 480.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        "DocxDrop — Batch Word to PDF",
        native_options,
        Box::new(move |cc| Ok(Box::new(DocxDropApp::new(cc, startup_paths)))),
    )
}

fn configure_cjk_fonts(ctx: &egui::Context) {
    let candidates: &[&str] = if cfg!(windows) {
        &[
            r"C:\Windows\Fonts\msjh.ttc",
            r"C:\Windows\Fonts\msjh.ttf",
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\mingliu.ttc",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/STHeiti Light.ttc",
        ]
    } else {
        &[
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/noto/NotoSansTC-Regular.ttf",
        ]
    };

    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = FontDefinitions::default();
            fonts
                .font_data
                .insert("cjk_fallback".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push("cjk_fallback".to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push("cjk_fallback".to_owned());
            ctx.set_fonts(fonts);
            break;
        }
    }
}

struct DocxDropApp {
    settings: BatchSettings,
    queue: Vec<QueueItem>,
    next_id: usize,
    is_converting: bool,
    cancel_flag: Option<Arc<AtomicBool>>,
    rx: Option<Receiver<ProgressEvent>>,
    detected_engine: ResolvedEngine,
    status_banner: String,
}

impl DocxDropApp {
    fn new(cc: &eframe::CreationContext<'_>, startup_paths: Vec<PathBuf>) -> Self {
        configure_cjk_fonts(&cc.egui_ctx);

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
        let initial_banner = match settings.language {
            UiLanguage::En => "Drop Word files or folders anywhere onto this window.".to_string(),
            UiLanguage::ZhTw => "請將 Word 檔案或資料夾拖曳至此視窗任意位置。".to_string(),
        };

        let mut app = Self {
            settings,
            queue: Vec::new(),
            next_id: 1,
            is_converting: false,
            cancel_flag: None,
            rx: None,
            detected_engine,
            status_banner: initial_banner,
        };

        if !startup_paths.is_empty() {
            app.ingest_paths(&startup_paths);
        }

        app
    }

    fn lang(&self) -> UiLanguage {
        self.settings.language
    }

    fn refresh_engine(&mut self) {
        let (detected, _) = detect_best_engine(self.settings.engine_preference);
        self.detected_engine = detected;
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
        self.status_banner = if count > 0 {
            match self.lang() {
                UiLanguage::En => format!(
                    "Added {count} Word document{} to queue.",
                    if count == 1 { "" } else { "s" }
                ),
                UiLanguage::ZhTw => format!("已將 {count} 份 Word 文件加入佇列。"),
            }
        } else {
            match self.lang() {
                UiLanguage::En => {
                    "No new .docx, .doc, or .rtf files found in selection.".to_string()
                }
                UiLanguage::ZhTw => "選取範圍內沒有新的 .docx、.doc 或 .rtf 檔案。".to_string(),
            }
        };
    }

    fn start_conversion(&mut self) {
        if self.is_converting || self.queue.is_empty() {
            return;
        }
        if self.settings.output_dir.trim().is_empty() {
            self.status_banner = match self.lang() {
                UiLanguage::En => "Please choose an output folder first.".to_string(),
                UiLanguage::ZhTw => "請先選擇輸出資料夾。".to_string(),
            };
            return;
        }

        let pending: Vec<QueueItem> = self
            .queue
            .iter()
            .filter(|item| item.status == ItemStatus::Queued || item.status == ItemStatus::Error)
            .cloned()
            .collect();

        if pending.is_empty() {
            self.status_banner = match self.lang() {
                UiLanguage::En => "No queued files left to convert.".to_string(),
                UiLanguage::ZhTw => "佇列中沒有待轉換的檔案。".to_string(),
            };
            return;
        }

        for item in &mut self.queue {
            if item.status == ItemStatus::Error {
                item.status = ItemStatus::Queued;
                item.message.clear();
            }
        }

        let (tx, rx) = unbounded();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel_clone = Arc::clone(&cancel_flag);
        let settings_clone = self.settings.clone();

        self.is_converting = true;
        self.cancel_flag = Some(cancel_flag);
        self.rx = Some(rx);
        self.status_banner = match self.lang() {
            UiLanguage::En => format!("Converting {} file(s)...", pending.len()),
            UiLanguage::ZhTw => format!("正在轉換 {} 個檔案...", pending.len()),
        };

        std::thread::spawn(move || {
            run_batch_conversion(pending, settings_clone, cancel_clone, tx);
        });
    }

    fn poll_progress(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else {
            return;
        };

        let lang = self.lang();
        let mut finished = false;
        while let Ok(event) = rx.try_recv() {
            match event {
                ProgressEvent::EngineSelected(engine, threads) => {
                    self.status_banner = match (engine, lang) {
                        (ResolvedEngine::WordCom, UiLanguage::En) => {
                            "Converting using Microsoft Word COM (1:1 Layout)...".to_string()
                        }
                        (ResolvedEngine::WordCom, UiLanguage::ZhTw) => {
                            "正在使用 Microsoft Word COM 進行 1:1 原版面轉檔...".to_string()
                        }
                        (ResolvedEngine::LibreOffice, UiLanguage::En) => {
                            format!("Converting using LibreOffice ({threads} workers)...")
                        }
                        (ResolvedEngine::LibreOffice, UiLanguage::ZhTw) => {
                            format!("正在使用 LibreOffice 並行轉檔（{threads} 執行緒）...")
                        }
                        (ResolvedEngine::Unavailable, UiLanguage::En) => {
                            "No Office engine detected.".to_string()
                        }
                        (ResolvedEngine::Unavailable, UiLanguage::ZhTw) => {
                            "未偵測到 Office 轉檔引擎。".to_string()
                        }
                    };
                }
                ProgressEvent::Started { id } => {
                    if let Some(item) = self.queue.iter_mut().find(|i| i.id == id) {
                        item.status = ItemStatus::Converting;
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
                    self.status_banner = match (cancelled, lang) {
                        (true, UiLanguage::En) => {
                            format!("Cancelled. {done_count} converted, {err_count} errors.")
                        }
                        (true, UiLanguage::ZhTw) => {
                            format!("已取消。完成 {done_count} 個，錯誤 {err_count} 個。")
                        }
                        (false, UiLanguage::En) => {
                            format!("Finished: {done_count} converted, {err_count} errors.")
                        }
                        (false, UiLanguage::ZhTw) => {
                            format!("轉檔完成：成功 {done_count} 個，失敗 {err_count} 個。")
                        }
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
        let lang = self.lang();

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
                    let subtitle = match lang {
                        UiLanguage::En => "Batch Word to PDF",
                        UiLanguage::ZhTw => "Word 批次轉 PDF 工具",
                    };
                    ui.label(
                        RichText::new(subtitle)
                            .size(13.0)
                            .color(Color32::from_rgb(100, 116, 139)),
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let toggle_label = match lang {
                            UiLanguage::En => "繁體中文",
                            UiLanguage::ZhTw => "English",
                        };
                        if ui.button(toggle_label).clicked() {
                            self.settings.language = match lang {
                                UiLanguage::En => UiLanguage::ZhTw,
                                UiLanguage::ZhTw => UiLanguage::En,
                            };
                            if self.queue.is_empty() && !self.is_converting {
                                self.status_banner = match self.settings.language {
                                    UiLanguage::En => {
                                        "Drop Word files or folders anywhere onto this window."
                                            .to_string()
                                    }
                                    UiLanguage::ZhTw => {
                                        "請將 Word 檔案或資料夾拖曳至此視窗任意位置。".to_string()
                                    }
                                };
                            }
                        }

                        ui.separator();

                        let badge_color = match self.detected_engine {
                            ResolvedEngine::Unavailable => Color32::from_rgb(220, 38, 38),
                            _ => Color32::from_rgb(22, 163, 74),
                        };
                        ui.label(
                            RichText::new(format_engine_badge(self.detected_engine, lang))
                                .size(12.0)
                                .color(badge_color),
                        );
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
                        ui.set_width(390.0);
                        ui.label(
                            RichText::new(&self.status_banner)
                                .size(12.5)
                                .color(Color32::from_rgb(51, 65, 85)),
                        );
                        ui.add_space(4.0);
                        let progress_text = match lang {
                            UiLanguage::En => format!("{completed} / {total} processed"),
                            UiLanguage::ZhTw => format!("已完成 {completed} / {total} 個"),
                        };
                        ui.add(
                            ProgressBar::new(progress)
                                .text(progress_text)
                                .desired_width(390.0),
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.is_converting {
                            let cancel_lbl = match lang {
                                UiLanguage::En => "Cancel",
                                UiLanguage::ZhTw => "取消",
                            };
                            if ui.button(cancel_lbl).clicked() {
                                if let Some(flag) = &self.cancel_flag {
                                    flag.store(true, Ordering::Relaxed);
                                }
                            }
                        } else {
                            let can_convert = !self.queue.is_empty()
                                && !self.settings.output_dir.trim().is_empty()
                                && self.detected_engine != ResolvedEngine::Unavailable;

                            let convert_lbl = match lang {
                                UiLanguage::En => "Convert to PDF",
                                UiLanguage::ZhTw => "開始轉成 PDF",
                            };
                            let convert_btn = egui::Button::new(
                                RichText::new(convert_lbl).color(Color32::WHITE).strong(),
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

                            let clear_lbl = match lang {
                                UiLanguage::En => "Clear Queue",
                                UiLanguage::ZhTw => "清空清單",
                            };
                            if ui
                                .add_enabled(
                                    !self.queue.is_empty(),
                                    egui::Button::new(clear_lbl).min_size(egui::vec2(96.0, 34.0)),
                                )
                                .clicked()
                            {
                                self.queue.clear();
                                self.status_banner = match lang {
                                    UiLanguage::En => {
                                        "Queue cleared. Drop Word files to begin.".to_string()
                                    }
                                    UiLanguage::ZhTw => {
                                        "已清空清單，請拖入 Word 檔案開始轉檔。".to_string()
                                    }
                                };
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
                // Output Directory & Settings Card
                Frame::new()
                    .fill(Color32::WHITE)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(226, 232, 240)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let out_lbl = match lang {
                                UiLanguage::En => "Output Folder:",
                                UiLanguage::ZhTw => "輸出資料夾：",
                            };
                            let hint = match lang {
                                UiLanguage::En => "Choose where PDF files will be saved...",
                                UiLanguage::ZhTw => "選擇要儲存 PDF 的目標資料夾...",
                            };
                            let browse_lbl = match lang {
                                UiLanguage::En => "Browse...",
                                UiLanguage::ZhTw => "瀏覽...",
                            };
                            let open_lbl = match lang {
                                UiLanguage::En => "Open Folder",
                                UiLanguage::ZhTw => "開啟資料夾",
                            };

                            ui.label(
                                RichText::new(out_lbl)
                                    .strong()
                                    .color(Color32::from_rgb(15, 23, 42)),
                            );
                            let edit = egui::TextEdit::singleline(&mut self.settings.output_dir)
                                .hint_text(hint)
                                .desired_width(ui.available_width() - 210.0);
                            ui.add_enabled(!self.is_converting, edit);

                            if ui
                                .add_enabled(!self.is_converting, egui::Button::new(browse_lbl))
                                .clicked()
                            {
                                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                    self.settings.output_dir = folder.to_string_lossy().to_string();
                                }
                            }

                            let out_exists = !self.settings.output_dir.trim().is_empty()
                                && PathBuf::from(&self.settings.output_dir).exists();
                            if ui
                                .add_enabled(out_exists, egui::Button::new(open_lbl))
                                .clicked()
                            {
                                open_in_file_explorer(&self.settings.output_dir);
                            }
                        });

                        ui.add_space(10.0);

                        ui.horizontal_wrapped(|ui| {
                            ui.add_enabled_ui(!self.is_converting, |ui| {
                                let mirror_lbl = match lang {
                                    UiLanguage::En => "Mirror subfolder structure",
                                    UiLanguage::ZhTw => "保留子資料夾階層結構",
                                };
                                ui.checkbox(&mut self.settings.mirror_subfolders, mirror_lbl);

                                ui.separator();
                                ui.label(match lang {
                                    UiLanguage::En => "If PDF exists:",
                                    UiLanguage::ZhTw => "檔案重複時：",
                                });
                                egui::ComboBox::from_id_salt("conflict_policy")
                                    .selected_text(self.settings.conflict_policy.label(lang))
                                    .show_ui(ui, |ui| {
                                        for policy in [
                                            ConflictPolicy::Overwrite,
                                            ConflictPolicy::SkipExisting,
                                            ConflictPolicy::AutoRename,
                                        ] {
                                            ui.selectable_value(
                                                &mut self.settings.conflict_policy,
                                                policy,
                                                policy.label(lang),
                                            );
                                        }
                                    });

                                ui.separator();
                                ui.label(match lang {
                                    UiLanguage::En => "Engine:",
                                    UiLanguage::ZhTw => "轉檔引擎：",
                                });
                                let prev_engine = self.settings.engine_preference;
                                egui::ComboBox::from_id_salt("engine_pref")
                                    .selected_text(self.settings.engine_preference.label(lang))
                                    .show_ui(ui, |ui| {
                                        for pref in [
                                            EnginePreference::Auto,
                                            EnginePreference::WordCom,
                                            EnginePreference::LibreOffice,
                                        ] {
                                            ui.selectable_value(
                                                &mut self.settings.engine_preference,
                                                pref,
                                                pref.label(lang),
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
                            let queue_title = match lang {
                                UiLanguage::En => format!("Word Files ({})", self.queue.len()),
                                UiLanguage::ZhTw => format!("Word 檔案 ({})", self.queue.len()),
                            };
                            let queue_hint = match lang {
                                UiLanguage::En => "Drag & drop .docx / .doc files or folders here",
                                UiLanguage::ZhTw => "將 .docx / .doc 檔案或資料夾拖曳至此處",
                            };
                            let add_folder_lbl = match lang {
                                UiLanguage::En => "+ Add Folder",
                                UiLanguage::ZhTw => "+ 新增資料夾",
                            };
                            let add_files_lbl = match lang {
                                UiLanguage::En => "+ Add Files",
                                UiLanguage::ZhTw => "+ 新增檔案",
                            };

                            ui.label(
                                RichText::new(queue_title)
                                    .strong()
                                    .color(Color32::from_rgb(15, 23, 42)),
                            );
                            ui.label(
                                RichText::new(queue_hint)
                                    .size(12.0)
                                    .color(Color32::from_rgb(100, 116, 139)),
                            );

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add_enabled(
                                        !self.is_converting,
                                        egui::Button::new(add_folder_lbl),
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
                                        egui::Button::new(add_files_lbl),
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
                                    let empty_title = match lang {
                                        UiLanguage::En => "Drop your Word files or folders here",
                                        UiLanguage::ZhTw => "將 Word 檔案或資料夾拖曳到此處",
                                    };
                                    let empty_sub = match lang {
                                        UiLanguage::En => "Supports .docx, .doc, and .rtf. Subfolders are scanned automatically.",
                                        UiLanguage::ZhTw => "支援 .docx、.doc 與 .rtf 格式，並會自動掃描所有子資料夾。",
                                    };
                                    ui.label(
                                        RichText::new(empty_title)
                                            .size(16.0)
                                            .strong()
                                            .color(Color32::from_rgb(30, 41, 59)),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(empty_sub)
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
                                            ui.label(
                                                RichText::new(match lang {
                                                    UiLanguage::En => "Document",
                                                    UiLanguage::ZhTw => "文件名稱",
                                                })
                                                .strong()
                                                .size(12.0),
                                            );
                                            ui.label(
                                                RichText::new(match lang {
                                                    UiLanguage::En => "Subfolder",
                                                    UiLanguage::ZhTw => "子資料夾",
                                                })
                                                .strong()
                                                .size(12.0),
                                            );
                                            ui.label(
                                                RichText::new(match lang {
                                                    UiLanguage::En => "Size",
                                                    UiLanguage::ZhTw => "檔案大小",
                                                })
                                                .strong()
                                                .size(12.0),
                                            );
                                            ui.label(
                                                RichText::new(match lang {
                                                    UiLanguage::En => "Status",
                                                    UiLanguage::ZhTw => "狀態",
                                                })
                                                .strong()
                                                .size(12.0),
                                            );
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

                                                let (status_color, label) = match (&item.status, lang) {
                                                    (ItemStatus::Queued, UiLanguage::En) => {
                                                        (Color32::from_rgb(100, 116, 139), "Queued".to_string())
                                                    }
                                                    (ItemStatus::Queued, UiLanguage::ZhTw) => {
                                                        (Color32::from_rgb(100, 116, 139), "等待中".to_string())
                                                    }
                                                    (ItemStatus::Converting, UiLanguage::En) => {
                                                        (Color32::from_rgb(194, 65, 12), "Converting...".to_string())
                                                    }
                                                    (ItemStatus::Converting, UiLanguage::ZhTw) => {
                                                        (Color32::from_rgb(194, 65, 12), "轉換中...".to_string())
                                                    }
                                                    (ItemStatus::Done, UiLanguage::En) => (
                                                        Color32::from_rgb(22, 163, 74),
                                                        format!("Done ({} ms)", item.duration_ms.unwrap_or(0)),
                                                    ),
                                                    (ItemStatus::Done, UiLanguage::ZhTw) => (
                                                        Color32::from_rgb(22, 163, 74),
                                                        format!("完成 ({} ms)", item.duration_ms.unwrap_or(0)),
                                                    ),
                                                    (ItemStatus::Skipped, UiLanguage::En) => {
                                                        (Color32::from_rgb(217, 119, 6), "Skipped".to_string())
                                                    }
                                                    (ItemStatus::Skipped, UiLanguage::ZhTw) => {
                                                        (Color32::from_rgb(217, 119, 6), "已略過".to_string())
                                                    }
                                                    (ItemStatus::Error, UiLanguage::En) => (
                                                        Color32::from_rgb(220, 38, 38),
                                                        format!("Error: {}", item.message),
                                                    ),
                                                    (ItemStatus::Error, UiLanguage::ZhTw) => (
                                                        Color32::from_rgb(220, 38, 38),
                                                        format!("錯誤：{}", item.message),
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

fn format_engine_badge(engine: ResolvedEngine, lang: UiLanguage) -> &'static str {
    match (engine, lang) {
        (ResolvedEngine::WordCom, UiLanguage::En) => "Engine ready: Microsoft Word (1:1 Layout)",
        (ResolvedEngine::WordCom, UiLanguage::ZhTw) => "引擎就緒：Microsoft Word（原版面 1:1）",
        (ResolvedEngine::LibreOffice, UiLanguage::En) => "Engine ready: LibreOffice Headless",
        (ResolvedEngine::LibreOffice, UiLanguage::ZhTw) => "引擎就緒：LibreOffice 無頭模式",
        (ResolvedEngine::Unavailable, UiLanguage::En) => {
            "Engine missing: Install Microsoft Word or LibreOffice"
        }
        (ResolvedEngine::Unavailable, UiLanguage::ZhTw) => {
            "找不到引擎：請安裝 Microsoft Word 或 LibreOffice"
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
