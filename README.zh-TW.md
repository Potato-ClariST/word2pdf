# DocxDrop（繁體中文說明）

[English](README.md) | **繁體中文**

**DocxDrop** 是一個輕量級、單一執行檔（`DocxDrop.exe`）的 Rust Windows 桌面應用程式，可批次將 Word 文件（`.docx`、`.doc`、`.rtf`）轉換為 PDF，並完整保留原始排版、字型、表格、頁首頁尾與分頁格式。

只要將檔案或整個資料夾拖曳到視窗內（或直接拖曳到 `DocxDrop.exe` 圖示上），選擇輸出資料夾，即可一鍵完成批次轉檔。內建 **English / 繁體中文** 介面即時切換，並直接透過 Windows 原生 GDI 系統字型渲染，無額外記憶體負擔。

---

## 下載主程式（`v0.1.0`）

**➡️ [立即下載 `DocxDrop.exe`（Windows x64 最新發行版）](https://github.com/Potato-ClariST/word2pdf/releases/latest/download/DocxDrop.exe)**

- **`v0.1.0` 發行版直接下載：** [`DocxDrop.exe`](https://github.com/Potato-ClariST/word2pdf/releases/download/v0.1.0/DocxDrop.exe)
- **查看所有發行版本：** [GitHub Releases](https://github.com/Potato-ClariST/word2pdf/releases)

> 直接點擊上方連結即可下載 `DocxDrop.exe` 單一執行檔並雙擊執行，無需安裝 Rust 編譯環境或任何安裝程式；您的電腦僅需有 **Microsoft Word** 或 **LibreOffice** 即可轉檔。

---

## 主要功能

- **原生拖曳匯入**：一次拖入數十或數百份 Word 文件或巢狀資料夾（自動略過 `~$` 暫存鎖定檔）。
- **自訂輸出資料夾**：透過 Windows 原生資料夾選擇器指定 PDF 輸出位置，轉檔完成後可直接開啟目標資料夾。
- **保留子資料夾階層**：可選擇在輸出資料夾中鏡像保留原始資料夾結構，或將所有 PDF 集中輸出到同一層。
- **重複檔案處理**：提供 **覆蓋現有 PDF**、**略過現有 PDF** 或 **自動重新命名 `(1)`、`(2)`**。
- **1:1 原版面保留引擎**：
  - **Microsoft Word COM（Windows 預設優先）**：自動偵測系統已安裝的 Office，於背景啟動單一隱藏 `Word.Application` 執行個體呼叫 `ExportAsFixedFormat`，並定期釋放 COM 物件與記憶體，大批量轉檔也不膨脹。
  - **LibreOffice 無頭模式並行運算（備援／多核心）**：使用標準執行緒池控制並行數，呼叫 `soffice.exe --headless --convert-to pdf` 並為每次轉檔隔離獨立暫存設定檔，完成後立即清除暫存。
- **極致輕量原生 Win32 單一執行檔**：僅相依 `windows-sys` 呼叫 Windows 原生控制項與 GDI（無 OpenGL／GPU 驅動程式上下文、無 `egui`／Electron／WebView2），執行檔體積 **< 500 KB**、執行時記憶體僅約 **4–8 MB**，且不會跳出黑色命令提示字元視窗。

---

## 透過 GitHub Actions 自動建置與發布

您**不需要**在 Windows 電腦上安裝 Rust 編譯環境即可產生執行檔：

1. 將此儲存庫推送至 `main` 或 `master` 分支（或至 **Actions** 分頁手動執行 **Build Windows Release EXE** 的 **Run workflow**）。
2. `windows-latest` 雲端執行器會自動執行 `cargo test`、編譯精簡版 `DocxDrop.exe`，並自動建立／更新 **`v0.1.0` GitHub Release**（同時於工作流程 **Artifacts** 附上 `DocxDrop-Windows-x64`）。
3. 首次推送至 `main`／`master` 時，工作流程還會自動將本 README 內的下載連結替換為您的 GitHub 儲存庫網址。
4. 未來若要發布新版本（例如 `v0.2.0`），只需推送新的版本標籤：

```bash
git tag v0.2.0
git push origin v0.2.0
```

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
│       ├── main.rs        # 原生 Win32 GDI 視窗介面、拖曳與進度顯示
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
