# DocxDrop（繁體中文說明）

[English](README.md) | **繁體中文**

**DocxDrop** 是一個輕量級、單一執行檔（`DocxDrop.exe`）的 Rust Windows 桌面應用程式，可批次將 Word 文件（`.docx`、`.doc`、`.rtf`）轉換為 PDF，並完整保留原始排版、字型、表格、頁首頁尾與分頁格式。

只要將檔案或整個資料夾拖曳到視窗內（或直接拖曳到 `DocxDrop.exe` 圖示上），選擇輸出資料夾，即可一鍵完成批次轉檔。內建 **English / 繁體中文** 介面即時切換，並自動載入 Windows 微軟正黑體（`Microsoft JhengHei`）字型渲染。

---

## 主要功能

- **原生拖曳匯入**：一次拖入數十或數百份 Word 文件或巢狀資料夾（自動略過 `~$` 暫存鎖定檔）。
- **自訂輸出資料夾**：透過 Windows 原生資料夾選擇器指定 PDF 輸出位置，轉檔完成後可直接開啟目標資料夾。
- **保留子資料夾階層**：可選擇在輸出資料夾中鏡像保留原始資料夾結構，或將所有 PDF 集中輸出到同一層。
- **重複檔案處理**：提供 **覆蓋現有 PDF**、**略過現有 PDF** 或 **自動重新命名 `(1)`、`(2)`**。
- **1:1 原版面保留引擎**：
  - **Microsoft Word COM（Windows 預設優先）**：自動偵測系統已安裝的 Office，於背景啟動單一隱藏 `Word.Application` 執行個體呼叫 `ExportAsFixedFormat`，輸出與 Word 完全一致的版面與分頁。
  - **LibreOffice 無頭模式並行運算（備援／多核心）**：透過 `rayon` 啟動多執行緒並行呼叫 `soffice.exe --headless --convert-to pdf`，並為每個工作執行緒隔離獨立的 `-env:UserInstallation` 設定檔，避免並行衝突。
- **雙語介面與輕量單一執行檔**：使用 `eframe` / `egui` 原生繪製（`opt-level = "z"`、`lto = "fat"`、`strip = true`、`windows_subsystem = "windows"`），無需 Electron 或 WebView2，雙擊執行不會跳出黑色命令提示字元視窗。

---

## 透過 GitHub Actions 下載 `DocxDrop.exe`

您**不需要**在自己的 Windows 電腦上安裝 Rust 編譯環境即可取得執行檔。

### 方法一：從每次建置的工作流程產物下載
1. 將此儲存庫推送至 GitHub（或至 **Actions** 分頁手動觸發 **Build Windows Release EXE** 的 **Run workflow**）。
2. 點開已完成的工作流程執行紀錄。
3. 在下方 **Artifacts** 區塊下載 **`DocxDrop-Windows-x64`** 並解壓縮取得 `DocxDrop.exe`。

### 方法二：發布版本號至 GitHub Releases
推送 `v*` 標籤後，GitHub Actions 會自動編譯並將 `DocxDrop.exe` 附加至 **Releases** 頁面：

```bash
git tag v0.1.0
git push origin v0.1.0
```

> **Windows 執行環境需求：** 您的電腦僅需安裝 **Microsoft Word** 或 **LibreOffice** 其中之一即可轉檔。

---

## 使用方式

1. 雙擊開啟 `DocxDrop.exe`（可於右上角隨時切換 **繁體中文 / English**）。
2. 將 `.docx`、`.doc` 或 `.rtf` 檔案／資料夾拖曳至視窗內，或點擊 **+ 新增檔案**／**+ 新增資料夾**。
3. 點擊 **瀏覽...** 選擇要儲存 PDF 的輸出資料夾。
4. 依需求調整 **保留子資料夾階層結構**、**檔案重複時** 或 **轉檔引擎**。
5. 點擊 **開始轉成 PDF**，即可即時查看每個檔案的轉換進度與耗時。

---

## 儲存庫結構

```text
├── .github/workflows/
│   └── release-exe.yml    # GitHub Actions 自動化編譯與發布流程（windows-latest）
├── rust-app/              # 原生 Rust 桌面應用程式專案
│   ├── Cargo.toml
│   ├── README.md
│   └── src/
│       ├── main.rs        # egui/eframe 視窗介面、中文字型載入、拖曳與進度顯示
│       └── converter.rs   # Word COM 與平行 LibreOffice 轉檔引擎及單元測試
└── src/                   # 伴隨式網頁打包器與互動式視窗預覽
```

---

## 本機建置（選用）

### 本機編譯 Windows `.exe`
需先安裝 [Rust 工具鏈](https://rustup.rs/)（Windows 目標 `x86_64-pc-windows-msvc`）：

```bash
cd rust-app
cargo test
cargo build --release
```

編譯完成後的執行檔位於 `rust-app/target/release/docxdrop.exe`。

### 啟動伴隨式網頁打包預覽
需安裝 Node.js：

```bash
npm install
npm run dev
```
