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
        BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
        CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetDC,
        GetDeviceCaps, InvalidateRect, LineTo, MoveToEx, ReleaseDC, RoundRect, SelectObject,
        SetBkColor, SetBkMode, SetTextColor, UpdateWindow, CLEARTYPE_QUALITY, DEFAULT_CHARSET,
        DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE, DT_VCENTER, FW_BOLD, FW_NORMAL, HBRUSH,
        HDC, HFONT, LOGPIXELSX, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
    };
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Controls::{
        InitCommonControlsEx, CDDS_ITEMPREPAINT, CDDS_PREPAINT, CDDS_SUBITEM, CDRF_DODEFAULT,
        CDRF_NEWFONT, CDRF_NOTIFYITEMDRAW, CDRF_NOTIFYSUBITEMDRAW, DRAWITEMSTRUCT,
        ICC_LISTVIEW_CLASSES, INITCOMMONCONTROLSEX, LVCF_FMT, LVCF_SUBITEM, LVCF_TEXT, LVCF_WIDTH,
        LVCOLUMNW, LVIF_TEXT, LVITEMW, LVM_DELETEALLITEMS, LVM_INSERTCOLUMNW, LVM_INSERTITEMW,
        LVM_SETCOLUMNW, LVM_SETCOLUMNWIDTH, LVM_SETEXTENDEDLISTVIEWSTYLE, LVM_SETITEMTEXTW,
        LVS_EX_FULLROWSELECT, LVS_REPORT, LVS_SHOWSELALWAYS, LVS_SINGLESEL, NMHDR,
        NMLVCUSTOMDRAW, NM_CUSTOMDRAW,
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
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW,
        GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, LoadCursorW, MoveWindow,
        PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW, SetProcessDPIAware,
        SetWindowLongPtrW, SetWindowTextW, ShowWindow, TranslateMessage, BM_GETCHECK, BM_SETCHECK,
        BS_AUTOCHECKBOX, BS_OWNERDRAW, CBN_SELCHANGE, CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL,
        CB_RESETCONTENT, CB_SETCURSEL, CW_USEDEFAULT, ES_AUTOHSCROLL, GWLP_USERDATA, IDC_ARROW, MSG,
        SW_HIDE, SW_SHOW, WM_COMMAND, WM_CREATE, WM_CTLCOLORBTN, WM_CTLCOLOREDIT,
        WM_CTLCOLORSTATIC, WM_DESTROY, WM_DRAWITEM, WM_DROPFILES, WM_ERASEBKGND, WM_NOTIFY,
        WM_PAINT, WM_SETFONT, WM_SIZE, WM_USER, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN,
        WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
    };

    const WM_APP_PROGRESS: u32 = WM_USER + 10;
    const EN_CHANGE: u32 = 0x0300;
    const FW_SEMIBOLD: i32 = 600;
    const DT_RIGHT: u32 = 0x0002;
    const LVCFMT_RIGHT: i32 = 0x0001;
    const LVS_EX_DOUBLEBUFFER: u32 = 0x0001_0000;
    const ODS_SELECTED: u32 = 0x0001;
    const ODS_DISABLED: u32 = 0x0004;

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
    const ID_BTN_CLEAR: isize = 112;
    const ID_BTN_CONVERT: isize = 113;

    const fn rgb(r: u8, g: u8, b: u8) -> u32 {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    const COL_CANVAS: u32 = rgb(248, 250, 252); // #F8FAFC
    const COL_WHITE: u32 = rgb(255, 255, 255); // #FFFFFF
    const COL_SURFACE_SOFT: u32 = rgb(241, 245, 249); // #F1F5F9
    const COL_INPUT_BG: u32 = rgb(248, 250, 252); // #F8FAFC
    const COL_BORDER: u32 = rgb(226, 232, 240); // #E2E8F0
    const COL_BORDER_STRONG: u32 = rgb(203, 213, 225); // #CBD5E1
    const COL_TEXT_MAIN: u32 = rgb(15, 23, 42); // #0F172A
    const COL_TEXT_SUB: u32 = rgb(51, 65, 85); // #334155
    const COL_TEXT_MUTED: u32 = rgb(100, 116, 139); // #64748B
    const COL_ICON_MUTED: u32 = rgb(148, 163, 184); // #94A3B8
    const COL_ACCENT: u32 = rgb(194, 65, 12); // #C2410C
    const COL_ACCENT_PRESSED: u32 = rgb(154, 52, 18); // #9A3412
    const COL_EMERALD: u32 = rgb(4, 120, 87); // #047857
    const COL_AMBER: u32 = rgb(180, 83, 9); // #B45309
    const COL_RED: u32 = rgb(220, 38, 38); // #DC2626
    const COL_CANCEL_DARK: u32 = rgb(30, 41, 59); // #1E293B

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
        InvalidateRect(hwnd, ptr::null(), 0);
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

    unsafe fn fill_solid_rect(hdc: HDC, rect: &RECT, color: u32) {
        let brush = CreateSolidBrush(color);
        FillRect(hdc, rect, brush);
        DeleteObject(brush as *mut c_void);
    }

    unsafe fn draw_round_box(
        hdc: HDC,
        rect: &RECT,
        radius: i32,
        fill_color: u32,
        border_color: u32,
        pen_style: i32,
    ) {
        let pen = CreatePen(pen_style, 1, border_color);
        let brush = CreateSolidBrush(fill_color);
        let old_pen = SelectObject(hdc, pen as *mut c_void);
        let old_brush = SelectObject(hdc, brush as *mut c_void);
        RoundRect(hdc, rect.left, rect.top, rect.right, rect.bottom, radius, radius);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        DeleteObject(pen as *mut c_void);
        DeleteObject(brush as *mut c_void);
    }

    unsafe fn draw_text_line(
        hdc: HDC,
        font: HFONT,
        text: &str,
        rect: RECT,
        color: u32,
        flags: u32,
    ) {
        let mut r = rect;
        let old_font = SelectObject(hdc, font as *mut c_void);
        let old_bk = SetBkMode(hdc, TRANSPARENT as i32);
        let old_col = SetTextColor(hdc, color);
        let w = to_wstr(text);
        DrawTextW(hdc, w.as_ptr(), -1, &mut r, flags);
        SetTextColor(hdc, old_col);
        SetBkMode(hdc, old_bk);
        SelectObject(hdc, old_font);
    }

    unsafe fn draw_upload_icon(hdc: HDC, cx: i32, cy: i32, stroke: i32, size: i32, color: u32) {
        let pen = CreatePen(PS_SOLID as i32, stroke.max(1), color);
        let old_pen = SelectObject(hdc, pen as *mut c_void);
        let half = size / 2;
        let head = (size * 30) / 100;
        let tray_top = cy + (size * 15) / 100;
        let tray_bot = cy + half;

        // Vertical arrow shaft
        MoveToEx(hdc, cx, cy - half + stroke, ptr::null_mut());
        LineTo(hdc, cx, cy + (size * 22) / 100);
        // Arrowhead left & right
        MoveToEx(hdc, cx, cy - half, ptr::null_mut());
        LineTo(hdc, cx - head, cy - half + head);
        MoveToEx(hdc, cx, cy - half, ptr::null_mut());
        LineTo(hdc, cx + head, cy - half + head);
        // Bottom tray U-shape
        MoveToEx(hdc, cx - half, tray_top, ptr::null_mut());
        LineTo(hdc, cx - half, tray_bot);
        LineTo(hdc, cx + half, tray_bot);
        LineTo(hdc, cx + half, tray_top);

        SelectObject(hdc, old_pen);
        DeleteObject(pen as *mut c_void);
    }

    #[derive(Clone, Copy)]
    struct LayoutRects {
        w: i32,
        h: i32,
        header_h: i32,
        footer_y: i32,
        settings_card: RECT,
        lbl_out_rect: RECT,
        edit_box: RECT,
        lbl_conflict_rect: RECT,
        lbl_engine_rect: RECT,
        div1_x: i32,
        div2_x: i32,
        div_top: i32,
        div_bottom: i32,
        queue_card: RECT,
        queue_header_y: i32,
        queue_body: RECT,
        progress_track: RECT,
        status_rect: RECT,
        counter_rect: RECT,
    }

    impl Default for LayoutRects {
        fn default() -> Self {
            unsafe { std::mem::zeroed() }
        }
    }

    struct AppState {
        hwnd: HWND,
        dpi_scale: f32,

        font_brand: HFONT,
        font_title: HFONT,
        font_small: HFONT,

        brush_white: HBRUSH,
        brush_input: HBRUSH,

        btn_lang: HWND,
        edit_out: HWND,
        btn_browse: HWND,
        btn_open_out: HWND,
        chk_mirror: HWND,
        cmb_conflict: HWND,
        cmb_engine: HWND,
        btn_add_files: HWND,
        btn_add_folder: HWND,
        list_queue: HWND,
        btn_clear: HWND,
        btn_convert: HWND,

        rects: LayoutRects,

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
        fn s(&self, px: i32) -> i32 {
            ((px as f32) * self.dpi_scale).round() as i32
        }

        unsafe fn create_controls(&mut self, hwnd: HWND, h_instance: *mut c_void) {
            self.hwnd = hwnd;

            let screen_dc = GetDC(ptr::null_mut());
            let dpi = if !screen_dc.is_null() {
                let d = GetDeviceCaps(screen_dc, LOGPIXELSX as i32);
                ReleaseDC(ptr::null_mut(), screen_dc);
                if d > 0 { d } else { 96 }
            } else {
                96
            };
            let dpi_scale = (dpi as f32 / 96.0).max(1.0);
            self.dpi_scale = dpi_scale;

            let make_font = |pt: i32, weight: i32| -> HFONT {
                let name = to_wstr("Microsoft JhengHei UI");
                let px = ((pt as f32) * dpi_scale).round() as i32;
                CreateFontW(
                    -px,
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    CLEARTYPE_QUALITY as u32,
                    0,
                    name.as_ptr(),
                )
            };

            self.font_brand = make_font(18, FW_BOLD as i32);
            self.font_title = make_font(15, FW_SEMIBOLD);
            self.font_small = make_font(13, FW_NORMAL as i32);

            self.brush_white = CreateSolidBrush(COL_WHITE);
            self.brush_input = CreateSolidBrush(COL_INPUT_BG);

            let cls_button = to_wstr("BUTTON");
            let cls_edit = to_wstr("EDIT");
            let cls_combo = to_wstr("COMBOBOX");
            let cls_list = to_wstr("SysListView32");
            let empty = to_wstr("");

            let make = |ex: u32, cls: &[u16], style: u32, id: isize, font: HFONT| -> HWND {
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
                if !font.is_null() {
                    SendMessageW(ctrl, WM_SETFONT, font as WPARAM, 1);
                }
                ctrl
            };

            self.btn_lang = make(
                0,
                &cls_button,
                BS_OWNERDRAW as u32 | WS_TABSTOP,
                ID_BTN_LANG,
                self.font_small,
            );

            self.edit_out = make(
                0,
                &cls_edit,
                ES_AUTOHSCROLL as u32 | WS_TABSTOP,
                ID_EDIT_OUT,
                self.font_small,
            );
            self.btn_browse = make(
                0,
                &cls_button,
                BS_OWNERDRAW as u32 | WS_TABSTOP,
                ID_BTN_BROWSE,
                self.font_small,
            );
            self.btn_open_out = make(
                0,
                &cls_button,
                BS_OWNERDRAW as u32 | WS_TABSTOP,
                ID_BTN_OPEN_OUT,
                self.font_small,
            );

            self.chk_mirror = make(
                0,
                &cls_button,
                BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
                ID_CHK_MIRROR,
                self.font_small,
            );
            self.cmb_conflict = make(
                0,
                &cls_combo,
                CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
                ID_CMB_CONFLICT,
                self.font_small,
            );
            self.cmb_engine = make(
                0,
                &cls_combo,
                CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
                ID_CMB_ENGINE,
                self.font_small,
            );

            self.btn_add_files = make(
                0,
                &cls_button,
                BS_OWNERDRAW as u32 | WS_TABSTOP,
                ID_BTN_ADD_FILES,
                self.font_small,
            );
            self.btn_add_folder = make(
                0,
                &cls_button,
                BS_OWNERDRAW as u32 | WS_TABSTOP,
                ID_BTN_ADD_FOLDER,
                self.font_small,
            );

            self.list_queue = make(
                0,
                &cls_list,
                LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | WS_TABSTOP,
                ID_LIST_QUEUE,
                self.font_small,
            );
            SendMessageW(
                self.list_queue,
                LVM_SETEXTENDEDLISTVIEWSTYLE,
                0,
                (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as LPARAM,
            );

            for (idx, width, right_align) in
                [(0, 320, false), (1, 160, false), (2, 95, true), (3, 210, true)]
            {
                let mut col: LVCOLUMNW = std::mem::zeroed();
                col.mask = LVCF_TEXT | LVCF_WIDTH | LVCF_SUBITEM | LVCF_FMT;
                col.cx = self.s(width);
                col.iSubItem = idx;
                col.fmt = if right_align { LVCFMT_RIGHT } else { 0 };
                let title = to_wstr("");
                col.pszText = title.as_ptr() as *mut u16;
                SendMessageW(
                    self.list_queue,
                    LVM_INSERTCOLUMNW,
                    idx as WPARAM,
                    &col as *const LVCOLUMNW as LPARAM,
                );
            }

            self.btn_clear = make(
                0,
                &cls_button,
                BS_OWNERDRAW as u32 | WS_TABSTOP,
                ID_BTN_CLEAR,
                self.font_small,
            );
            self.btn_convert = make(
                0,
                &cls_button,
                BS_OWNERDRAW as u32 | WS_TABSTOP,
                ID_BTN_CONVERT,
                self.font_title,
            );

            set_text(self.edit_out, &self.settings.output_dir);
            SendMessageW(
                self.chk_mirror,
                BM_SETCHECK,
                if self.settings.mirror_subfolders { 1 } else { 0 },
                0,
            );

            self.apply_language();
            self.sync_queue_visibility();
            self.sync_buttons();
        }

        unsafe fn layout(&mut self) {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut rc);
            let w = (rc.right - rc.left).max(self.s(700));
            let h = (rc.bottom - rc.top).max(self.s(460));

            let pad = self.s(16);
            let inner_pad = self.s(14);
            let header_h = self.s(52);
            let footer_h = self.s(66);
            let footer_y = h - footer_h;

            // Header language toggle
            let lang_w = self.s(92);
            let lang_h = self.s(28);
            MoveWindow(
                self.btn_lang,
                w - pad - lang_w,
                (header_h - lang_h) / 2,
                lang_w,
                lang_h,
                1,
            );

            // Settings card
            let card1_top = header_h + self.s(14);
            let card1_h = self.s(94);
            let settings_card = RECT {
                left: pad,
                top: card1_top,
                right: w - pad,
                bottom: card1_top + card1_h,
            };

            let row1_y = card1_top + inner_pad;
            let ctrl_h = self.s(30);
            let lbl_out_w = self.s(102);
            let lbl_out_rect = RECT {
                left: pad + inner_pad,
                top: row1_y,
                right: pad + inner_pad + lbl_out_w,
                bottom: row1_y + ctrl_h,
            };

            let open_w = self.s(96);
            let browse_w = self.s(88);
            let box_x = lbl_out_rect.right + self.s(6);
            let box_w = (w - pad - inner_pad - browse_w - open_w - self.s(14) - box_x).max(self.s(160));

            let edit_box = RECT {
                left: box_x,
                top: row1_y,
                right: box_x + box_w,
                bottom: row1_y + ctrl_h,
            };
            MoveWindow(
                self.edit_out,
                edit_box.left + self.s(8),
                edit_box.top + self.s(6),
                (box_w - self.s(16)).max(self.s(80)),
                self.s(19),
                1,
            );
            MoveWindow(self.btn_browse, edit_box.right + self.s(8), row1_y, browse_w, ctrl_h, 1);
            MoveWindow(
                self.btn_open_out,
                edit_box.right + self.s(8) + browse_w + self.s(6),
                row1_y,
                open_w,
                ctrl_h,
                1,
            );

            // Row 2 inside Settings card
            let row2_y = row1_y + ctrl_h + self.s(12);
            let chk_w = self.s(192);
            MoveWindow(self.chk_mirror, pad + inner_pad, row2_y + self.s(2), chk_w, self.s(22), 1);

            let div1_x = pad + inner_pad + chk_w + self.s(8);
            let conflict_lbl_x = div1_x + self.s(10);
            let conflict_lbl_w = self.s(92);
            let lbl_conflict_rect = RECT {
                left: conflict_lbl_x,
                top: row2_y,
                right: conflict_lbl_x + conflict_lbl_w,
                bottom: row2_y + self.s(26),
            };
            let cmb_conflict_x = lbl_conflict_rect.right + self.s(4);
            let cmb_conflict_w = self.s(188);
            MoveWindow(
                self.cmb_conflict,
                cmb_conflict_x,
                row2_y + self.s(1),
                cmb_conflict_w,
                self.s(140),
                1,
            );

            let div2_x = cmb_conflict_x + cmb_conflict_w + self.s(12);
            let eng_lbl_x = div2_x + self.s(12);
            let eng_lbl_w = self.s(74);
            let lbl_engine_rect = RECT {
                left: eng_lbl_x,
                top: row2_y,
                right: eng_lbl_x + eng_lbl_w,
                bottom: row2_y + self.s(26),
            };
            let cmb_eng_x = lbl_engine_rect.right + self.s(4);
            let cmb_eng_w = (w - pad - inner_pad - cmb_eng_x).max(self.s(180));
            MoveWindow(self.cmb_engine, cmb_eng_x, row2_y + self.s(1), cmb_eng_w, self.s(140), 1);
            let div_top = row2_y + self.s(5);
            let div_bottom = row2_y + self.s(21);

            // Queue Card
            let card2_top = settings_card.bottom + self.s(12);
            let card2_bottom = footer_y - self.s(14);
            let queue_card = RECT {
                left: pad,
                top: card2_top,
                right: w - pad,
                bottom: card2_bottom.max(card2_top + self.s(160)),
            };
            let queue_header_h = self.s(44);
            let queue_header_y = queue_card.top + queue_header_h;

            let add_folder_w = self.s(110);
            let add_files_w = self.s(98);
            let add_btn_h = self.s(28);
            let add_btn_y = queue_card.top + (queue_header_h - add_btn_h) / 2;
            MoveWindow(
                self.btn_add_files,
                queue_card.right - inner_pad - add_folder_w - add_files_w - self.s(6),
                add_btn_y,
                add_files_w,
                add_btn_h,
                1,
            );
            MoveWindow(
                self.btn_add_folder,
                queue_card.right - inner_pad - add_folder_w,
                add_btn_y,
                add_folder_w,
                add_btn_h,
                1,
            );

            let queue_body = RECT {
                left: queue_card.left + self.s(1),
                top: queue_header_y + self.s(1),
                right: queue_card.right - self.s(1),
                bottom: queue_card.bottom - self.s(1),
            };
            let list_w = (queue_body.right - queue_body.left).max(100);
            let list_h = (queue_body.bottom - queue_body.top).max(80);
            MoveWindow(self.list_queue, queue_body.left, queue_body.top, list_w, list_h, 1);

            // Proportionally fit ListView columns cleanly
            let c_sub = (list_w * 20) / 100;
            let c_size = (list_w * 12) / 100;
            let c_status = (list_w * 26) / 100;
            let c_doc = (list_w - c_sub - c_size - c_status - self.s(6)).max(self.s(160));
            SendMessageW(self.list_queue, LVM_SETCOLUMNWIDTH, 0, c_doc as LPARAM);
            SendMessageW(self.list_queue, LVM_SETCOLUMNWIDTH, 1, c_sub as LPARAM);
            SendMessageW(self.list_queue, LVM_SETCOLUMNWIDTH, 2, c_size as LPARAM);
            SendMessageW(self.list_queue, LVM_SETCOLUMNWIDTH, 3, c_status as LPARAM);

            // Footer
            let conv_w = self.s(146);
            let clear_w = self.s(106);
            let foot_btn_h = self.s(36);
            let foot_btn_y = footer_y + (footer_h - foot_btn_h) / 2;
            MoveWindow(
                self.btn_clear,
                w - pad - conv_w - clear_w - self.s(8),
                foot_btn_y,
                clear_w,
                foot_btn_h,
                1,
            );
            MoveWindow(self.btn_convert, w - pad - conv_w, foot_btn_y, conv_w, foot_btn_h, 1);

            let prog_right = w - pad - conv_w - clear_w - self.s(26);
            let status_top = footer_y + self.s(14);
            let counter_w = self.s(76);
            let status_rect = RECT {
                left: pad,
                top: status_top,
                right: (prog_right - counter_w).max(pad + 120),
                bottom: status_top + self.s(18),
            };
            let counter_rect = RECT {
                left: status_rect.right,
                top: status_top,
                right: prog_right.max(status_rect.right + 40),
                bottom: status_top + self.s(18),
            };
            let progress_track = RECT {
                left: pad,
                top: status_top + self.s(24),
                right: prog_right.max(pad + 160),
                bottom: status_top + self.s(32),
            };

            self.rects = LayoutRects {
                w,
                h,
                header_h,
                footer_y,
                settings_card,
                lbl_out_rect,
                edit_box,
                lbl_conflict_rect,
                lbl_engine_rect,
                div1_x,
                div2_x,
                div_top,
                div_bottom,
                queue_card,
                queue_header_y,
                queue_body,
                progress_track,
                status_rect,
                counter_rect,
            };

            InvalidateRect(self.hwnd, ptr::null(), 0);
        }

        unsafe fn sync_queue_visibility(&self) {
            ShowWindow(
                self.list_queue,
                if self.queue.is_empty() { SW_HIDE } else { SW_SHOW },
            );
            InvalidateRect(self.hwnd, &self.rects.queue_card, 0);
        }

        unsafe fn paint_window(&self, hdc: HDC) {
            let r = self.rects;
            if r.w <= 0 || r.h <= 0 {
                return;
            }

            let mem_dc = CreateCompatibleDC(hdc);
            let bmp = CreateCompatibleBitmap(hdc, r.w, r.h);
            let old_bmp = SelectObject(mem_dc, bmp as *mut c_void);

            // 1. Canvas background
            let full = RECT { left: 0, top: 0, right: r.w, bottom: r.h };
            fill_solid_rect(mem_dc, &full, COL_CANVAS);

            // 2. Top Header Bar
            let header_rc = RECT { left: 0, top: 0, right: r.w, bottom: r.header_h };
            fill_solid_rect(mem_dc, &header_rc, COL_WHITE);
            let header_line = RECT {
                left: 0,
                top: r.header_h - 1,
                right: r.w,
                bottom: r.header_h,
            };
            fill_solid_rect(mem_dc, &header_line, COL_BORDER);

            let is_zh = self.settings.language == UiLanguage::ZhTw;
            let pad = self.s(16);
            draw_text_line(
                mem_dc,
                self.font_brand,
                "DocxDrop",
                RECT {
                    left: pad,
                    top: 0,
                    right: pad + self.s(108),
                    bottom: r.header_h,
                },
                COL_TEXT_MAIN,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            draw_text_line(
                mem_dc,
                self.font_small,
                if is_zh { "Word 批次轉 PDF 工具" } else { "Batch Word to PDF" },
                RECT {
                    left: pad + self.s(104),
                    top: self.s(2),
                    right: pad + self.s(290),
                    bottom: r.header_h,
                },
                COL_TEXT_MUTED,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );

            let (engine_label, engine_col) = match (self.detected_engine, is_zh) {
                (ResolvedEngine::WordCom, false) => ("Engine ready: MS Word (1:1 Layout)", COL_EMERALD),
                (ResolvedEngine::WordCom, true) => ("引擎就緒：Microsoft Word（1:1 原版面）", COL_EMERALD),
                (ResolvedEngine::LibreOffice, false) => ("Engine ready: LibreOffice Headless", COL_EMERALD),
                (ResolvedEngine::LibreOffice, true) => ("引擎就緒：LibreOffice 無頭模式", COL_EMERALD),
                (ResolvedEngine::Unavailable, false) => ("No Word or LibreOffice detected", COL_AMBER),
                (ResolvedEngine::Unavailable, true) => ("未偵測到 Word 或 LibreOffice", COL_AMBER),
            };
            draw_text_line(
                mem_dc,
                self.font_small,
                engine_label,
                RECT {
                    left: pad + self.s(280),
                    top: 0,
                    right: r.w - pad - self.s(106),
                    bottom: r.header_h,
                },
                engine_col,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );

            // 3. Settings Card & Custom Flat Input Border + Labels + Dividers
            draw_round_box(
                mem_dc,
                &r.settings_card,
                self.s(10),
                COL_WHITE,
                COL_BORDER,
                PS_SOLID as i32,
            );
            draw_text_line(
                mem_dc,
                self.font_title,
                if is_zh { "輸出資料夾：" } else { "Output Folder:" },
                r.lbl_out_rect,
                COL_TEXT_SUB,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            draw_round_box(
                mem_dc,
                &r.edit_box,
                self.s(6),
                COL_INPUT_BG,
                COL_BORDER_STRONG,
                PS_SOLID as i32,
            );
            fill_solid_rect(
                mem_dc,
                &RECT {
                    left: r.div1_x,
                    top: r.div_top,
                    right: r.div1_x + 1,
                    bottom: r.div_bottom,
                },
                COL_BORDER_STRONG,
            );
            draw_text_line(
                mem_dc,
                self.font_small,
                if is_zh { "檔案重複時：" } else { "If PDF exists:" },
                r.lbl_conflict_rect,
                COL_TEXT_MUTED,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            fill_solid_rect(
                mem_dc,
                &RECT {
                    left: r.div2_x,
                    top: r.div_top,
                    right: r.div2_x + 1,
                    bottom: r.div_bottom,
                },
                COL_BORDER_STRONG,
            );
            draw_text_line(
                mem_dc,
                self.font_small,
                if is_zh { "轉檔引擎：" } else { "Engine:" },
                r.lbl_engine_rect,
                COL_TEXT_MUTED,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );

            // 4. Queue Card
            draw_round_box(
                mem_dc,
                &r.queue_card,
                self.s(10),
                COL_WHITE,
                COL_BORDER,
                PS_SOLID as i32,
            );
            let q_div = RECT {
                left: r.queue_card.left + 1,
                top: r.queue_header_y,
                right: r.queue_card.right - 1,
                bottom: r.queue_header_y + 1,
            };
            fill_solid_rect(mem_dc, &q_div, COL_BORDER);

            let q_title = if is_zh {
                format!("Word 檔案 ({})", self.queue.len())
            } else {
                format!("Word Files ({})", self.queue.len())
            };
            let q_sub = if is_zh {
                "將 .docx / .doc 檔案或資料夾拖曳至此，或點擊新增"
            } else {
                "Drag & drop .docx / .doc files or click Add Files"
            };
            let q_left = r.queue_card.left + self.s(14);
            draw_text_line(
                mem_dc,
                self.font_title,
                &q_title,
                RECT {
                    left: q_left,
                    top: r.queue_card.top,
                    right: q_left + self.s(135),
                    bottom: r.queue_header_y,
                },
                COL_TEXT_MAIN,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            draw_text_line(
                mem_dc,
                self.font_small,
                q_sub,
                RECT {
                    left: q_left + self.s(136),
                    top: r.queue_card.top,
                    right: r.queue_card.right - self.s(236),
                    bottom: r.queue_header_y,
                },
                COL_TEXT_MUTED,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );

            // Empty drop-zone visual inside queue card
            if self.queue.is_empty() {
                let inset = self.s(14);
                let dz = RECT {
                    left: r.queue_body.left + inset,
                    top: r.queue_body.top + inset,
                    right: r.queue_body.right - inset,
                    bottom: r.queue_body.bottom - inset,
                };
                if dz.bottom - dz.top > self.s(60) {
                    let mid_x = (dz.left + dz.right) / 2;
                    let mid_y = (dz.top + dz.bottom) / 2;
                    draw_upload_icon(
                        mem_dc,
                        mid_x,
                        mid_y - self.s(28),
                        self.s(2),
                        self.s(20),
                        COL_ICON_MUTED,
                    );
                    let dz_title = if is_zh {
                        "將 Word 檔案或資料夾拖曳到此處"
                    } else {
                        "Drop your Word files or folders here"
                    };
                    let dz_sub = if is_zh {
                        "支援 .docx、.doc 與 .rtf 格式，並會自動掃描所有子資料夾。"
                    } else {
                        "Supports .docx, .doc, and .rtf. Subfolders are scanned automatically."
                    };
                    draw_text_line(
                        mem_dc,
                        self.font_title,
                        dz_title,
                        RECT {
                            left: dz.left + self.s(12),
                            top: mid_y - self.s(6),
                            right: dz.right - self.s(12),
                            bottom: mid_y + self.s(18),
                        },
                        COL_TEXT_MAIN,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                    draw_text_line(
                        mem_dc,
                        self.font_small,
                        dz_sub,
                        RECT {
                            left: dz.left + self.s(12),
                            top: mid_y + self.s(22),
                            right: dz.right - self.s(12),
                            bottom: mid_y + self.s(44),
                        },
                        COL_TEXT_MUTED,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                }
            }

            // 5. Footer Bar
            let footer_rc = RECT {
                left: 0,
                top: r.footer_y,
                right: r.w,
                bottom: r.h,
            };
            fill_solid_rect(mem_dc, &footer_rc, COL_WHITE);
            let footer_line = RECT {
                left: 0,
                top: r.footer_y,
                right: r.w,
                bottom: r.footer_y + 1,
            };
            fill_solid_rect(mem_dc, &footer_line, COL_BORDER);

            draw_text_line(
                mem_dc,
                self.font_small,
                &self.status_text,
                r.status_rect,
                COL_TEXT_SUB,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );

            let done_count = self
                .queue
                .iter()
                .filter(|i| matches!(i.status, ItemStatus::Done | ItemStatus::Skipped | ItemStatus::Error))
                .count();
            let counter_txt = format!("{done_count} / {}", self.queue.len());
            draw_text_line(
                mem_dc,
                self.font_small,
                &counter_txt,
                r.counter_rect,
                COL_TEXT_MUTED,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
            );

            // Sleek rounded progress bar
            draw_round_box(
                mem_dc,
                &r.progress_track,
                self.s(8),
                COL_BORDER,
                COL_BORDER,
                PS_SOLID as i32,
            );
            if !self.queue.is_empty() && done_count > 0 {
                let track_w = r.progress_track.right - r.progress_track.left;
                let fill_w = ((track_w as f64) * (done_count as f64 / self.queue.len() as f64)).round() as i32;
                if fill_w > self.s(6) {
                    let fill_rc = RECT {
                        left: r.progress_track.left,
                        top: r.progress_track.top,
                        right: (r.progress_track.left + fill_w).min(r.progress_track.right),
                        bottom: r.progress_track.bottom,
                    };
                    draw_round_box(
                        mem_dc,
                        &fill_rc,
                        self.s(8),
                        COL_ACCENT,
                        COL_ACCENT,
                        PS_SOLID as i32,
                    );
                }
            }

            BitBlt(hdc, 0, 0, r.w, r.h, mem_dc, 0, 0, SRCCOPY);
            SelectObject(mem_dc, old_bmp);
            DeleteObject(bmp as *mut c_void);
            DeleteDC(mem_dc);
        }

        unsafe fn paint_owner_button(&self, dis: &DRAWITEMSTRUCT) -> LRESULT {
            let id = dis.CtlID as isize;
            let disabled = (dis.itemState & ODS_DISABLED) != 0;
            let pressed = (dis.itemState & ODS_SELECTED) != 0;

            let (fill, border, text_col, font) = match id {
                ID_BTN_CONVERT => {
                    if self.is_converting {
                        (COL_CANCEL_DARK, COL_CANCEL_DARK, COL_WHITE, self.font_title)
                    } else if disabled {
                        (COL_BORDER_STRONG, COL_BORDER_STRONG, COL_WHITE, self.font_title)
                    } else if pressed {
                        (COL_ACCENT_PRESSED, COL_ACCENT_PRESSED, COL_WHITE, self.font_title)
                    } else {
                        (COL_ACCENT, COL_ACCENT, COL_WHITE, self.font_title)
                    }
                }
                ID_BTN_LANG => (
                    if pressed { COL_BORDER } else { COL_SURFACE_SOFT },
                    COL_BORDER_STRONG,
                    COL_TEXT_SUB,
                    self.font_small,
                ),
                ID_BTN_ADD_FILES | ID_BTN_ADD_FOLDER => (
                    if pressed { COL_SURFACE_SOFT } else { COL_CANVAS },
                    COL_BORDER_STRONG,
                    if disabled { COL_TEXT_MUTED } else { COL_TEXT_SUB },
                    self.font_small,
                ),
                _ => (
                    if pressed { COL_SURFACE_SOFT } else { COL_WHITE },
                    COL_BORDER_STRONG,
                    if disabled { COL_TEXT_MUTED } else { COL_TEXT_SUB },
                    self.font_small,
                ),
            };

            fill_solid_rect(dis.hDC, &dis.rcItem, COL_WHITE);
            draw_round_box(dis.hDC, &dis.rcItem, self.s(7), fill, border, PS_SOLID as i32);

            let label = get_text(dis.hwndItem);
            draw_text_line(
                dis.hDC,
                font,
                &label,
                dis.rcItem,
                text_col,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            1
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
            set_text(self.btn_lang, if is_zh { "English" } else { "繁體中文" });
            set_text(self.btn_browse, if is_zh { "瀏覽..." } else { "Browse..." });
            set_text(self.btn_open_out, if is_zh { "開啟資料夾" } else { "Open Folder" });

            set_text(
                self.chk_mirror,
                if is_zh {
                    "保留子資料夾階層結構"
                } else {
                    "Mirror subfolder structure"
                },
            );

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

            set_text(self.btn_add_files, if is_zh { "+ 新增檔案" } else { "+ Add Files" });
            set_text(self.btn_add_folder, if is_zh { "+ 新增資料夾" } else { "+ Add Folder" });
            set_text(self.btn_clear, if is_zh { "清空清單" } else { "Clear Queue" });
            self.update_convert_button_label();

            let cols = if is_zh {
                ["文件名稱", "子資料夾", "檔案大小", "狀態"]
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

            for idx in 0..self.queue.len() {
                self.update_row_status(idx);
            }
            InvalidateRect(self.hwnd, ptr::null(), 0);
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

            for ctrl in [
                self.btn_lang,
                self.btn_browse,
                self.btn_open_out,
                self.btn_add_files,
                self.btn_add_folder,
                self.btn_clear,
                self.btn_convert,
            ] {
                InvalidateRect(ctrl, ptr::null(), 0);
            }
        }

        fn format_status_cell(&self, item: &QueueItem) -> String {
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

        unsafe fn repaint_footer_and_header(&self) {
            InvalidateRect(self.hwnd, &self.rects.status_rect, 0);
            InvalidateRect(self.hwnd, &self.rects.counter_rect, 0);
            InvalidateRect(self.hwnd, &self.rects.progress_track, 0);
            let header_line = RECT {
                left: self.rects.queue_card.left,
                top: self.rects.queue_card.top,
                right: self.rects.queue_card.right,
                bottom: self.rects.queue_header_y,
            };
            InvalidateRect(self.hwnd, &header_line, 0);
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
            self.sync_queue_visibility();
            self.repaint_footer_and_header();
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
                self.repaint_footer_and_header();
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
            self.repaint_footer_and_header();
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
                    }
                }
            }

            self.repaint_footer_and_header();

            if finished {
                self.is_converting = false;
                self.cancel_flag = None;
                self.rx = None;
                self.update_convert_button_label();
                self.sync_buttons();
            }
        }

        unsafe fn handle_listview_customdraw(&self, lparam: LPARAM) -> LRESULT {
            let lvcd = &mut *(lparam as *mut NMLVCUSTOMDRAW);
            match lvcd.nmcd.dwDrawStage {
                CDDS_PREPAINT => CDRF_NOTIFYITEMDRAW as LRESULT,
                CDDS_ITEMPREPAINT => CDRF_NOTIFYSUBITEMDRAW as LRESULT,
                stage if stage == (CDDS_ITEMPREPAINT | CDDS_SUBITEM) => {
                    let row = lvcd.nmcd.dwItemSpec;
                    lvcd.clrTextBk = if row % 2 == 0 { COL_WHITE } else { COL_CANVAS };
                    lvcd.clrText = match lvcd.iSubItem {
                        0 => COL_TEXT_MAIN,
                        1 | 2 => COL_TEXT_MUTED,
                        3 => match self.queue.get(row).map(|q| &q.status) {
                            Some(ItemStatus::Done) => COL_EMERALD,
                            Some(ItemStatus::Converting) => COL_ACCENT,
                            Some(ItemStatus::Skipped) => COL_AMBER,
                            Some(ItemStatus::Error) => COL_RED,
                            _ => COL_TEXT_MUTED,
                        },
                        _ => COL_TEXT_MAIN,
                    };
                    CDRF_NEWFONT as LRESULT
                }
                _ => CDRF_DODEFAULT as LRESULT,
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
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                state.paint_window(hdc);
                EndPaint(hwnd, &ps);
                0
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                let hdc = wparam as HDC;
                SetBkColor(hdc, COL_WHITE);
                SetTextColor(hdc, COL_TEXT_SUB);
                state.brush_white as LRESULT
            }
            WM_CTLCOLOREDIT => {
                let hdc = wparam as HDC;
                SetBkColor(hdc, COL_INPUT_BG);
                SetTextColor(hdc, COL_TEXT_MAIN);
                state.brush_input as LRESULT
            }
            WM_DRAWITEM => {
                let dis = &*(lparam as *const DRAWITEMSTRUCT);
                state.paint_owner_button(dis)
            }
            WM_NOTIFY => {
                let nm = &*(lparam as *const NMHDR);
                if nm.hwndFrom == state.list_queue && nm.code == NM_CUSTOMDRAW {
                    return state.handle_listview_customdraw(lparam);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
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
                        state.sync_queue_visibility();
                        state.repaint_footer_and_header();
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
                for font in [
                    state.font_brand,
                    state.font_title,
                    state.font_small,
                ] {
                    if !font.is_null() {
                        DeleteObject(font as *mut c_void);
                    }
                }
                for brush in [state.brush_white, state.brush_input] {
                    if !brush.is_null() {
                        DeleteObject(brush as *mut c_void);
                    }
                }
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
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
            dpi_scale: 1.0,
            font_brand: ptr::null_mut(),
            font_title: ptr::null_mut(),
            font_small: ptr::null_mut(),
            brush_white: ptr::null_mut(),
            brush_input: ptr::null_mut(),
            btn_lang: ptr::null_mut(),
            edit_out: ptr::null_mut(),
            btn_browse: ptr::null_mut(),
            btn_open_out: ptr::null_mut(),
            chk_mirror: ptr::null_mut(),
            cmb_conflict: ptr::null_mut(),
            cmb_engine: ptr::null_mut(),
            btn_add_files: ptr::null_mut(),
            btn_add_folder: ptr::null_mut(),
            list_queue: ptr::null_mut(),
            btn_clear: ptr::null_mut(),
            btn_convert: ptr::null_mut(),
            rects: LayoutRects::default(),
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
            SetProcessDPIAware();
            CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32);

            let screen_dc = GetDC(ptr::null_mut());
            let dpi = if !screen_dc.is_null() {
                let d = GetDeviceCaps(screen_dc, LOGPIXELSX as i32);
                ReleaseDC(ptr::null_mut(), screen_dc);
                if d > 0 { d } else { 96 }
            } else {
                96
            };
            let init_scale = (dpi as f32 / 96.0).max(1.0);
            let init_w = (980.0 * init_scale).round() as i32;
            let init_h = (620.0 * init_scale).round() as i32;

            let icc = INITCOMMONCONTROLSEX {
                dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_LISTVIEW_CLASSES,
            };
            InitCommonControlsEx(&icc);

            let h_instance = GetModuleHandleW(ptr::null());
            let class_name = to_wstr("DocxDropMainWindow");
            let bg_brush = CreateSolidBrush(COL_CANVAS);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: h_instance,
                hIcon: ptr::null_mut(),
                hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
                hbrBackground: bg_brush,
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
                init_w,
                init_h,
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

            if !bg_brush.is_null() {
                DeleteObject(bg_brush as *mut c_void);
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
