# DocxDrop

**English** | [繁體中文](README.zh-TW.md)

A lightweight, single-binary Rust desktop application (`DocxDrop.exe`) for Windows that batch-converts Word documents (`.docx`, `.doc`, `.rtf`) into PDFs while preserving original formatting, fonts, tables, headers, and pagination.

Drag and drop files or entire folders onto the app window—or directly onto `DocxDrop.exe`—choose your output folder, and convert in one click. Includes a built-in **English / 繁體中文** UI toggle with native Windows CJK rendering.

---

## Download (`v0.1.0`)

**➡️ [Download `DocxDrop.exe` (Latest Windows x64 Release)](https://github.com/Potato-ClariST/word2pdf/releases/latest/download/DocxDrop.exe)**

- **Direct `v0.1.0` Binary:** [`DocxDrop.exe`](https://github.com/Potato-ClariST/word2pdf/releases/download/v0.1.0/DocxDrop.exe)
- **All Releases & Release Notes:** [GitHub Releases](https://github.com/Potato-ClariST/word2pdf/releases)

> Just click the link above to download `DocxDrop.exe` directly and double-click to run—no Rust toolchain or installer required. Your PC only needs **Microsoft Word** or **LibreOffice** installed to render the PDFs.

---

## Key Features

- **Native Drag & Drop**: Drop dozens or hundreds of Word files or nested folders onto the window (ignores temporary `~$` Word lock files automatically).
- **Custom Output Directory**: Pick any destination folder via the native Windows folder dialog and open it directly when finished.
- **Bilingual UI (English & 繁體中文)**: Switch languages anytime in the top bar; uses native Windows `Microsoft JhengHei UI` GDI rendering with zero embedded font bloat in RAM.
- **Subfolder Mirroring**: Preserve your nested directory tree inside the output folder, or flatten all PDFs into one directory.
- **Conflict Handling**: Choose between **Overwrite existing PDF**, **Skip existing PDF**, or **Auto-rename `(1)`, `(2)`**.
- **1:1 Layout Preservation**:
  - **Microsoft Word COM (Primary on Windows)**: Auto-detects Office and runs a single hidden background `Word.Application` session using `ExportAsFixedFormat` with periodic COM garbage collection so RAM stays flat on large batches.
  - **Parallel LibreOffice Headless (Fallback / Multi-Core)**: Spawns bounded `soffice.exe --headless --convert-to pdf` workers using isolated temporary `-env:UserInstallation` profiles cleaned up immediately after each file.
- **Ultra-Lightweight Native Win32 `.exe`**: Built purely on `windows-sys` (Common Controls v6 + GDI, no OpenGL/GPU driver context, no `eframe`/Electron/WebView2)—compiles to **< 500 KB** on disk and uses **~4–8 MB RAM** while running.

---

## Automated Release Builds via GitHub Actions

You do **not** need Rust installed on your Windows machine to build or publish `DocxDrop.exe`:

1. Push this repository to `main` or `master` (or trigger **Build Windows Release EXE** manually from the **Actions** tab via **Run workflow**).
2. The `windows-latest` runner automatically runs `cargo test`, builds the size-optimized `DocxDrop.exe`, and publishes **`v0.1.0`** to **GitHub Releases** (plus attaches `DocxDrop-Windows-x64` under workflow **Artifacts**).
3. On the first push to `main`/`master`, the workflow also updates the download links in this README to match your GitHub repository URL automatically.
4. For future releases (such as `v0.2.0`), push a new version tag:

```bash
git tag v0.2.0
git push origin v0.2.0
```

---

## How to Use

1. Double-click `DocxDrop.exe`.
2. Drag and drop `.docx`, `.doc`, or `.rtf` files (or whole folders) onto the window, or use **+ Add Files** / **+ Add Folder**.
3. Click **Browse...** to select the output folder where your PDFs should be saved.
4. Adjust **Mirror subfolder structure**, **If PDF exists**, or **Engine** if needed.
5. Click **Convert to PDF** and monitor per-file progress in real time.

---

## Repository Structure

```text
├── .github/workflows/
│   └── release-exe.yml    # GitHub Actions workflow (windows-latest build & release)
├── rust-app/              # Native Rust desktop application crate
│   ├── Cargo.toml
│   ├── README.md
│   └── src/
│       ├── main.rs        # Native Win32 GDI window, drag-and-drop, progress UI
│       └── converter.rs   # Word COM & parallel LibreOffice conversion engines + tests
└── src/                   # Companion web packager & interactive window preview
```

---

## Local Development (Optional)

### Build the Windows `.exe` locally
Requires the [Rust toolchain](https://rustup.rs/) (`x86_64-pc-windows-msvc` on Windows):

```bash
cd rust-app
cargo test
cargo build --release
```

The release executable will be written to `rust-app/target/release/docxdrop.exe`.

### Run the companion web packager
Requires Node.js:

```bash
npm install
npm run dev
```
