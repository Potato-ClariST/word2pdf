#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod converter;

#[cfg(windows)]
mod win_app {
    use crate::converter::{
        collect_word_files, detect_best_engine, run_batch_conversion, BatchSettings,
        ConflictPolicy, EnginePreference, ItemStatus, ProgressEvent, QueueItem, ResolvedEngine,
        UiLanguage,
    };
    use std::collections::HashSet;
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::process::Command;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{channel, Receiver};
    use std::sync::Arc;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, MAX_PATH, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateFontW, DeleteObject, UpdateWindow, CLEARTYPE_QUALITY, COLOR_WINDOW, DEFAULT_CHARSET,
        FW_NORMAL, HBRUSH, HFONT,
    };
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Controls::{
        InitCommonControlsEx, INITCOMMONCONTROLSEX, ICC_LISTVIEW_CLASSES, ICC_PROGRESS_CLASS,
        LVCF_SUBITEM, LVCF_TEXT, LVCF_WIDTH, LVCOLUMNW, LVIF_TEXT, LVITEMW, LVM_DELETEALLITEMS,
        LVM_INSERTCOLUMNW, LVM_INSERTITEMW, LVM_SETCOLUMNW, LVM_SETEXTENDEDLISTVIEWSTYLE,
        LVM_SETITEMTEXTW, LVS_EX_FULLROWSELECT, LVS_EX_GRIDLINES, LVS_REPORT, LVS_SHOWSELALWAYS,
        LVS_SINGLESEL, PBM_SETPOS, PBM_SETRANGE32,
    };
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_PATHMUSTEXIST,
        OPENFILENAMEW,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
    use windows_sys::Win32::UI::Shell::{
        DragAcceptFiles, DragFinish, DragQueryFileW, SHBrowseForFolderW, SHGetPathFromIDListW,
        BIF_EDITBOX, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, HDROP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect,
        GetMessageW, GetWindowTextLengthW, GetWindowTextW, LoadCursorW, MoveWindow, PostMessageW,
        PostQuitMessage, RegisterClassExW, SendMessageW, SetWindowLongPtrW, SetWindowTextW,
        GetWindowLongPtrW, ShowWindow, TranslateMessage, BM_GETCHECK, BM_SETCHECK,
        BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CBN_SELCHANGE, CBS_DROPDOWNLIST,
        CB_ADDSTRING, CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL, CW_USEDEFAULT, ES_AUTOHSCROLL,
        GWLP_USERDATA, IDC_ARROW, MSG, SW_SHOW, WM_COMMAND, WM_CREATE, WM_DESTROY, WM_DROPFILES,
        WM_SETFONT, WM_SIZE, WM_USER, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_EX_CLIENTEDGE,
        WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
    };

    const WM_APP_PROGRESS: u32 = WM_USER + 10;
    const EN_CHANGE: u32 = 0x0300;

    const ID_BTN_LANG: isize = 101;
    const ID_EDIT_OUT: isize = 102;
    const ID_BTN_BROWSE: isize = 103;
    const ID_BTN_OPEN_OUT: isize = 104;
    const ID_CHK_MIRROR: isize = 105;
    const ID_CMB_CONFLICT: isize = 106;
    const ID_CMB_ENGINE: isize = 107;
    const ID_BTN_ADD_FILES: isize = 108;
    const ID_BTN_ADD_FOLDER: isize = 109;
    const ID_LIST_QUEUE: isize = 110;
    const ID_PROGRESS: isize = 111;
    const ID_BTN_CLEAR: isize = 112;
    const ID_BTN_CONVERT: isize = 113;

    fn to_wstr(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn from_wstr_slice(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    unsafe fn set_text(hwnd: HWND, text: &str) {
        let w = to_wstr(text);
        SetWindowTextW(hwnd, w.as_ptr());
    }

    unsafe fn get_text(hwnd: HWND) -> String {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), len + 1);
        String::from_utf16_lossy(&buf[..copied.max(0) as usize])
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

    struct AppState {
        hwnd: HWND,
        font: HFONT,
        lbl_title: HWND,
        lbl_engine: HWND,
        btn_lang: HWND,
        lbl_out: HWND,
        edit_out: HWND,
        btn_browse: HWND,
        btn_open_out: HWND,
        chk_mirror: HWND,
        lbl_conflict: HWND,
        cmb_conflict: HWND,
        lbl_engine_pref: HWND,
        cmb_engine: HWND,
        lbl_queue: HWND,
        btn_add_files: HWND,
        btn_add_folder: HWND,
        list_queue: HWND,
        lbl_status: HWND,
        progress: HWND,
        btn_clear: HWND,
        btn_convert: HWND,

        settings: BatchSettings,
        queue: Vec<QueueItem>,
        next_id: usize,
        is_converting: bool,
        cancel_flag: Option<Arc<AtomicBool>>,
        rx: Option<Receiver<ProgressEvent>>,
        detected_engine: ResolvedEngine,
        status_text: String,
    }

    impl AppState {
        unsafe fn create_controls(&mut self, hwnd: HWND, h_instance: *mut c_void) {
            self.hwnd = hwnd;

            let font_name = to_wstr("Microsoft JhengHei UI");
            self.font = CreateFontW(
                -15,
                0,
                0,
                0,
                FW_NORMAL as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                font_name.as_ptr(),
            );

            let cls_static = to_wstr("STATIC");
            let cls_button = to_wstr("BUTTON");
            let cls_edit = to_wstr("EDIT");
            let cls_combo = to_wstr("COMBOBOX");
            let cls_list = to_wstr("SysListView32");
            let cls_prog = to_wstr("msctls_progress32");
            let empty = to_wstr("");

            let make = |ex: u32,
                        cls: &[u16],
                        style: u32,
                        id: isize|
             -> HWND {
                let ctrl = CreateWindowExW(
                    ex,
                    cls.as_ptr(),
                    empty.as_ptr(),
                    WS_CHILD | WS_VISIBLE | style,
                    0,
                    0,
                    10,
                    10,
                    hwnd,
                    id as *mut c_void,
                    h_instance,
                    ptr::null(),
                );
                if !self.font.is_null() {
                    SendMessageW(ctrl, WM_SETFONT, self.font as WPARAM, 1);
                }
                ctrl
            };

            self.lbl_title = make(0, &cls_static, 0, 0);
            self.lbl_engine = make(0, &cls_static, 0, 0);
            self.btn_lang = make(0, &cls_button, BS_PUSHBUTTON as u32 | WS_TABSTOP, ID_BTN_LANG);

            self.lbl_out = make(0, &cls_static, 0, 0);
            self.edit_out = make(
                WS_EX_CLIENTEDGE,
                &cls_edit,
                ES_AUTOHSCROLL as u32 | WS_TABSTOP,
                ID_EDIT_OUT,
            );
            self.btn_browse = make(0, &cls_button, BS_PUSHBUTTON as u32 | WS_TABSTOP, ID_BTN_BROWSE);
            self.btn_open_out =
                make(0, &cls_button, BS_PUSHBUTTON as u32 | WS_TABSTOP, ID_BTN_OPEN_OUT);

            self.chk_mirror = make(
                0,
                &cls_button,
                BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
                ID_CHK_MIRROR,
            );
            self.lbl_conflict = make(0, &cls_static, 0, 0);
            self.cmb_conflict = make(
                0,
                &cls_combo,
                CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
                ID_CMB_CONFLICT,
            );
            self.lbl_engine_pref = make(0, &cls_static, 0, 0);
            self.cmb_engine = make(
                0,
                &cls_combo,
                CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
                ID_CMB_ENGINE,
            );

            self.lbl_queue = make(0, &cls_static, 0, 0);
            self.btn_add_files = make(
                0,
                &cls_button,
                BS_PUSHBUTTON as u32 | WS_TABSTOP,
                ID_BTN_ADD_FILES,
            );
            self.btn_add_folder = make(
                0,
                &cls_button,
                BS_PUSHBUTTON as u32 | WS_TABSTOP,
                ID_BTN_ADD_FOLDER,
            );

            self.list_queue = make(
                WS_EX_CLIENTEDGE,
                &cls_list,
                LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | WS_TABSTOP,
                ID_LIST_QUEUE,
            );
            SendMessageW(
                self.list_queue,
                LVM_SETEXTENDEDLISTVIEWSTYLE,
                0,
                (LVS_EX_FULLROWSELECT | LVS_EX_GRIDLINES) as LPARAM,
            );

            // Insert 4 columns once
            for (idx, width) in [(0, 290), (1, 150), (2, 85), (3, 210)] {
                let mut col: LVCOLUMNW = std::mem::zeroed();
                col.mask = LVCF_TEXT | LVCF_WIDTH | LVCF_SUBITEM;
                col.cx = width;
                col.iSubItem = idx;
                let title = to_wstr("");
                col.pszText = title.as_ptr() as *mut u16;
                SendMessageW(
                    self.list_queue,
                    LVM_INSERTCOLUMNW,
                    idx as WPARAM,
                    &col as *const LVCOLUMNW as LPARAM,
                );
            }

            self.lbl_status = make(0, &cls_static, 0, 0);
            self.progress = make(0, &cls_prog, 0, ID_PROGRESS);
            self.btn_clear = make(0, &cls_button, BS_PUSHBUTTON as u32 | WS_TABSTOP, ID_BTN_CLEAR);
            self.btn_convert = make(
                0,
                &cls_button,
                BS_DEFPUSHBUTTON as u32 | WS_TABSTOP,
                ID_BTN_CONVERT,
            );

            set_text(self.edit_out, &self.settings.output_dir);
            SendMessageW(
                self.chk_mirror,
                BM_SETCHECK,
                if self.settings.mirror_subfolders { 1 } else { 0 },
                0,
            );

            self.apply_language();
            self.sync_buttons();
        }

        unsafe fn layout(&self) {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut rc);
            let w = (rc.right - rc.left).max(600);
            let h = (rc.bottom - rc.top).max(420);
            let pad = 14;

            // Row 1: Top bar
            MoveWindow(self.lbl_title, pad, 14, 240, 24, 1);
            MoveWindow(self.btn_lang, w - pad - 92, 10, 92, 28, 1);
            MoveWindow(self.lbl_engine, 260, 15, (w - 260 - pad - 104).max(160), 22, 1);

            // Row 2: Output folder
            let y2 = 48;
            MoveWindow(self.lbl_out, pad, y2 + 4, 96, 22, 1);
            let open_w = 96;
            let browse_w = 88;
            let edit_x = pad + 100;
            let edit_w = (w - edit_x - pad - browse_w - open_w - 12).max(180);
            MoveWindow(self.edit_out, edit_x, y2, edit_w, 26, 1);
            MoveWindow(self.btn_browse, edit_x + edit_w + 6, y2, browse_w, 26, 1);
            MoveWindow(
                self.btn_open_out,
                edit_x + edit_w + 6 + browse_w + 6,
                y2,
                open_w,
                26,
                1,
            );

            // Row 3: Options
            let y3 = 86;
            MoveWindow(self.chk_mirror, pad, y3 + 2, 185, 22, 1);
            MoveWindow(self.lbl_conflict, 210, y3 + 4, 88, 22, 1);
            MoveWindow(self.cmb_conflict, 300, y3, 178, 120, 1);
            MoveWindow(self.lbl_engine_pref, 492, y3 + 4, 68, 22, 1);
            MoveWindow(
                self.cmb_engine,
                562,
                y3,
                (w - 562 - pad).max(140),
                120,
                1,
            );

            // Row 4: Queue header + Add buttons
            let y4 = 124;
            let add_folder_w = 112;
            let add_files_w = 104;
            MoveWindow(
                self.lbl_queue,
                pad,
                y4 + 4,
                (w - pad * 2 - add_folder_w - add_files_w - 16).max(160),
                22,
                1,
            );
            MoveWindow(
                self.btn_add_files,
                w - pad - add_folder_w - add_files_w - 6,
                y4,
                add_files_w,
                26,
                1,
            );
            MoveWindow(
                self.btn_add_folder,
                w - pad - add_folder_w,
                y4,
                add_folder_w,
                26,
                1,
            );

            // ListView
            let list_y = 158;
            let footer_h = 64;
            let list_h = (h - list_y - footer_h - 10).max(140);
            MoveWindow(self.list_queue, pad, list_y, w - pad * 2, list_h, 1);

            // Footer
            let fy = h - footer_h + 6;
            let conv_w = 136;
            let clear_w = 104;
            let left_w = (w - pad * 2 - conv_w - clear_w - 20).max(200);
            MoveWindow(self.lbl_status, pad, fy, left_w, 20, 1);
            MoveWindow(self.progress, pad, fy + 24, left_w, 20, 1);
            MoveWindow(
                self.btn_clear,
                w - pad - conv_w - clear_w - 8,
                fy + 10,
                clear_w,
                32,
                1,
            );
            MoveWindow(self.btn_convert, w - pad - conv_w, fy + 10, conv_w, 32, 1);
        }

        unsafe fn apply_language(&mut self) {
            let lang = self.settings.language;
            let is_zh = lang == UiLanguage::ZhTw;

            set_text(
                self.hwnd,
                if is_zh {
                    "DocxDrop — Word 批次轉 PDF"
                } else {
                    "DocxDrop — Batch Word to PDF"
                },
            );
            set_text(
                self.lbl_title,
                if is_zh {
                    "DocxDrop · Word 批次轉 PDF"
                } else {
                    "DocxDrop · Batch Word to PDF"
                },
            );
            set_text(self.btn_lang, if is_zh { "English" } else { "繁體中文" });

            let engine_badge = match (self.detected_engine, lang) {
                (ResolvedEngine::WordCom, UiLanguage::En) => "Engine: MS Word COM (1:1)",
                (ResolvedEngine::WordCom, UiLanguage::ZhTw) => "引擎：Microsoft Word COM (1:1)",
                (ResolvedEngine::LibreOffice, UiLanguage::En) => "Engine: LibreOffice Headless",
                (ResolvedEngine::LibreOffice, UiLanguage::ZhTw) => "引擎：LibreOffice 無頭模式",
                (ResolvedEngine::Unavailable, UiLanguage::En) => {
                    "No Word / LibreOffice detected"
                }
                (ResolvedEngine::Unavailable, UiLanguage::ZhTw) => {
                    "未偵測到 Word 或 LibreOffice"
                }
            };
            set_text(self.lbl_engine, engine_badge);

            set_text(self.lbl_out, if is_zh { "輸出資料夾：" } else { "Output Folder:" });
            set_text(self.btn_browse, if is_zh { "瀏覽..." } else { "Browse..." });
            set_text(self.btn_open_out, if is_zh { "開啟資料夾" } else { "Open Folder" });

            set_text(
                self.chk_mirror,
                if is_zh {
                    "保留子資料夾結構"
                } else {
                    "Mirror subfolder tree"
                },
            );
            set_text(self.lbl_conflict, if is_zh { "檔案重複時：" } else { "If PDF exists:" });
            set_text(self.lbl_engine_pref, if is_zh { "轉檔引擎：" } else { "Engine:" });

            // Populate Conflict ComboBox
            SendMessageW(self.cmb_conflict, CB_RESETCONTENT, 0, 0);
            for policy in [
                ConflictPolicy::Overwrite,
                ConflictPolicy::SkipExisting,
                ConflictPolicy::AutoRename,
            ] {
                let w = to_wstr(policy.label(lang));
                SendMessageW(self.cmb_conflict, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
            }
            SendMessageW(
                self.cmb_conflict,
                CB_SETCURSEL,
                self.settings.conflict_policy as WPARAM,
                0,
            );

            // Populate Engine ComboBox
            SendMessageW(self.cmb_engine, CB_RESETCONTENT, 0, 0);
            for pref in [
                EnginePreference::Auto,
                EnginePreference::WordCom,
                EnginePreference::LibreOffice,
            ] {
                let w = to_wstr(pref.label(lang));
                SendMessageW(self.cmb_engine, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
            }
            SendMessageW(
                self.cmb_engine,
                CB_SETCURSEL,
                self.settings.engine_preference as WPARAM,
                0,
            );

            self.update_queue_header();
            set_text(self.btn_add_files, if is_zh { "+ 新增檔案" } else { "+ Add Files" });
            set_text(self.btn_add_folder, if is_zh { "+ 新增資料夾" } else { "+ Add Folder" });
            set_text(self.btn_clear, if is_zh { "清空清單" } else { "Clear Queue" });
            self.update_convert_button_label();

            // Update column headers
            let cols = if is_zh {
                ["文件名稱", "子資料夾", "大小", "狀態"]
            } else {
                ["Document", "Subfolder", "Size", "Status"]
            };
            for (idx, title) in cols.iter().enumerate() {
                let mut col: LVCOLUMNW = std::mem::zeroed();
                col.mask = LVCF_TEXT;
                let w = to_wstr(title);
                col.pszText = w.as_ptr() as *mut u16;
                SendMessageW(
                    self.list_queue,
                    LVM_SETCOLUMNW,
                    idx as WPARAM,
                    &col as *const LVCOLUMNW as LPARAM,
                );
            }

            // Refresh status column text in rows
            for idx in 0..self.queue.len() {
                self.update_row_status(idx);
            }
            set_text(self.lbl_status, &self.status_text);
        }

        unsafe fn update_queue_header(&self) {
            let text = match self.settings.language {
                UiLanguage::En => format!(
                    "Word Files ({}) — Drag & drop .docx / .doc files or folders here",
                    self.queue.len()
                ),
                UiLanguage::ZhTw => format!(
                    "Word 檔案 ({}) — 請將 .docx / .doc 檔案或資料夾拖曳至此",
                    self.queue.len()
                ),
            };
            set_text(self.lbl_queue, &text);
        }

        unsafe fn update_convert_button_label(&self) {
            let label = match (self.is_converting, self.settings.language) {
                (true, UiLanguage::En) => "Cancel",
                (true, UiLanguage::ZhTw) => "取消",
                (false, UiLanguage::En) => "Convert to PDF",
                (false, UiLanguage::ZhTw) => "開始轉成 PDF",
            };
            set_text(self.btn_convert, label);
        }

        unsafe fn sync_buttons(&self) {
            let running = self.is_converting;
            EnableWindow(self.btn_lang, if running { 0 } else { 1 });
            EnableWindow(self.edit_out, if running { 0 } else { 1 });
            EnableWindow(self.btn_browse, if running { 0 } else { 1 });
            EnableWindow(self.chk_mirror, if running { 0 } else { 1 });
            EnableWindow(self.cmb_conflict, if running { 0 } else { 1 });
            EnableWindow(self.cmb_engine, if running { 0 } else { 1 });
            EnableWindow(self.btn_add_files, if running { 0 } else { 1 });
            EnableWindow(self.btn_add_folder, if running { 0 } else { 1 });
            EnableWindow(
                self.btn_clear,
                if running || self.queue.is_empty() { 0 } else { 1 },
            );

            let out_dir = get_text(self.edit_out);
            let out_exists = !out_dir.trim().is_empty() && PathBuf::from(out_dir.trim()).exists();
            EnableWindow(self.btn_open_out, if out_exists { 1 } else { 0 });

            let can_convert = running
                || (!self.queue.is_empty()
                    && !out_dir.trim().is_empty()
                    && self.detected_engine != ResolvedEngine::Unavailable);
            EnableWindow(self.btn_convert, if can_convert { 1 } else { 0 });
        }

        unsafe fn format_status_cell(&self, item: &QueueItem) -> String {
            match (&item.status, self.settings.language) {
                (ItemStatus::Queued, UiLanguage::En) => "Queued".to_string(),
                (ItemStatus::Queued, UiLanguage::ZhTw) => "等待中".to_string(),
                (ItemStatus::Converting, UiLanguage::En) => "Converting...".to_string(),
                (ItemStatus::Converting, UiLanguage::ZhTw) => "轉換中...".to_string(),
                (ItemStatus::Done, UiLanguage::En) => {
                    format!("Done ({} ms)", item.duration_ms.unwrap_or(0))
                }
                (ItemStatus::Done, UiLanguage::ZhTw) => {
                    format!("完成 ({} ms)", item.duration_ms.unwrap_or(0))
                }
                (ItemStatus::Skipped, UiLanguage::En) => "Skipped".to_string(),
                (ItemStatus::Skipped, UiLanguage::ZhTw) => "已略過".to_string(),
                (ItemStatus::Error, UiLanguage::En) => format!("Error: {}", item.message),
                (ItemStatus::Error, UiLanguage::ZhTw) => format!("錯誤：{}", item.message),
            }
        }

        unsafe fn append_row(&self, row_idx: usize, item: &QueueItem) {
            let name_w = to_wstr(&item.file_name);
            let mut lvi: LVITEMW = std::mem::zeroed();
            lvi.mask = LVIF_TEXT;
            lvi.iItem = row_idx as i32;
            lvi.iSubItem = 0;
            lvi.pszText = name_w.as_ptr() as *mut u16;
            SendMessageW(
                self.list_queue,
                LVM_INSERTITEMW,
                0,
                &lvi as *const LVITEMW as LPARAM,
            );

            let subdir = if item.relative_subdir.as_os_str().is_empty() {
                "—".to_string()
            } else {
                item.relative_subdir.to_string_lossy().to_string()
            };
            self.set_cell(row_idx, 1, &subdir);
            self.set_cell(row_idx, 2, &format_bytes(item.size_bytes));
            self.set_cell(row_idx, 3, &self.format_status_cell(item));
        }

        unsafe fn set_cell(&self, row_idx: usize, col_idx: i32, text: &str) {
            let w = to_wstr(text);
            let mut lvi: LVITEMW = std::mem::zeroed();
            lvi.iSubItem = col_idx;
            lvi.pszText = w.as_ptr() as *mut u16;
            SendMessageW(
                self.list_queue,
                LVM_SETITEMTEXTW,
                row_idx as WPARAM,
                &lvi as *const LVITEMW as LPARAM,
            );
        }

        unsafe fn update_row_status(&self, row_idx: usize) {
            if let Some(item) = self.queue.get(row_idx) {
                self.set_cell(row_idx, 3, &self.format_status_cell(item));
            }
        }

        unsafe fn update_progress_bar(&self) {
            let total = self.queue.len() as i32;
            let done = self
                .queue
                .iter()
                .filter(|i| {
                    matches!(
                        i.status,
                        ItemStatus::Done | ItemStatus::Skipped | ItemStatus::Error
                    )
                })
                .count() as i32;
            SendMessageW(
                self.progress,
                PBM_SETRANGE32,
                0,
                total.max(1) as LPARAM,
            );
            SendMessageW(self.progress, PBM_SETPOS, done as WPARAM, 0);
        }

        unsafe fn ingest_paths(&mut self, paths: &[PathBuf]) {
            if paths.is_empty() {
                return;
            }
            let existing: HashSet<PathBuf> =
                self.queue.iter().map(|q| q.source_path.clone()).collect();
            let added = collect_word_files(paths, &existing, &mut self.next_id);
            let count = added.len();

            let cur_out = get_text(self.edit_out);
            if cur_out.trim().is_empty() {
                if let Some(first) = added.first() {
                    let default_out = first.root_base.join("PDF_Output");
                    let out_str = default_out.to_string_lossy().to_string();
                    self.settings.output_dir = out_str.clone();
                    set_text(self.edit_out, &out_str);
                }
            }

            let start_idx = self.queue.len();
            for (offset, item) in added.iter().enumerate() {
                self.append_row(start_idx + offset, item);
            }
            self.queue.extend(added);

            self.status_text = if count > 0 {
                match self.settings.language {
                    UiLanguage::En => format!(
                        "Added {count} Word document{} to queue.",
                        if count == 1 { "" } else { "s" }
                    ),
                    UiLanguage::ZhTw => format!("已將 {count} 份 Word 文件加入佇列。"),
                }
            } else {
                match self.settings.language {
                    UiLanguage::En => {
                        "No new .docx, .doc, or .rtf files found in selection.".to_string()
                    }
                    UiLanguage::ZhTw => {
                        "選取範圍內沒有新的 .docx、.doc 或 .rtf 檔案。".to_string()
                    }
                }
            };
            set_text(self.lbl_status, &self.status_text);
            self.update_queue_header();
            self.update_progress_bar();
            self.sync_buttons();
        }

        unsafe fn start_or_cancel(&mut self) {
            if self.is_converting {
                if let Some(flag) = &self.cancel_flag {
                    flag.store(true, Ordering::Relaxed);
                }
                return;
            }

            self.settings.output_dir = get_text(self.edit_out).trim().to_string();
            if self.settings.output_dir.is_empty() || self.queue.is_empty() {
                return;
            }
            self.settings.mirror_subfolders = SendMessageW(self.chk_mirror, BM_GETCHECK, 0, 0) != 0;
            self.settings.save();

            let pending: Vec<QueueItem> = self
                .queue
                .iter()
                .filter(|i| i.status == ItemStatus::Queued || i.status == ItemStatus::Error)
                .cloned()
                .collect();

            if pending.is_empty() {
                self.status_text = match self.settings.language {
                    UiLanguage::En => "No queued files left to convert.".to_string(),
                    UiLanguage::ZhTw => "佇列中沒有待轉換的檔案。".to_string(),
                };
                set_text(self.lbl_status, &self.status_text);
                return;
            }

            for idx in 0..self.queue.len() {
                if self.queue[idx].status == ItemStatus::Error {
                    self.queue[idx].status = ItemStatus::Queued;
                    self.queue[idx].message.clear();
                    self.update_row_status(idx);
                }
            }

            let (tx, rx) = channel();
            let cancel_flag = Arc::new(AtomicBool::new(false));
            let cancel_clone = Arc::clone(&cancel_flag);
            let settings_clone = self.settings.clone();
            let hwnd_num = self.hwnd as usize;

            self.is_converting = true;
            self.cancel_flag = Some(cancel_flag);
            self.rx = Some(rx);
            self.status_text = match self.settings.language {
                UiLanguage::En => format!("Converting {} file(s)...", pending.len()),
                UiLanguage::ZhTw => format!("正在轉換 {} 個檔案...", pending.len()),
            };
            set_text(self.lbl_status, &self.status_text);
            self.update_convert_button_label();
            self.sync_buttons();

            std::thread::spawn(move || {
                run_batch_conversion(pending, settings_clone, cancel_clone, tx, move || {
                    PostMessageW(hwnd_num as HWND, WM_APP_PROGRESS, 0, 0);
                });
            });
        }

        unsafe fn drain_progress(&mut self) {
            let Some(rx) = &self.rx else {
                return;
            };
            let mut finished = false;
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    ProgressEvent::EngineSelected(engine, threads) => {
                        self.status_text = match (engine, self.settings.language) {
                            (ResolvedEngine::WordCom, UiLanguage::En) => {
                                "Converting with Microsoft Word COM (1:1)...".to_string()
                            }
                            (ResolvedEngine::WordCom, UiLanguage::ZhTw) => {
                                "正在使用 Microsoft Word COM 進行 1:1 轉檔...".to_string()
                            }
                            (ResolvedEngine::LibreOffice, UiLanguage::En) => {
                                format!("Converting with LibreOffice ({threads} workers)...")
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
                        set_text(self.lbl_status, &self.status_text);
                    }
                    ProgressEvent::Started { id } => {
                        if let Some(idx) = self.queue.iter().position(|i| i.id == id) {
                            self.queue[idx].status = ItemStatus::Converting;
                            self.update_row_status(idx);
                        }
                    }
                    ProgressEvent::Finished {
                        id,
                        status,
                        duration_ms,
                        message,
                    } => {
                        if let Some(idx) = self.queue.iter().position(|i| i.id == id) {
                            self.queue[idx].status = status;
                            self.queue[idx].duration_ms = Some(duration_ms);
                            self.queue[idx].message = message;
                            self.update_row_status(idx);
                            self.update_progress_bar();
                        }
                    }
                    ProgressEvent::BatchComplete { cancelled } => {
                        finished = true;
                        let done = self
                            .queue
                            .iter()
                            .filter(|i| i.status == ItemStatus::Done)
                            .count();
                        let err = self
                            .queue
                            .iter()
                            .filter(|i| i.status == ItemStatus::Error)
                            .count();
                        self.status_text = match (cancelled, self.settings.language) {
                            (true, UiLanguage::En) => {
                                format!("Cancelled. {done} converted, {err} errors.")
                            }
                            (true, UiLanguage::ZhTw) => {
                                format!("已取消。完成 {done} 個，錯誤 {err} 個。")
                            }
                            (false, UiLanguage::En) => {
                                format!("Finished: {done} converted, {err} errors.")
                            }
                            (false, UiLanguage::ZhTw) => {
                                format!("轉檔完成：成功 {done} 個，失敗 {err} 個。")
                            }
                        };
                        set_text(self.lbl_status, &self.status_text);
                    }
                }
            }

            if finished {
                self.is_converting = false;
                self.cancel_flag = None;
                self.rx = None;
                self.update_convert_button_label();
                self.sync_buttons();
            }
        }

        unsafe fn pick_folder(&self, title: &str) -> Option<PathBuf> {
            let title_w = to_wstr(title);
            let mut bi: BROWSEINFOW = std::mem::zeroed();
            bi.hwndOwner = self.hwnd;
            bi.lpszTitle = title_w.as_ptr();
            bi.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX;
            let pidl = SHBrowseForFolderW(&bi);
            if pidl.is_null() {
                return None;
            }
            let mut path_buf = [0u16; MAX_PATH as usize];
            let ok = SHGetPathFromIDListW(pidl, path_buf.as_mut_ptr()) != 0;
            CoTaskMemFree(pidl as *const c_void);
            if ok {
                Some(PathBuf::from(from_wstr_slice(&path_buf)))
            } else {
                None
            }
        }

        unsafe fn pick_word_files(&self) -> Vec<PathBuf> {
            let mut buf = vec![0u16; 32768];
            let filter = to_wstr("Word Documents (*.docx;*.doc;*.rtf)\0*.docx;*.doc;*.rtf\0\0");
            let mut ofn: OPENFILENAMEW = std::mem::zeroed();
            ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
            ofn.hwndOwner = self.hwnd;
            ofn.lpstrFilter = filter.as_ptr();
            ofn.lpstrFile = buf.as_mut_ptr();
            ofn.nMaxFile = buf.len() as u32;
            ofn.Flags = OFN_ALLOWMULTISELECT | OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST;

            if GetOpenFileNameW(&mut ofn) == 0 {
                return Vec::new();
            }

            let mut parts = Vec::new();
            let mut start = 0;
            while start < buf.len() {
                if buf[start] == 0 {
                    break;
                }
                let end = buf[start..].iter().position(|&c| c == 0).unwrap_or(0);
                parts.push(String::from_utf16_lossy(&buf[start..start + end]));
                start += end + 1;
            }

            if parts.len() <= 1 {
                parts.into_iter().map(PathBuf::from).collect()
            } else {
                let dir = PathBuf::from(&parts[0]);
                parts[1..].iter().map(|name| dir.join(name)).collect()
            }
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_CREATE {
            let cs = &*(lparam as *const windows_sys::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            let state = &mut *(cs.lpCreateParams as *mut AppState);
            state.create_controls(hwnd, cs.hInstance);
            state.layout();
            DragAcceptFiles(hwnd, 1);
            return 0;
        }

        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = &mut *ptr;

        match msg {
            WM_SIZE => {
                state.layout();
                0
            }
            WM_DROPFILES => {
                if !state.is_converting {
                    let hdrop = wparam as HDROP;
                    let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, ptr::null_mut(), 0);
                    let mut paths = Vec::with_capacity(count as usize);
                    for i in 0..count {
                        let len = DragQueryFileW(hdrop, i, ptr::null_mut(), 0);
                        let mut buf = vec![0u16; (len + 1) as usize];
                        DragQueryFileW(hdrop, i, buf.as_mut_ptr(), len + 1);
                        paths.push(PathBuf::from(from_wstr_slice(&buf)));
                    }
                    DragFinish(hdrop);
                    state.ingest_paths(&paths);
                }
                0
            }
            WM_APP_PROGRESS => {
                state.drain_progress();
                0
            }
            WM_COMMAND => {
                let id = (wparam & 0xFFFF) as isize;
                let code = ((wparam >> 16) & 0xFFFF) as u32;

                match id {
                    ID_BTN_LANG if !state.is_converting => {
                        state.settings.language = match state.settings.language {
                            UiLanguage::En => UiLanguage::ZhTw,
                            UiLanguage::ZhTw => UiLanguage::En,
                        };
                        if state.queue.is_empty() {
                            state.status_text = match state.settings.language {
                                UiLanguage::En => {
                                    "Drop Word files or folders anywhere onto this window."
                                        .to_string()
                                }
                                UiLanguage::ZhTw => {
                                    "請將 Word 檔案或資料夾拖曳至此視窗任意位置。".to_string()
                                }
                            };
                        }
                        state.settings.save();
                        state.apply_language();
                    }
                    ID_BTN_BROWSE if !state.is_converting => {
                        let title = match state.settings.language {
                            UiLanguage::En => "Select PDF Output Folder",
                            UiLanguage::ZhTw => "選擇 PDF 輸出資料夾",
                        };
                        if let Some(folder) = state.pick_folder(title) {
                            let s = folder.to_string_lossy().to_string();
                            state.settings.output_dir = s.clone();
                            set_text(state.edit_out, &s);
                            state.settings.save();
                            state.sync_buttons();
                        }
                    }
                    ID_BTN_OPEN_OUT => {
                        let dir = get_text(state.edit_out);
                        if !dir.trim().is_empty() {
                            let _ = Command::new("explorer").arg(dir.trim()).spawn();
                        }
                    }
                    ID_EDIT_OUT if code == EN_CHANGE => {
                        state.sync_buttons();
                    }
                    ID_CHK_MIRROR => {
                        state.settings.mirror_subfolders =
                            SendMessageW(state.chk_mirror, BM_GETCHECK, 0, 0) != 0;
                        state.settings.save();
                    }
                    ID_CMB_CONFLICT if code == CBN_SELCHANGE => {
                        let idx = SendMessageW(state.cmb_conflict, CB_GETCURSEL, 0, 0);
                        if idx >= 0 {
                            state.settings.conflict_policy =
                                ConflictPolicy::from_index(idx as usize);
                            state.settings.save();
                        }
                    }
                    ID_CMB_ENGINE if code == CBN_SELCHANGE => {
                        let idx = SendMessageW(state.cmb_engine, CB_GETCURSEL, 0, 0);
                        if idx >= 0 {
                            state.settings.engine_preference =
                                EnginePreference::from_index(idx as usize);
                            let (detected, _) =
                                detect_best_engine(state.settings.engine_preference);
                            state.detected_engine = detected;
                            state.settings.save();
                            state.apply_language();
                            state.sync_buttons();
                        }
                    }
                    ID_BTN_ADD_FILES if !state.is_converting => {
                        let files = state.pick_word_files();
                        state.ingest_paths(&files);
                    }
                    ID_BTN_ADD_FOLDER if !state.is_converting => {
                        let title = match state.settings.language {
                            UiLanguage::En => "Select Folder Containing Word Files",
                            UiLanguage::ZhTw => "選擇包含 Word 文件的資料夾",
                        };
                        if let Some(folder) = state.pick_folder(title) {
                            state.ingest_paths(&[folder]);
                        }
                    }
                    ID_BTN_CLEAR if !state.is_converting => {
                        state.queue.clear();
                        SendMessageW(state.list_queue, LVM_DELETEALLITEMS, 0, 0);
                        state.status_text = match state.settings.language {
                            UiLanguage::En => "Queue cleared. Drop Word files to begin.".to_string(),
                            UiLanguage::ZhTw => {
                                "已清空清單，請拖入 Word 檔案開始轉檔。".to_string()
                            }
                        };
                        set_text(self_lbl_status(state), &state.status_text);
                        state.update_queue_header();
                        state.update_progress_bar();
                        state.sync_buttons();
                    }
                    ID_BTN_CONVERT => {
                        state.start_or_cancel();
                    }
                    _ => {}
                }
                0
            }
            WM_DESTROY => {
                state.settings.output_dir = get_text(state.edit_out).trim().to_string();
                state.settings.save();
                if !state.font.is_null() {
                    DeleteObject(state.font as *mut c_void);
                }
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    fn self_lbl_status(state: &AppState) -> HWND {
        state.lbl_status
    }

    pub fn run() {
        let startup_paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

        let mut settings = BatchSettings::load();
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
        let status_text = match settings.language {
            UiLanguage::En => "Drop Word files or folders anywhere onto this window.".to_string(),
            UiLanguage::ZhTw => "請將 Word 檔案或資料夾拖曳至此視窗任意位置。".to_string(),
        };

        let mut state = Box::new(AppState {
            hwnd: ptr::null_mut(),
            font: ptr::null_mut(),
            lbl_title: ptr::null_mut(),
            lbl_engine: ptr::null_mut(),
            btn_lang: ptr::null_mut(),
            lbl_out: ptr::null_mut(),
            edit_out: ptr::null_mut(),
            btn_browse: ptr::null_mut(),
            btn_open_out: ptr::null_mut(),
            chk_mirror: ptr::null_mut(),
            lbl_conflict: ptr::null_mut(),
            cmb_conflict: ptr::null_mut(),
            lbl_engine_pref: ptr::null_mut(),
            cmb_engine: ptr::null_mut(),
            lbl_queue: ptr::null_mut(),
            btn_add_files: ptr::null_mut(),
            btn_add_folder: ptr::null_mut(),
            list_queue: ptr::null_mut(),
            lbl_status: ptr::null_mut(),
            progress: ptr::null_mut(),
            btn_clear: ptr::null_mut(),
            btn_convert: ptr::null_mut(),
            settings,
            queue: Vec::new(),
            next_id: 1,
            is_converting: false,
            cancel_flag: None,
            rx: None,
            detected_engine,
            status_text,
        });

        unsafe {
            CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32);

            let icc = INITCOMMONCONTROLSEX {
                dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_LISTVIEW_CLASSES | ICC_PROGRESS_CLASS,
            };
            InitCommonControlsEx(&icc);

            let h_instance = GetModuleHandleW(ptr::null());
            let class_name = to_wstr("DocxDropMainWindow");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: h_instance,
                hIcon: ptr::null_mut(),
                hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
                hbrBackground: ((COLOR_WINDOW + 1) as usize) as HBRUSH,
                lpszMenuName: ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: ptr::null_mut(),
            };
            RegisterClassExW(&wc);

            let title = to_wstr("DocxDrop — Batch Word to PDF");
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                840,
                560,
                ptr::null_mut(),
                ptr::null_mut(),
                h_instance,
                (&mut *state as *mut AppState) as *mut c_void,
            );

            if !hwnd.is_null() {
                if !startup_paths.is_empty() {
                    state.ingest_paths(&startup_paths);
                }
                ShowWindow(hwnd, SW_SHOW);
                UpdateWindow(hwnd);

                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            CoUninitialize();
        }
    }
}

fn main() {
    #[cfg(windows)]
    win_app::run();

    #[cfg(not(windows))]
    {
        eprintln!("DocxDrop Win32 GUI targets Windows (x86_64-pc-windows-msvc).");
    }
}
