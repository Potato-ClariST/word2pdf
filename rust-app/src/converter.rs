use std::collections::{HashSet, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiLanguage {
    En = 0,
    ZhTw = 1,
}

impl UiLanguage {
    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => UiLanguage::ZhTw,
            _ => UiLanguage::En,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictPolicy {
    Overwrite = 0,
    SkipExisting = 1,
    AutoRename = 2,
}

impl ConflictPolicy {
    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => ConflictPolicy::SkipExisting,
            2 => ConflictPolicy::AutoRename,
            _ => ConflictPolicy::Overwrite,
        }
    }

    pub fn label(self, lang: UiLanguage) -> &'static str {
        match (self, lang) {
            (ConflictPolicy::Overwrite, UiLanguage::En) => "Overwrite existing PDF",
            (ConflictPolicy::SkipExisting, UiLanguage::En) => "Skip existing PDF",
            (ConflictPolicy::AutoRename, UiLanguage::En) => "Auto-rename (1), (2)",
            (ConflictPolicy::Overwrite, UiLanguage::ZhTw) => "覆蓋現有 PDF",
            (ConflictPolicy::SkipExisting, UiLanguage::ZhTw) => "略過現有 PDF",
            (ConflictPolicy::AutoRename, UiLanguage::ZhTw) => "自動重新命名 (1), (2)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnginePreference {
    Auto = 0,
    WordCom = 1,
    LibreOffice = 2,
}

impl EnginePreference {
    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => EnginePreference::WordCom,
            2 => EnginePreference::LibreOffice,
            _ => EnginePreference::Auto,
        }
    }

    pub fn label(self, lang: UiLanguage) -> &'static str {
        match (self, lang) {
            (EnginePreference::Auto, UiLanguage::En) => "Auto (MS Word COM or LibreOffice)",
            (EnginePreference::WordCom, UiLanguage::En) => "Microsoft Word (COM)",
            (EnginePreference::LibreOffice, UiLanguage::En) => "LibreOffice Headless (Parallel)",
            (EnginePreference::Auto, UiLanguage::ZhTw) => "自動偵測（MS Word 或 LibreOffice）",
            (EnginePreference::WordCom, UiLanguage::ZhTw) => "Microsoft Word（COM 自動化）",
            (EnginePreference::LibreOffice, UiLanguage::ZhTw) => "LibreOffice 無頭模式（並行）",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedEngine {
    WordCom,
    LibreOffice,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemStatus {
    Queued,
    Converting,
    Done,
    Skipped,
    Error,
}

#[derive(Debug, Clone)]
pub struct QueueItem {
    pub id: usize,
    pub source_path: PathBuf,
    pub root_base: PathBuf,
    pub file_name: String,
    pub relative_subdir: PathBuf,
    pub size_bytes: u64,
    pub status: ItemStatus,
    pub duration_ms: Option<u64>,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct BatchSettings {
    pub output_dir: String,
    pub mirror_subfolders: bool,
    pub conflict_policy: ConflictPolicy,
    pub engine_preference: EnginePreference,
    pub worker_threads: usize,
    pub language: UiLanguage,
}

impl Default for BatchSettings {
    fn default() -> Self {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(1, 2))
            .unwrap_or(2);
        Self {
            output_dir: String::new(),
            mirror_subfolders: true,
            conflict_policy: ConflictPolicy::Overwrite,
            engine_preference: EnginePreference::Auto,
            worker_threads: threads,
            language: UiLanguage::En,
        }
    }
}

impl BatchSettings {
    fn config_path() -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)?;
        Some(base.join("DocxDrop").join("settings.ini"))
    }

    pub fn load() -> Self {
        let mut settings = Self::default();
        let Some(path) = Self::config_path() else {
            return settings;
        };
        let Ok(raw) = fs::read_to_string(path) else {
            return settings;
        };
        for line in raw.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k.trim() {
                "output_dir" => settings.output_dir = v.trim().to_string(),
                "mirror_subfolders" => settings.mirror_subfolders = v.trim() != "0",
                "conflict_policy" => {
                    if let Ok(idx) = v.trim().parse::<usize>() {
                        settings.conflict_policy = ConflictPolicy::from_index(idx);
                    }
                }
                "engine_preference" => {
                    if let Ok(idx) = v.trim().parse::<usize>() {
                        settings.engine_preference = EnginePreference::from_index(idx);
                    }
                }
                "worker_threads" => {
                    if let Ok(n) = v.trim().parse::<usize>() {
                        settings.worker_threads = n.clamp(1, 4);
                    }
                }
                "language" => {
                    if let Ok(idx) = v.trim().parse::<usize>() {
                        settings.language = UiLanguage::from_index(idx);
                    }
                }
                _ => {}
            }
        }
        settings
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let body = format!(
            "output_dir={}\nmirror_subfolders={}\nconflict_policy={}\nengine_preference={}\nworker_threads={}\nlanguage={}\n",
            self.output_dir.replace(['\r', '\n'], ""),
            if self.mirror_subfolders { 1 } else { 0 },
            self.conflict_policy as usize,
            self.engine_preference as usize,
            self.worker_threads,
            self.language as usize,
        );
        let _ = fs::write(path, body);
    }
}

#[derive(Debug, Clone)]
pub enum ProgressEvent {
    EngineSelected(ResolvedEngine, usize),
    Started { id: usize },
    Finished {
        id: usize,
        status: ItemStatus,
        duration_ms: u64,
        message: String,
    },
    BatchComplete { cancelled: bool },
}

pub fn is_supported_word_file(path: &Path) -> bool {
    let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if file_name.starts_with("~$") || file_name.starts_with('.') {
        return false;
    }
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(ext.to_ascii_lowercase().as_str(), "docx" | "doc" | "rtf")
}

fn scan_dir_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Ok(ft) = entry.file_type() {
            if ft.is_dir() && !ft.is_symlink() {
                scan_dir_recursive(&path, out);
            } else if ft.is_file() && is_supported_word_file(&path) {
                out.push(path);
            }
        }
    }
}

pub fn collect_word_files(
    dropped_paths: &[PathBuf],
    existing_sources: &HashSet<PathBuf>,
    next_id: &mut usize,
) -> Vec<QueueItem> {
    let mut seen = existing_sources.clone();
    let mut items = Vec::new();

    for input_path in dropped_paths {
        if input_path.is_dir() {
            let base = input_path.clone();
            let mut found = Vec::new();
            scan_dir_recursive(input_path, &mut found);
            for path in found {
                if seen.insert(path.clone()) {
                    let size_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                    let file_name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "document.docx".to_string());
                    let rel_parent = path
                        .strip_prefix(&base)
                        .ok()
                        .and_then(|p| p.parent())
                        .map(|p| p.to_path_buf())
                        .unwrap_or_default();

                    items.push(QueueItem {
                        id: *next_id,
                        source_path: path,
                        root_base: base.clone(),
                        file_name,
                        relative_subdir: rel_parent,
                        size_bytes,
                        status: ItemStatus::Queued,
                        duration_ms: None,
                        message: String::new(),
                    });
                    *next_id += 1;
                }
            }
        } else if input_path.is_file()
            && is_supported_word_file(input_path)
            && seen.insert(input_path.clone())
        {
            let size_bytes = fs::metadata(input_path).map(|m| m.len()).unwrap_or(0);
            let file_name = input_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "document.docx".to_string());
            let base = input_path
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_default();

            items.push(QueueItem {
                id: *next_id,
                source_path: input_path.clone(),
                root_base: base,
                file_name,
                relative_subdir: PathBuf::new(),
                size_bytes,
                status: ItemStatus::Queued,
                duration_ms: None,
                message: String::new(),
            });
            *next_id += 1;
        }
    }

    items
}

pub fn resolve_output_pdf_path(
    item: &QueueItem,
    output_root: &Path,
    mirror_subfolders: bool,
    policy: ConflictPolicy,
) -> Option<PathBuf> {
    let mut target_dir = output_root.to_path_buf();
    if mirror_subfolders && !item.relative_subdir.as_os_str().is_empty() {
        target_dir.push(&item.relative_subdir);
    }

    let stem = item
        .source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("document");
    let candidate = target_dir.join(format!("{stem}.pdf"));

    match policy {
        ConflictPolicy::Overwrite => Some(candidate),
        ConflictPolicy::SkipExisting => {
            if candidate.exists() {
                None
            } else {
                Some(candidate)
            }
        }
        ConflictPolicy::AutoRename => {
            if !candidate.exists() {
                return Some(candidate);
            }
            for idx in 1..=9999 {
                let renamed = target_dir.join(format!("{stem} ({idx}).pdf"));
                if !renamed.exists() {
                    return Some(renamed);
                }
            }
            Some(candidate)
        }
    }
}

pub fn find_libreoffice_binary() -> Option<PathBuf> {
    let candidates: &[&str] = if cfg!(windows) {
        &[
            r"C:\Program Files\LibreOffice\program\soffice.exe",
            r"C:\Program Files (x86)\LibreOffice\program\soffice.exe",
        ]
    } else if cfg!(target_os = "macos") {
        &["/Applications/LibreOffice.app/Contents/MacOS/soffice"]
    } else {
        &["/usr/bin/soffice", "/usr/bin/libreoffice", "/usr/local/bin/soffice"]
    };

    for path in candidates {
        let pb = PathBuf::from(path);
        if pb.exists() {
            return Some(pb);
        }
    }

    let cmd_name = if cfg!(windows) { "soffice.exe" } else { "soffice" };
    let which_cmd = if cfg!(windows) { "where" } else { "which" };
    let mut cmd = Command::new(which_cmd);
    cmd.arg(cmd_name);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    if let Ok(output) = cmd.output() {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if let Some(first_line) = stdout.lines().next() {
                let pb = PathBuf::from(first_line.trim());
                if pb.exists() {
                    return Some(pb);
                }
            }
        }
    }

    None
}

pub fn is_ms_word_available() -> bool {
    if !cfg!(windows) {
        return false;
    }

    let mut cmd = Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        "if (Test-Path 'HKLM:\\SOFTWARE\\Classes\\Word.Application') { 'OK' }",
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    match cmd.output() {
        Ok(out) => out.status.success() && String::from_utf8_lossy(&out.stdout).contains("OK"),
        Err(_) => false,
    }
}

pub fn detect_best_engine(pref: EnginePreference) -> (ResolvedEngine, Option<PathBuf>) {
    let lo_path = find_libreoffice_binary();
    let has_word = is_ms_word_available();

    match pref {
        EnginePreference::Auto => {
            if has_word {
                (ResolvedEngine::WordCom, lo_path)
            } else if lo_path.is_some() {
                (ResolvedEngine::LibreOffice, lo_path)
            } else {
                (ResolvedEngine::Unavailable, None)
            }
        }
        EnginePreference::WordCom => {
            if has_word {
                (ResolvedEngine::WordCom, lo_path)
            } else {
                (ResolvedEngine::Unavailable, lo_path)
            }
        }
        EnginePreference::LibreOffice => {
            if lo_path.is_some() {
                (ResolvedEngine::LibreOffice, lo_path)
            } else {
                (ResolvedEngine::Unavailable, None)
            }
        }
    }
}

pub fn run_batch_conversion(
    items: Vec<QueueItem>,
    settings: BatchSettings,
    cancel_flag: Arc<AtomicBool>,
    tx: Sender<ProgressEvent>,
    notify_ui: impl Fn() + Send + Sync,
) {
    let emit = |ev: ProgressEvent| {
        let _ = tx.send(ev);
        notify_ui();
    };

    let output_root = PathBuf::from(&settings.output_dir);
    if let Err(err) = fs::create_dir_all(&output_root) {
        for item in items {
            emit(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Error,
                duration_ms: 0,
                message: format!("Failed to create output folder: {err}"),
            });
        }
        emit(ProgressEvent::BatchComplete { cancelled: false });
        return;
    }

    let (engine, lo_binary) = detect_best_engine(settings.engine_preference);
    match engine {
        ResolvedEngine::WordCom => {
            emit(ProgressEvent::EngineSelected(ResolvedEngine::WordCom, 1));
            run_word_com_batch(&items, &output_root, &settings, &cancel_flag, &emit);
        }
        ResolvedEngine::LibreOffice => {
            if let Some(soffice) = lo_binary {
                emit(ProgressEvent::EngineSelected(
                    ResolvedEngine::LibreOffice,
                    settings.worker_threads,
                ));
                run_libreoffice_batch(
                    &items,
                    &soffice,
                    &output_root,
                    &settings,
                    &cancel_flag,
                    &emit,
                );
            }
        }
        ResolvedEngine::Unavailable => {
            emit(ProgressEvent::EngineSelected(ResolvedEngine::Unavailable, 0));
            let err_msg = match settings.language {
                UiLanguage::En => "Install Microsoft Word or LibreOffice to convert documents.",
                UiLanguage::ZhTw => "請先安裝 Microsoft Word 或 LibreOffice 以進行轉檔。",
            };
            for item in items {
                emit(ProgressEvent::Finished {
                    id: item.id,
                    status: ItemStatus::Error,
                    duration_ms: 0,
                    message: err_msg.to_string(),
                });
            }
        }
    }

    emit(ProgressEvent::BatchComplete {
        cancelled: cancel_flag.load(Ordering::Relaxed),
    });
}

fn run_word_com_batch(
    items: &[QueueItem],
    output_root: &Path,
    settings: &BatchSettings,
    cancel_flag: &Arc<AtomicBool>,
    emit: &impl Fn(ProgressEvent),
) {
    let ps_script = r#"
[Console]::InputEncoding = [System.Text.Encoding]::UTF8
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$ErrorActionPreference = 'Stop'

$word = $null
try {
    $word = New-Object -ComObject Word.Application
    $word.Visible = $false
    $word.DisplayAlerts = 0
} catch {
    Write-Output ("FATAL|" + $_.Exception.Message.Replace("`r", " ").Replace("`n", " "))
    [Console]::Out.Flush()
    exit 1
}

Write-Output "READY"
[Console]::Out.Flush()

$processed = 0
while ($null -ne ($line = [Console]::In.ReadLine())) {
    if ($line -eq "__QUIT__") { break }
    $parts = $line -split "`t", 2
    if ($parts.Length -lt 2) {
        Write-Output "ERR|Invalid request payload"
        [Console]::Out.Flush()
        continue
    }
    $src = $parts[0]
    $dst = $parts[1]
    $doc = $null
    try {
        $doc = $word.Documents.Open($src, $false, $true, $false)
        $doc.ExportAsFixedFormat($dst, 17, $false, 0, 0, 1, 1, 0, $true, $true, 0, $true, $true, $false)
        $doc.Close($false)
        [System.Runtime.InteropServices.Marshal]::ReleaseComObject($doc) | Out-Null
        $doc = $null
        Write-Output "OK"
    } catch {
        if ($null -ne $doc) {
            try { $doc.Close($false) } catch {}
            try { [System.Runtime.InteropServices.Marshal]::ReleaseComObject($doc) | Out-Null } catch {}
        }
        Write-Output ("ERR|" + $_.Exception.Message.Replace("`r", " ").Replace("`n", " "))
    }
    $processed++
    if ($processed % 15 -eq 0) {
        [GC]::Collect()
        [GC]::WaitForPendingFinalizers()
    }
    [Console]::Out.Flush()
}

if ($null -ne $word) {
    try { $word.Quit($false) } catch {}
    try { [System.Runtime.InteropServices.Marshal]::ReleaseComObject($word) | Out-Null } catch {}
}
"#;

    let mut cmd = Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        ps_script,
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let Ok(mut child) = cmd.spawn() else {
        for item in items {
            emit(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Error,
                duration_ms: 0,
                message: "Unable to start PowerShell Word automation host.".to_string(),
            });
        }
        return;
    };

    let mut stdin = child.stdin.take().expect("stdin piped");
    let stdout = child.stdout.take().expect("stdout piped");
    let mut reader = BufReader::new(stdout);

    let mut ready_line = String::new();
    let startup_ok = reader.read_line(&mut ready_line).is_ok() && ready_line.trim() == "READY";
    if !startup_ok {
        let err_msg = ready_line
            .trim()
            .strip_prefix("FATAL|")
            .unwrap_or("Failed to initialize Microsoft Word COM session.")
            .to_string();
        for item in items {
            emit(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Error,
                duration_ms: 0,
                message: err_msg.clone(),
            });
        }
        let _ = child.kill();
        let _ = child.wait();
        return;
    }

    for item in items {
        if cancel_flag.load(Ordering::Relaxed) {
            break;
        }

        let Some(target_pdf) = resolve_output_pdf_path(
            item,
            output_root,
            settings.mirror_subfolders,
            settings.conflict_policy,
        ) else {
            emit(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Skipped,
                duration_ms: 0,
                message: String::new(),
            });
            continue;
        };

        if let Some(parent) = target_pdf.parent() {
            if let Err(err) = fs::create_dir_all(parent) {
                emit(ProgressEvent::Finished {
                    id: item.id,
                    status: ItemStatus::Error,
                    duration_ms: 0,
                    message: format!("Cannot create folder: {err}"),
                });
                continue;
            }
        }

        emit(ProgressEvent::Started { id: item.id });
        let start = Instant::now();

        let src_abs = fs::canonicalize(&item.source_path).unwrap_or_else(|_| item.source_path.clone());
        let src_str = strip_win_extended_prefix(&src_abs);
        let dst_str = target_pdf.to_string_lossy().to_string();

        if writeln!(stdin, "{src_str}\t{dst_str}").is_err() || stdin.flush().is_err() {
            emit(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Error,
                duration_ms: start.elapsed().as_millis() as u64,
                message: "Word automation pipe disconnected.".to_string(),
            });
            break;
        }

        let mut resp = String::new();
        if reader.read_line(&mut resp).is_err() {
            emit(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Error,
                duration_ms: start.elapsed().as_millis() as u64,
                message: "No response from Microsoft Word.".to_string(),
            });
            break;
        }

        let elapsed = start.elapsed().as_millis() as u64;
        let trimmed = resp.trim();
        if trimmed == "OK" {
            emit(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Done,
                duration_ms: elapsed,
                message: String::new(),
            });
        } else {
            let msg = trimmed
                .strip_prefix("ERR|")
                .unwrap_or("Word export failed")
                .to_string();
            emit(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Error,
                duration_ms: elapsed,
                message: msg,
            });
        }
    }

    let _ = writeln!(stdin, "__QUIT__");
    let _ = stdin.flush();
    drop(stdin);
    let _ = child.wait();
}

fn run_libreoffice_batch(
    items: &[QueueItem],
    soffice: &Path,
    output_root: &Path,
    settings: &BatchSettings,
    cancel_flag: &Arc<AtomicBool>,
    emit: &(impl Fn(ProgressEvent) + Send + Sync),
) {
    let queue = Mutex::new(items.iter().cloned().collect::<VecDeque<_>>());
    let worker_counter = AtomicUsize::new(1);
    let worker_count = settings.worker_threads.clamp(1, 4).min(items.len().max(1));

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| loop {
                if cancel_flag.load(Ordering::Relaxed) {
                    break;
                }
                let next_item = {
                    let mut guard = queue.lock().unwrap();
                    guard.pop_front()
                };
                let Some(item) = next_item else {
                    break;
                };

                let Some(target_pdf) = resolve_output_pdf_path(
                    &item,
                    output_root,
                    settings.mirror_subfolders,
                    settings.conflict_policy,
                ) else {
                    emit(ProgressEvent::Finished {
                        id: item.id,
                        status: ItemStatus::Skipped,
                        duration_ms: 0,
                        message: String::new(),
                    });
                    continue;
                };

                if let Some(parent) = target_pdf.parent() {
                    if let Err(err) = fs::create_dir_all(parent) {
                        emit(ProgressEvent::Finished {
                            id: item.id,
                            status: ItemStatus::Error,
                            duration_ms: 0,
                            message: format!("Cannot create folder: {err}"),
                        });
                        continue;
                    }
                }

                emit(ProgressEvent::Started { id: item.id });
                let start = Instant::now();

                let job_id = worker_counter.fetch_add(1, Ordering::Relaxed);
                let temp_root = std::env::temp_dir().join(format!(
                    "docxdrop_{}_{}",
                    std::process::id(),
                    job_id
                ));
                let profile_dir = temp_root.join("lo_profile");
                let temp_out_dir = temp_root.join("out");

                if let Err(err) =
                    fs::create_dir_all(&profile_dir).and_then(|_| fs::create_dir_all(&temp_out_dir))
                {
                    emit(ProgressEvent::Finished {
                        id: item.id,
                        status: ItemStatus::Error,
                        duration_ms: start.elapsed().as_millis() as u64,
                        message: format!("Temp workspace error: {err}"),
                    });
                    continue;
                }

                let profile_url = path_to_file_url(&profile_dir);
                let mut cmd = Command::new(soffice);
                cmd.arg("--headless")
                    .arg("--norestore")
                    .arg("--nolockcheck")
                    .arg(format!("-env:UserInstallation={profile_url}"))
                    .arg("--convert-to")
                    .arg("pdf")
                    .arg("--outdir")
                    .arg(&temp_out_dir)
                    .arg(&item.source_path);
                #[cfg(windows)]
                cmd.creation_flags(CREATE_NO_WINDOW);

                let result = cmd.output();
                let elapsed = start.elapsed().as_millis() as u64;

                match result {
                    Ok(output) if output.status.success() => {
                        let stem = item
                            .source_path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("document");
                        let generated_pdf = temp_out_dir.join(format!("{stem}.pdf"));

                        if generated_pdf.exists() {
                            if let Err(err) = move_file_replacing(&generated_pdf, &target_pdf) {
                                emit(ProgressEvent::Finished {
                                    id: item.id,
                                    status: ItemStatus::Error,
                                    duration_ms: elapsed,
                                    message: format!("Failed writing PDF: {err}"),
                                });
                            } else {
                                emit(ProgressEvent::Finished {
                                    id: item.id,
                                    status: ItemStatus::Done,
                                    duration_ms: elapsed,
                                    message: String::new(),
                                });
                            }
                        } else {
                            emit(ProgressEvent::Finished {
                                id: item.id,
                                status: ItemStatus::Error,
                                duration_ms: elapsed,
                                message: "LibreOffice did not produce a PDF file.".to_string(),
                            });
                        }
                    }
                    Ok(output) => {
                        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                        let msg = if stderr.is_empty() {
                            format!("LibreOffice exited with code {}", output.status)
                        } else {
                            stderr
                        };
                        emit(ProgressEvent::Finished {
                            id: item.id,
                            status: ItemStatus::Error,
                            duration_ms: elapsed,
                            message: msg,
                        });
                    }
                    Err(err) => {
                        emit(ProgressEvent::Finished {
                            id: item.id,
                            status: ItemStatus::Error,
                            duration_ms: elapsed,
                            message: format!("Failed to start LibreOffice: {err}"),
                        });
                    }
                }

                let _ = fs::remove_dir_all(&temp_root);
            });
        }
    });
}

fn move_file_replacing(src: &Path, dst: &Path) -> std::io::Result<()> {
    if dst.exists() {
        let _ = fs::remove_file(dst);
    }
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(src, dst)?;
            let _ = fs::remove_file(src);
            Ok(())
        }
    }
}

fn strip_win_extended_prefix(path: &Path) -> String {
    let raw = path.to_string_lossy().to_string();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

fn path_to_file_url(path: &Path) -> String {
    let clean = strip_win_extended_prefix(path).replace('\\', "/");
    if clean.starts_with('/') {
        format!("file://{clean}")
    } else {
        format!("file:///{clean}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("docxdrop_test_{name}_{nanos}"))
    }

    #[test]
    fn filters_word_files_and_ignores_temp_locks() {
        assert!(is_supported_word_file(Path::new("Contract.docx")));
        assert!(is_supported_word_file(Path::new("Legacy.DOC")));
        assert!(is_supported_word_file(Path::new("Memo.rtf")));
        assert!(!is_supported_word_file(Path::new("~$Contract.docx")));
        assert!(!is_supported_word_file(Path::new(".hidden.docx")));
        assert!(!is_supported_word_file(Path::new("Already.pdf")));
    }

    #[test]
    fn resolves_mirrored_and_flat_output_paths() {
        let root = unique_temp_dir("mirror");
        fs::create_dir_all(&root).unwrap();

        let item = QueueItem {
            id: 1,
            source_path: PathBuf::from("input/Q4/Report.docx"),
            root_base: PathBuf::from("input"),
            file_name: "Report.docx".to_string(),
            relative_subdir: PathBuf::from("Q4"),
            size_bytes: 1024,
            status: ItemStatus::Queued,
            duration_ms: None,
            message: String::new(),
        };

        let mirrored = resolve_output_pdf_path(&item, &root, true, ConflictPolicy::Overwrite).unwrap();
        assert_eq!(mirrored, root.join("Q4").join("Report.pdf"));

        let flat = resolve_output_pdf_path(&item, &root, false, ConflictPolicy::Overwrite).unwrap();
        assert_eq!(flat, root.join("Report.pdf"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn conflict_policies_skip_and_autorename() {
        let root = unique_temp_dir("conflict");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("Invoice.pdf"), b"%PDF-1.4").unwrap();

        let item = QueueItem {
            id: 2,
            source_path: PathBuf::from("Invoice.docx"),
            root_base: PathBuf::new(),
            file_name: "Invoice.docx".to_string(),
            relative_subdir: PathBuf::new(),
            size_bytes: 512,
            status: ItemStatus::Queued,
            duration_ms: None,
            message: String::new(),
        };

        assert!(resolve_output_pdf_path(&item, &root, false, ConflictPolicy::SkipExisting).is_none());

        let renamed =
            resolve_output_pdf_path(&item, &root, false, ConflictPolicy::AutoRename).unwrap();
        assert_eq!(renamed, root.join("Invoice (1).pdf"));

        let _ = fs::remove_dir_all(&root);
    }
}
