# DocxDrop — Ultra-Lightweight Batch Word-to-PDF `.exe`

[Main README](../README.md) | [繁體中文說明](../README.zh-TW.md)

An ultra-lightweight, single-binary pure Win32 Rust desktop application (`windows-sys` only — **< 500 KB** `.exe`, **~4–8 MB** RAM) with **English / 繁體中文** UI support. Drag and drop Word documents (`.docx`, `.doc`, `.rtf`) or nested folders, pick an output directory, and convert everything into layout-accurate PDFs.

## Layout Preservation Engines

- **Microsoft Word COM (Windows default when Office is installed)**: Runs a single invisible `Word.Application` background session calling `ExportAsFixedFormat` with periodic COM cleanup so fonts, tables, headers, footers, and pagination match Microsoft Word 1:1 without memory bloat.
- **Parallel LibreOffice Headless (`soffice.exe`)**: Automatically used when Word is not installed (or manually selected), running bounded workers with isolated per-job `-env:UserInstallation` profiles cleaned up immediately after each file.

## Get the Compiled `.exe` via GitHub Actions

1. Push this repository to GitHub.
2. Open the **Actions** tab and select **Build Windows Release EXE** (runs automatically on every push to `main`/`master` or manually via **Run workflow**).
3. Download the `DocxDrop-Windows-x64` artifact and unzip `DocxDrop.exe` to run directly on your Windows machine.
4. Pushing a version tag like `v0.1.0` also attaches `DocxDrop.exe` directly to a **GitHub Release**.
