import JSZip from 'jszip';

export type EngineMode = 'Auto' | 'WordCom' | 'LibreOffice';
export type ConflictMode = 'Overwrite' | 'SkipExisting' | 'AutoRename';

export interface ExeConfig {
  exeName: string;
  defaultEngine: EngineMode;
  mirrorSubfolders: boolean;
  defaultConflict: ConflictMode;
  workerThreads: number;
  stripBinarySize: boolean;
}

export const DEFAULT_EXE_CONFIG: ExeConfig = {
  exeName: 'DocxDrop',
  defaultEngine: 'Auto',
  mirrorSubfolders: true,
  defaultConflict: 'Overwrite',
  workerThreads: 4,
  stripBinarySize: true,
};

export interface BundleFile {
  path: string;
  label: string;
  language: 'yaml' | 'toml' | 'rust' | 'markdown';
  content: string;
}

export function sanitizeExeName(raw: string): string {
  const cleaned = raw.replace(/[^a-zA-Z0-9_-]/g, '').trim();
  return cleaned.length > 0 ? cleaned : 'DocxDrop';
}

export function generateCargoToml(cfg: ExeConfig): string {
  const crateName = sanitizeExeName(cfg.exeName).toLowerCase();
  const releaseBlock = cfg.stripBinarySize
    ? `[profile.release]
opt-level = "z"
lto = "fat"
codegen-units = 1
panic = "abort"
strip = true`
    : `[profile.release]
opt-level = 3
lto = "thin"`;

  return `[package]
name = "${crateName}"
version = "0.1.0"
edition = "2021"
description = "Lightweight drag-and-drop batch Word-to-PDF converter preserving original formatting and layout"

[dependencies]
eframe = { version = "0.31", default-features = false, features = ["default_fonts", "glow", "persistence", "wayland", "x11"] }
rfd = "0.15"
serde = { version = "1.0", features = ["derive"] }
walkdir = "2.5"
rayon = "1.10"
crossbeam-channel = "0.5"

${releaseBlock}
`;
}

export function generateWorkflowYaml(cfg: ExeConfig): string {
  const exeBase = sanitizeExeName(cfg.exeName);
  const crateName = exeBase.toLowerCase();

  return `name: Build Windows Release EXE

on:
  push:
    branches:
      - main
      - master
    tags:
      - "v*"
  workflow_dispatch:
    inputs:
      publish_release:
        description: "Also publish a GitHub Release"
        required: false
        default: false
        type: boolean

permissions:
  contents: write

jobs:
  build-windows-exe:
    name: Build ${exeBase}.exe (x86_64-pc-windows-msvc)
    runs-on: windows-latest
    defaults:
      run:
        working-directory: rust-app

    steps:
      - name: Checkout repository
        uses: actions/checkout@v4

      - name: Install Rust stable toolchain
        uses: dtolnay/rust-toolchain@stable
        with:
          targets: x86_64-pc-windows-msvc

      - name: Cache Cargo dependencies
        uses: Swatinem/rust-cache@v2
        with:
          workspaces: rust-app

      - name: Run unit tests
        run: cargo test --verbose

      - name: Build size-optimized release EXE
        run: cargo build --release --target x86_64-pc-windows-msvc

      - name: Prepare release binary
        shell: pwsh
        working-directory: .
        run: |
          New-Item -ItemType Directory -Force -Path dist-exe | Out-Null
          Copy-Item "rust-app/target/x86_64-pc-windows-msvc/release/${crateName}.exe" "dist-exe/${exeBase}.exe"
          Get-Item "dist-exe/${exeBase}.exe" | Select-Object Name, Length

      - name: Upload ${exeBase}.exe workflow artifact
        uses: actions/upload-artifact@v4
        with:
          name: ${exeBase}-Windows-x64
          path: dist-exe/${exeBase}.exe
          if-no-files-found: error

      - name: Publish GitHub Release
        if: startsWith(github.ref, 'refs/tags/v') || github.event.inputs.publish_release == 'true'
        uses: softprops/action-gh-release@v2
        with:
          tag_name: \${{ startsWith(github.ref, 'refs/tags/v') && github.ref_name || format('v0.1.0-build.{0}', github.run_number) }}
          name: ${exeBase} Windows Release
          generate_release_notes: true
          files: dist-exe/${exeBase}.exe
`;
}

export function generateConverterRs(cfg: ExeConfig): string {
  const mirrorBool = cfg.mirrorSubfolders ? 'true' : 'false';
  const threads = Math.max(1, Math.min(16, cfg.workerThreads));

  return `use crossbeam_channel::Sender;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;
use walkdir::WalkDir;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConflictPolicy {
    Overwrite,
    SkipExisting,
    AutoRename,
}

impl ConflictPolicy {
    pub fn label(self) -> &'static str {
        match self {
            ConflictPolicy::Overwrite => "Overwrite existing PDF",
            ConflictPolicy::SkipExisting => "Skip existing PDF",
            ConflictPolicy::AutoRename => "Auto-rename (1), (2)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EnginePreference {
    Auto,
    WordCom,
    LibreOffice,
}

impl EnginePreference {
    pub fn label(self) -> &'static str {
        match self {
            EnginePreference::Auto => "Auto (MS Word COM or LibreOffice)",
            EnginePreference::WordCom => "Microsoft Word (COM)",
            EnginePreference::LibreOffice => "LibreOffice Headless (Parallel)",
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
    pub output_path: Option<PathBuf>,
    pub duration_ms: Option<u64>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchSettings {
    pub output_dir: String,
    pub mirror_subfolders: bool,
    pub conflict_policy: ConflictPolicy,
    pub engine_preference: EnginePreference,
    pub worker_threads: usize,
}

impl Default for BatchSettings {
    fn default() -> Self {
        Self {
            output_dir: String::new(),
            mirror_subfolders: ${mirrorBool},
            conflict_policy: ConflictPolicy::${cfg.defaultConflict},
            engine_preference: EnginePreference::${cfg.defaultEngine},
            worker_threads: ${threads},
        }
    }
}

#[derive(Debug, Clone)]
pub enum ProgressEvent {
    EngineSelected(String),
    Started { id: usize },
    Finished {
        id: usize,
        status: ItemStatus,
        output_path: Option<PathBuf>,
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
            for entry in WalkDir::new(input_path).follow_links(false).into_iter().flatten() {
                let path = entry.path().to_path_buf();
                if path.is_file() && is_supported_word_file(&path) && seen.insert(path.clone()) {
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
                        output_path: None,
                        duration_ms: None,
                        message: String::from("Ready"),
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
                output_path: None,
                duration_ms: None,
                message: String::from("Ready"),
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
    let candidates: Vec<&str> = if cfg!(windows) {
        vec![
            r"C:\\Program Files\\LibreOffice\\program\\soffice.exe",
            r"C:\\Program Files (x86)\\LibreOffice\\program\\soffice.exe",
        ]
    } else if cfg!(target_os = "macos") {
        vec!["/Applications/LibreOffice.app/Contents/MacOS/soffice"]
    } else {
        vec!["/usr/bin/soffice", "/usr/bin/libreoffice", "/usr/local/bin/soffice"]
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
        "if (Test-Path 'HKLM:\\\\SOFTWARE\\\\Classes\\\\Word.Application') { 'OK' }",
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
) {
    let output_root = PathBuf::from(&settings.output_dir);
    if let Err(err) = fs::create_dir_all(&output_root) {
        for item in items {
            let _ = tx.send(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Error,
                output_path: None,
                duration_ms: 0,
                message: format!("Failed to create output folder: {err}"),
            });
        }
        let _ = tx.send(ProgressEvent::BatchComplete { cancelled: false });
        return;
    }

    let (engine, lo_binary) = detect_best_engine(settings.engine_preference);
    match engine {
        ResolvedEngine::WordCom => {
            let _ = tx.send(ProgressEvent::EngineSelected(
                "Microsoft Word COM (1:1 Layout)".to_string(),
            ));
            run_word_com_batch(&items, &output_root, &settings, &cancel_flag, &tx);
        }
        ResolvedEngine::LibreOffice => {
            let Some(soffice) = lo_binary else {
                let _ = tx.send(ProgressEvent::BatchComplete { cancelled: false });
                return;
            };
            let _ = tx.send(ProgressEvent::EngineSelected(format!(
                "LibreOffice Parallel ({} workers)",
                settings.worker_threads
            )));
            run_libreoffice_batch(&items, &soffice, &output_root, &settings, &cancel_flag, &tx);
        }
        ResolvedEngine::Unavailable => {
            let _ = tx.send(ProgressEvent::EngineSelected(
                "No Office engine detected".to_string(),
            ));
            for item in items {
                let _ = tx.send(ProgressEvent::Finished {
                    id: item.id,
                    status: ItemStatus::Error,
                    output_path: None,
                    duration_ms: 0,
                    message: "Install Microsoft Word or LibreOffice to convert documents."
                        .to_string(),
                });
            }
        }
    }

    let _ = tx.send(ProgressEvent::BatchComplete {
        cancelled: cancel_flag.load(Ordering::Relaxed),
    });
}

fn run_word_com_batch(
    items: &[QueueItem],
    output_root: &Path,
    settings: &BatchSettings,
    cancel_flag: &Arc<AtomicBool>,
    tx: &Sender<ProgressEvent>,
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
    Write-Output ("FATAL|" + $_.Exception.Message.Replace("\`r", " ").Replace("\`n", " "))
    [Console]::Out.Flush()
    exit 1
}

Write-Output "READY"
[Console]::Out.Flush()

while ($null -ne ($line = [Console]::In.ReadLine())) {
    if ($line -eq "__QUIT__") { break }
    $parts = $line -split "\`t", 2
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
        Write-Output ("ERR|" + $_.Exception.Message.Replace("\`r", " ").Replace("\`n", " "))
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
            let _ = tx.send(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Error,
                output_path: None,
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
            let _ = tx.send(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Error,
                output_path: None,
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
            let _ = tx.send(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Skipped,
                output_path: None,
                duration_ms: 0,
                message: "Skipped (PDF already exists)".to_string(),
            });
            continue;
        };

        if let Some(parent) = target_pdf.parent() {
            if let Err(err) = fs::create_dir_all(parent) {
                let _ = tx.send(ProgressEvent::Finished {
                    id: item.id,
                    status: ItemStatus::Error,
                    output_path: None,
                    duration_ms: 0,
                    message: format!("Cannot create folder: {err}"),
                });
                continue;
            }
        }

        let _ = tx.send(ProgressEvent::Started { id: item.id });
        let start = Instant::now();

        let src_abs = fs::canonicalize(&item.source_path).unwrap_or_else(|_| item.source_path.clone());
        let src_str = strip_win_extended_prefix(&src_abs);
        let dst_str = target_pdf.to_string_lossy().to_string();

        if writeln!(stdin, "{src_str}\\t{dst_str}").is_err() || stdin.flush().is_err() {
            let _ = tx.send(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Error,
                output_path: None,
                duration_ms: start.elapsed().as_millis() as u64,
                message: "Word automation pipe disconnected.".to_string(),
            });
            break;
        }

        let mut resp = String::new();
        if reader.read_line(&mut resp).is_err() {
            let _ = tx.send(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Error,
                output_path: None,
                duration_ms: start.elapsed().as_millis() as u64,
                message: "No response from Microsoft Word.".to_string(),
            });
            break;
        }

        let elapsed = start.elapsed().as_millis() as u64;
        let trimmed = resp.trim();
        if trimmed == "OK" {
            let _ = tx.send(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Done,
                output_path: Some(target_pdf),
                duration_ms: elapsed,
                message: "Converted".to_string(),
            });
        } else {
            let msg = trimmed
                .strip_prefix("ERR|")
                .unwrap_or("Word export failed")
                .to_string();
            let _ = tx.send(ProgressEvent::Finished {
                id: item.id,
                status: ItemStatus::Error,
                output_path: None,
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
    tx: &Sender<ProgressEvent>,
) {
    let worker_counter = Arc::new(AtomicUsize::new(1));
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(settings.worker_threads.max(1))
        .build();

    let run_fn = || {
        items.par_iter().for_each(|item| {
            if cancel_flag.load(Ordering::Relaxed) {
                return;
            }

            let Some(target_pdf) = resolve_output_pdf_path(
                item,
                output_root,
                settings.mirror_subfolders,
                settings.conflict_policy,
            ) else {
                let _ = tx.send(ProgressEvent::Finished {
                    id: item.id,
                    status: ItemStatus::Skipped,
                    output_path: None,
                    duration_ms: 0,
                    message: "Skipped (PDF already exists)".to_string(),
                });
                return;
            };

            if let Some(parent) = target_pdf.parent() {
                if let Err(err) = fs::create_dir_all(parent) {
                    let _ = tx.send(ProgressEvent::Finished {
                        id: item.id,
                        status: ItemStatus::Error,
                        output_path: None,
                        duration_ms: 0,
                        message: format!("Cannot create folder: {err}"),
                    });
                    return;
                }
            }

            let _ = tx.send(ProgressEvent::Started { id: item.id });
            let start = Instant::now();

            let job_id = worker_counter.fetch_add(1, Ordering::Relaxed);
            let temp_root = std::env::temp_dir().join(format!(
                "docxdrop_{}_{}",
                std::process::id(),
                job_id
            ));
            let profile_dir = temp_root.join("lo_profile");
            let temp_out_dir = temp_root.join("out");

            if let Err(err) = fs::create_dir_all(&profile_dir).and_then(|_| fs::create_dir_all(&temp_out_dir)) {
                let _ = tx.send(ProgressEvent::Finished {
                    id: item.id,
                    status: ItemStatus::Error,
                    output_path: None,
                    duration_ms: start.elapsed().as_millis() as u64,
                    message: format!("Temp workspace error: {err}"),
                });
                return;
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
                            let _ = tx.send(ProgressEvent::Finished {
                                id: item.id,
                                status: ItemStatus::Error,
                                output_path: None,
                                duration_ms: elapsed,
                                message: format!("Failed writing PDF: {err}"),
                            });
                        } else {
                            let _ = tx.send(ProgressEvent::Finished {
                                id: item.id,
                                status: ItemStatus::Done,
                                output_path: Some(target_pdf),
                                duration_ms: elapsed,
                                message: "Converted".to_string(),
                            });
                        }
                    } else {
                        let _ = tx.send(ProgressEvent::Finished {
                            id: item.id,
                            status: ItemStatus::Error,
                            output_path: None,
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
                    let _ = tx.send(ProgressEvent::Finished {
                        id: item.id,
                        status: ItemStatus::Error,
                        output_path: None,
                        duration_ms: elapsed,
                        message: msg,
                    });
                }
                Err(err) => {
                    let _ = tx.send(ProgressEvent::Finished {
                        id: item.id,
                        status: ItemStatus::Error,
                        output_path: None,
                        duration_ms: elapsed,
                        message: format!("Failed to start LibreOffice: {err}"),
                    });
                }
            }

            let _ = fs::remove_dir_all(&temp_root);
        });
    };

    if let Ok(pool) = pool {
        pool.install(run_fn);
    } else {
        run_fn();
    }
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
    raw.strip_prefix(r"\\\\?\\").unwrap_or(&raw).to_string()
}

fn path_to_file_url(path: &Path) -> String {
    let clean = strip_win_extended_prefix(path).replace('\\\\', "/");
    if clean.starts_with('/') {
        format!("file://{clean}")
    } else {
        format!("file:///{clean}")
    }
}
`;
}

export function generateMainRs(cfg: ExeConfig): string {
  const exeTitle = sanitizeExeName(cfg.exeName);
  return `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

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
        "${exeTitle} — Batch Word to PDF",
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
                        RichText::new("${exeTitle}")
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

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(248, 250, 252))
                    .inner_margin(Margin::same(16)),
            )
            .show(ctx, |ui| {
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
`;
}

export function getBundleFiles(cfg: ExeConfig): BundleFile[] {
  const exeTitle = sanitizeExeName(cfg.exeName);
  return [
    {
      path: '.github/workflows/release-exe.yml',
      label: 'GitHub Action (.yml)',
      language: 'yaml',
      content: generateWorkflowYaml(cfg),
    },
    {
      path: 'rust-app/Cargo.toml',
      label: 'Cargo.toml',
      language: 'toml',
      content: generateCargoToml(cfg),
    },
    {
      path: 'rust-app/src/main.rs',
      label: 'src/main.rs',
      language: 'rust',
      content: generateMainRs(cfg),
    },
    {
      path: 'rust-app/src/converter.rs',
      label: 'src/converter.rs',
      language: 'rust',
      content: generateConverterRs(cfg),
    },
    {
      path: 'rust-app/README.md',
      label: 'README.md',
      language: 'markdown',
      content: `# ${exeTitle} — Lightweight Batch Word-to-PDF .exe

A lightweight, single-binary Rust desktop application (eframe / egui) that lets you drag and drop Word documents (.docx, .doc, .rtf) or nested folders, pick an output directory, and convert everything into layout-accurate PDFs.

## Build via GitHub Actions

1. Push this folder to a GitHub repository.
2. Open the **Actions** tab and run **Build Windows Release EXE** (runs automatically on push to main/master).
3. Download the **${exeTitle}-Windows-x64** artifact containing \`${exeTitle}.exe\`.
`,
    },
  ];
}

export async function downloadRepoBundleZip(cfg: ExeConfig): Promise<void> {
  const zip = new JSZip();
  const files = getBundleFiles(cfg);
  for (const f of files) {
    zip.file(f.path, f.content);
  }
  const blob = await zip.generateAsync({ type: 'blob' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = `${sanitizeExeName(cfg.exeName).toLowerCase()}-rust-github-action.zip`;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}
