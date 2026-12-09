# DocxDrop — Ultra-Lightweight Batch Word-to-PDF `.exe`

[Main README](../README.md) | [繁體中文說明](../README.zh-TW.md)

An ultra-lightweight, single-binary pure Win32 Rust desktop application (`windows-sys` only — **< 500 KB** `.exe`, **~4–8 MB** RAM) with **English / 繁體中文** UI support. Drag and drop Word documents (`.docx`, `.doc`, `.rtf`) or nested folders, pick an output directory, and convert everything into layout-accurate PDFs.

## Layout Preservation Engines

- **Microsoft Word COM (Windows default when Office is installed)**: Runs a single invisible `Word.Application` background session calling `ExportAsFixedFormat` with periodic COM cleanup so fonts, tables, headers, footers, and pagination match Microsoft Word 1:1 without memory bloat.
- **Parallel LibreOffice Headless (`soffice.exe`)**: Automatically used when Word is not installed (or manually selected), running bounded workers with isolated per-job `-env:UserInstallation` profiles cleaned up immediately after each file.

## Download `DocxDrop.exe` (`v0.1.0`)

- **Direct Download (Latest Release):** [`DocxDrop.exe`](https://github.com/Potato-ClariST/word2pdf/releases/latest/download/DocxDrop.exe)
- **All Releases:** [GitHub Releases](https://github.com/Potato-ClariST/word2pdf/releases)

## How GitHub Actions Builds Releases

1. Push this repository to `main`/`master` (or run **Build Windows Release EXE** manually from the **Actions** tab).
2. The `windows-latest` runner tests and builds `DocxDrop.exe` and automatically publishes **`v0.1.0`** to **GitHub Releases** (while syncing the download link in the README files).
3. Pushing a newer tag like `v0.2.0` publishes a new versioned release automatically.
