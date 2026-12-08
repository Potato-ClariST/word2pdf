# DocxDrop — Lightweight Batch Word-to-PDF `.exe`

[Main README](../README.md) | [繁體中文說明](../README.zh-TW.md)

A lightweight, single-binary Rust desktop application (`eframe` / `egui`) with **English / 繁體中文** UI support that lets you drag and drop Word documents (`.docx`, `.doc`, `.rtf`) or nested folders, pick an output directory, and convert everything into layout-accurate PDFs.

## Layout Preservation Engines

- **Microsoft Word COM (Windows default when Office is installed)**: Runs a single invisible `Word.Application` background session and calls `ExportAsFixedFormat` so fonts, tables, headers, footers, and pagination match Microsoft Word 1:1.
- **Parallel LibreOffice Headless (`soffice.exe`)**: Automatically used when Word is not installed (or manually selected), running multi-core conversions with isolated per-worker `-env:UserInstallation` profiles so workers never lock each other.

## Get the Compiled `.exe` via GitHub Actions

1. Push this repository to GitHub.
2. Open the **Actions** tab and select **Build Windows Release EXE** (runs automatically on every push to `main`/`master` or manually via **Run workflow**).
3. Download the `DocxDrop-Windows-x64` artifact and unzip `DocxDrop.exe` to run directly on your Windows machine.
4. Pushing a version tag like `v0.1.0` also attaches `DocxDrop.exe` directly to a **GitHub Release**.

## Local Build (Optional)

```bash
cd rust-app
cargo build --release
```

The optimized binary will be generated at `rust-app/target/release/docxdrop.exe`.
