//! Ventana nativa de Windows (API Win32 directa, sin crates).
//! El celular sigue usando la página web; la PC usa esta ventana.
#![allow(non_snake_case, clippy::upper_case_acronyms, dead_code)]

use crate::{find_peer, firewall, list_files, open_path, unique_path, upload_to, Row, State};
use std::{
    collections::HashSet,
    ffi::c_void,
    fs::{self, File},
    io::{Read, Write},
    mem::{size_of, zeroed},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering::Relaxed},
        Arc, Mutex, OnceLock,
    },
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

type H = isize;

/* ---------- estructuras Win32 ---------- */

#[repr(C)]
struct WNDCLASSEXW {
    cbSize: u32, style: u32,
    lpfnWndProc: unsafe extern "system" fn(H, u32, usize, isize) -> isize,
    cbClsExtra: i32, cbWndExtra: i32, hInstance: H, hIcon: H, hCursor: H, hbrBackground: H,
    lpszMenuName: *const u16, lpszClassName: *const u16, hIconSm: H,
}
#[repr(C)] #[derive(Default, Clone, Copy)] struct RECT { left: i32, top: i32, right: i32, bottom: i32 }
#[repr(C)] struct POINT { x: i32, y: i32 }
#[repr(C)] struct MSG { hwnd: H, message: u32, wParam: usize, lParam: isize, time: u32, pt: POINT, lPrivate: u32 }
#[repr(C)] struct INITCOMMONCONTROLSEX { dwSize: u32, dwICC: u32 }
#[repr(C)] struct NMHDR { hwndFrom: H, idFrom: usize, code: u32 }
#[repr(C)] struct LVCOLUMNW {
    mask: u32, fmt: i32, cx: i32, pszText: *mut u16, cchTextMax: i32, iSubItem: i32,
    iImage: i32, iOrder: i32, cxMin: i32, cxDefault: i32, cxIdeal: i32,
}
#[repr(C)] struct LVITEMW {
    mask: u32, iItem: i32, iSubItem: i32, state: u32, stateMask: u32, pszText: *mut u16, cchTextMax: i32,
    iImage: i32, lParam: isize, iIndent: i32, iGroupId: i32, cColumns: u32, puColumns: *mut u32,
    piColFmt: *mut i32, iGroup: i32,
}
#[repr(C)] struct TCITEMW { mask: u32, dwState: u32, dwStateMask: u32, pszText: *mut u16, cchTextMax: i32, iImage: i32, lParam: isize }
#[repr(C)] struct OPENFILENAMEW {
    lStructSize: u32, hwndOwner: H, hInstance: H, lpstrFilter: *const u16, lpstrCustomFilter: *mut u16,
    nMaxCustFilter: u32, nFilterIndex: u32, lpstrFile: *mut u16, nMaxFile: u32, lpstrFileTitle: *mut u16,
    nMaxFileTitle: u32, lpstrInitialDir: *const u16, lpstrTitle: *const u16, Flags: u32, nFileOffset: u16,
    nFileExtension: u16, lpstrDefExt: *const u16, lCustData: isize, lpfnHook: usize, lpTemplateName: *const u16,
    pvReserved: *mut c_void, dwReserved: u32, FlagsEx: u32,
}
#[repr(C)] struct FLASHWINFO { cbSize: u32, hwnd: H, dwFlags: u32, uCount: u32, dwTimeout: u32 }
#[repr(C)] struct FILETIME { lo: u32, hi: u32 }
#[repr(C)] #[derive(Default)] struct SYSTEMTIME { y: u16, mo: u16, dow: u16, d: u16, h: u16, mi: u16, s: u16, ms: u16 }

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(c: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(ex: u32, cls: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32,
                       parent: H, menu: H, inst: H, param: *mut c_void) -> H;
    fn DefWindowProcW(h: H, m: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(m: *mut MSG, h: H, a: u32, b: u32) -> i32;
    fn TranslateMessage(m: *const MSG) -> i32;
    fn DispatchMessageW(m: *const MSG) -> isize;
    fn IsDialogMessageW(h: H, m: *mut MSG) -> i32;
    fn PostQuitMessage(code: i32);
    fn PostMessageW(h: H, m: u32, w: usize, l: isize) -> i32;
    fn SendMessageW(h: H, m: u32, w: usize, l: isize) -> isize;
    fn ShowWindow(h: H, cmd: i32) -> i32;
    fn UpdateWindow(h: H) -> i32;
    fn GetDlgItem(h: H, id: i32) -> H;
    fn SetWindowTextW(h: H, s: *const u16) -> i32;
    fn GetWindowTextW(h: H, s: *mut u16, n: i32) -> i32;
    fn GetWindowTextLengthW(h: H) -> i32;
    fn EnableWindow(h: H, on: i32) -> i32;
    fn MoveWindow(h: H, x: i32, y: i32, w: i32, hh: i32, repaint: i32) -> i32;
    fn GetWindowRect(h: H, r: *mut RECT) -> i32;
    fn GetClientRect(h: H, r: *mut RECT) -> i32;
    fn SetWindowPos(h: H, after: H, x: i32, y: i32, w: i32, hh: i32, flags: u32) -> i32;
    fn InvalidateRect(h: H, r: *const RECT, erase: i32) -> i32;
    fn SetFocus(h: H) -> H;
    fn SetTimer(h: H, id: usize, ms: u32, f: *const c_void) -> usize;
    fn LoadCursorW(inst: H, name: *const u16) -> H;
    fn LoadIconW(inst: H, name: *const u16) -> H;
    fn SystemParametersInfoW(a: u32, b: u32, p: *mut c_void, w: u32) -> i32;
    fn AdjustWindowRectEx(r: *mut RECT, style: u32, menu: i32, ex: u32) -> i32;
    fn MessageBoxW(h: H, text: *const u16, cap: *const u16, t: u32) -> i32;
    fn FlashWindowEx(f: *const FLASHWINFO) -> i32;
    fn SetProcessDPIAware() -> i32;
    fn GetDC(h: H) -> H;
    fn ReleaseDC(h: H, dc: H) -> i32;
    fn OpenClipboard(h: H) -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(fmt: u32, mem: H) -> H;
    fn CloseClipboard() -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> H;
    fn GlobalAlloc(flags: u32, n: usize) -> H;
    fn GlobalLock(m: H) -> *mut c_void;
    fn GlobalUnlock(m: H) -> i32;
    fn FileTimeToLocalFileTime(a: *const FILETIME, b: *mut FILETIME) -> i32;
    fn FileTimeToSystemTime(a: *const FILETIME, b: *mut SYSTEMTIME) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn GetDeviceCaps(dc: H, idx: i32) -> i32;
    fn CreateFontW(h: i32, w: i32, esc: i32, ori: i32, weight: i32, it: u32, ul: u32, so: u32, cs: u32,
                   op: u32, cp: u32, q: u32, pf: u32, face: *const u16) -> H;
}
#[link(name = "comctl32")]
extern "system" { fn InitCommonControlsEx(i: *const INITCOMMONCONTROLSEX) -> i32; }
#[link(name = "comdlg32")]
extern "system" { fn GetOpenFileNameW(o: *mut OPENFILENAMEW) -> i32; }
#[link(name = "shell32")]
extern "system" {
    fn DragQueryFileW(d: H, i: u32, buf: *mut u16, n: u32) -> u32;
    fn DragFinish(d: H);
}

/* ---------- constantes ---------- */

const WS_CHILD: u32 = 0x4000_0000; const WS_VISIBLE: u32 = 0x1000_0000; const WS_TABSTOP: u32 = 0x0001_0000;
const WS_GROUP: u32 = 0x0002_0000; const WS_CAPTION: u32 = 0x00C0_0000; const WS_SYSMENU: u32 = 0x0008_0000;
const WS_MINIMIZEBOX: u32 = 0x0002_0000; const WS_CLIPCHILDREN: u32 = 0x0200_0000; const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
const WS_EX_CLIENTEDGE: u32 = 0x200; const WS_EX_ACCEPTFILES: u32 = 0x10; const WS_EX_CONTROLPARENT: u32 = 0x1_0000;
const BS_GROUPBOX: u32 = 7; const BS_AUTORADIOBUTTON: u32 = 9; const ES_AUTOHSCROLL: u32 = 0x80;
const SS_RIGHT: u32 = 2; const SS_CENTERIMAGE: u32 = 0x200; const SS_ENDELLIPSIS: u32 = 0x4000;
const LVS_REPORT: u32 = 1; const LVS_SHOWSELALWAYS: u32 = 8;

const WM_DESTROY: u32 = 2; const WM_SIZE: u32 = 5; const WM_SETREDRAW: u32 = 0x0B; const WM_SETFONT: u32 = 0x30;
const WM_NOTIFY: u32 = 0x4E; const WM_COMMAND: u32 = 0x111; const WM_TIMER: u32 = 0x113; const WM_DROPFILES: u32 = 0x233;
const WM_STATUS: u32 = 0x8001; const WM_PROGRESS: u32 = 0x8002; const WM_DONE: u32 = 0x8003; const WM_PEER: u32 = 0x8004;

const BM_SETCHECK: u32 = 0xF1; const EM_SETCUEBANNER: u32 = 0x1501; const EN_CHANGE: usize = 0x300;
const PBM_SETPOS: u32 = 0x402; const SB_SETTEXTW: u32 = 0x40B;
const TCM_GETCURSEL: u32 = 0x130B; const TCM_SETCURSEL: u32 = 0x130C; const TCM_SETITEMW: u32 = 0x133D;
const TCM_INSERTITEMW: u32 = 0x133E; const TCM_ADJUSTRECT: u32 = 0x1328; const TCN_SELCHANGE: i32 = -551;
const LVM_DELETEALLITEMS: u32 = 0x1009; const LVM_GETNEXTITEM: u32 = 0x100C; const LVM_SETEXTENDEDLISTVIEWSTYLE: u32 = 0x1036;
const LVM_INSERTITEMW: u32 = 0x104D; const LVM_INSERTCOLUMNW: u32 = 0x1061; const LVM_SETITEMTEXTW: u32 = 0x1074;
const LVNI_SELECTED: isize = 2; const NM_DBLCLK: i32 = -3; const NM_RETURN: i32 = -4;

/* ---------- ids de controles ---------- */

const ID_MYIP: i32 = 100; const ID_COPY: i32 = 101; const ID_RPC: i32 = 102; const ID_RCEL: i32 = 103;
const ID_IPLBL: i32 = 104; const ID_IP: i32 = 105; const ID_TEST: i32 = 106; const ID_PEER: i32 = 107;
const ID_CELTXT: i32 = 108; const ID_PICK: i32 = 109; const ID_DROP: i32 = 110; const ID_PROG: i32 = 111;
const ID_PCT: i32 = 112; const ID_TAB: i32 = 113; const ID_LIST: i32 = 114; const ID_OPEN: i32 = 115;
const ID_FOLDER: i32 = 116; const ID_DEL: i32 = 117; const ID_FW: i32 = 118; const ID_STATUS: i32 = 119;
const ID_VSEND: i32 = 120; const ID_VRECV: i32 = 121; const ID_HINT: i32 = 122; const ID_GDEST: i32 = 123;
const ID_GADDR: i32 = 124; const ID_ADDRTXT: i32 = 125; const ID_ADDRTXT2: i32 = 126; const ID_LISTLBL: i32 = 127;
const BS_PUSHLIKE: u32 = 0x1000;

// Tamaño de la ventana (área interior, en unidades a 100 % de escala).
const CLIENT_W: i32 = 680;
const CLIENT_H: i32 = 660;
const MIN_W: i32 = 600;
const MIN_H: i32 = 520;
const WS_THICKFRAME: u32 = 0x0004_0000; const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
const WM_GETMINMAXINFO: u32 = 0x24; const LVM_SETCOLUMNWIDTH: u32 = 0x101E;
#[repr(C)] struct MINMAXINFO { reserved: POINT, max_size: POINT, max_pos: POINT, min_track: POINT, max_track: POINT }

/* ---------- estado ---------- */

static HWND: AtomicIsize = AtomicIsize::new(0);
static DPI: AtomicIsize = AtomicIsize::new(96);
static FONT: AtomicIsize = AtomicIsize::new(0);
static CW: AtomicIsize = AtomicIsize::new(CLIENT_W as isize); // tamaño actual del interior (unidades lógicas)
static CH: AtomicIsize = AtomicIsize::new(CLIENT_H as isize);
static MIN_PX: Mutex<(i32, i32)> = Mutex::new((0, 0));
static VIEW: AtomicUsize = AtomicUsize::new(0); // 0 = Enviar, 1 = Recibir
static NEW: AtomicUsize = AtomicUsize::new(0);  // recibidos sin ver
static SENT: Mutex<Vec<Row>> = Mutex::new(Vec::new()); // enviados en esta sesión
static CEL: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static ST: OnceLock<Arc<State>> = OnceLock::new();
static SHOWN: Mutex<Vec<Row>> = Mutex::new(Vec::new());
static KNOWN: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn st() -> &'static State { ST.get().expect("estado") }
fn w(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }
fn sc(v: i32) -> i32 { v * DPI.load(Relaxed) as i32 / 96 }
fn hwnd() -> H { HWND.load(Relaxed) }
fn item(id: i32) -> H { unsafe { GetDlgItem(hwnd(), id) } }
fn set_text(id: i32, s: &str) { unsafe { SetWindowTextW(item(id), w(s).as_ptr()); } }
fn show(id: i32, on: bool) { unsafe { ShowWindow(item(id), if on { 5 } else { 0 }); } }
fn enable(id: i32, on: bool) { unsafe { EnableWindow(item(id), on as i32); } }
fn status(s: &str) { unsafe { SendMessageW(item(ID_STATUS), SB_SETTEXTW, 0, w(s).as_ptr() as isize); } }
fn get_text(id: i32) -> String {
    unsafe {
        let h = item(id);
        let n = GetWindowTextLengthW(h);
        let mut b = vec![0u16; n as usize + 1];
        let got = GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32);
        String::from_utf16_lossy(&b[..got.max(0) as usize])
    }
}
fn my_addr() -> String {
    st().ips.first().map(|ip| crate::addr(ip, st().port)).unwrap_or_else(|| "(sin red)".into())
}
/// Qué muestra la lista: 0 = recibidos, 1 = listos para el celular, 2 = enviados a otra PC.
fn src() -> usize { if VIEW.load(Relaxed) == 1 { 0 } else if CEL.load(Relaxed) { 1 } else { 2 } }
fn list_dir() -> Option<&'static Path> {
    match src() { 0 => Some(&st().inbox), 1 => Some(&st().outbox), _ => None }
}
fn place(id: i32, x: i32, y: i32, cx: i32, cy: i32) { unsafe { MoveWindow(item(id), sc(x), sc(y), sc(cx), sc(cy), 1); } }
fn post_text(h: H, msg: u32, wp: usize, text: String) {
    unsafe { PostMessageW(h, msg, wp, Box::into_raw(Box::new(text)) as isize); }
}
unsafe fn take_text(lp: isize) -> String {
    if lp == 0 { String::new() } else { *Box::from_raw(lp as *mut String) }
}

#[cfg(windows)]
fn wide_path(v: &[u16]) -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    PathBuf::from(std::ffi::OsString::from_wide(v))
}
#[cfg(not(windows))]
fn wide_path(v: &[u16]) -> PathBuf { PathBuf::from(String::from_utf16_lossy(v)) }

fn ip_file() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
        .join("ShareTxShend").join("ultima_ip.txt")
}

/* ---------- creación de controles ---------- */

unsafe fn font(pt: i32, weight: i32) -> H {
    CreateFontW(-(pt * DPI.load(Relaxed) as i32 / 72), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, w("Segoe UI").as_ptr())
}

unsafe fn ctl(class: &str, text: &str, style: u32, ex: u32, x: i32, y: i32, cx: i32, cy: i32, id: i32) -> H {
    let h = CreateWindowExW(ex, w(class).as_ptr(), w(text).as_ptr(), WS_CHILD | WS_VISIBLE | style,
        sc(x), sc(y), sc(cx), sc(cy), hwnd(), id as H, GetModuleHandleW(null()), null_mut());
    SendMessageW(h, WM_SETFONT, FONT.load(Relaxed) as usize, 1);
    h
}

unsafe fn build() {
    // Se crean sin posición; `layout()` acomoda todo según el tamaño de la ventana.
    // --- Los dos botones principales ---
    let big = font(14, 700);
    for (id, t, extra) in [(ID_VSEND, "Enviar", WS_GROUP | WS_TABSTOP), (ID_VRECV, "Recibir", 0)] {
        let b = ctl("BUTTON", t, BS_AUTORADIOBUTTON | BS_PUSHLIKE | extra, 0, 0, 0, 0, 0, id);
        SendMessageW(b, WM_SETFONT, big as usize, 1);
    }
    ctl("STATIC", "", SS_ENDELLIPSIS | WS_GROUP, 0, 0, 0, 0, 0, ID_HINT);

    // --- Pantalla Enviar ---
    ctl("BUTTON", "¿A quién le envías?", BS_GROUPBOX, 0, 0, 0, 0, 0, ID_GDEST);
    ctl("BUTTON", "A otra PC", BS_AUTORADIOBUTTON | WS_GROUP | WS_TABSTOP, 0, 0, 0, 0, 0, ID_RPC);
    ctl("BUTTON", "A un celular", BS_AUTORADIOBUTTON, 0, 0, 0, 0, 0, ID_RCEL);
    ctl("STATIC", "IP de la otra PC:", SS_CENTERIMAGE, 0, 0, 0, 0, 0, ID_IPLBL);
    let saved = fs::read_to_string(ip_file()).unwrap_or_default();
    let ed = ctl("EDIT", saved.trim(), ES_AUTOHSCROLL | WS_TABSTOP | WS_GROUP, WS_EX_CLIENTEDGE, 0, 0, 0, 0, ID_IP);
    SendMessageW(ed, EM_SETCUEBANNER, 1, w("192.168.1.20").as_ptr() as isize);
    ctl("BUTTON", "Probar", WS_TABSTOP, 0, 0, 0, 0, 0, ID_TEST);
    ctl("STATIC", "", SS_CENTERIMAGE | SS_ENDELLIPSIS, 0, 0, 0, 0, 0, ID_PEER);
    ctl("STATIC", &format!("En el celular abre  {}  en el navegador y toca Recibir.", my_addr()),
        SS_CENTERIMAGE | SS_ENDELLIPSIS, 0, 0, 0, 0, 0, ID_CELTXT);
    ctl("BUTTON", "Elegir archivos y enviar…", WS_TABSTOP | WS_GROUP, 0, 0, 0, 0, 0, ID_PICK);
    ctl("STATIC", "o arrástralos a esta ventana", SS_CENTERIMAGE | SS_ENDELLIPSIS, 0, 0, 0, 0, 0, ID_DROP);
    ctl("msctls_progress32", "", 0, 0, 0, 0, 0, 0, ID_PROG);
    ctl("STATIC", "", SS_RIGHT | SS_CENTERIMAGE, 0, 0, 0, 0, 0, ID_PCT);

    // --- Pantalla Recibir ---
    ctl("BUTTON", "Tu dirección", BS_GROUPBOX, 0, 0, 0, 0, 0, ID_GADDR);
    ctl("STATIC", "Quien te va a enviar necesita esta dirección:", SS_ENDELLIPSIS, 0, 0, 0, 0, 0, ID_ADDRTXT);
    let ip = ctl("STATIC", &my_addr(), SS_CENTERIMAGE, 0, 0, 0, 0, 0, ID_MYIP);
    SendMessageW(ip, WM_SETFONT, font(22, 700) as usize, 1);
    ctl("BUTTON", "Copiar", WS_TABSTOP | WS_GROUP, 0, 0, 0, 0, 0, ID_COPY);
    ctl("STATIC", "Otra PC: la escribe en Enviar → A otra PC.   Celular: la escribe en su navegador.",
        SS_ENDELLIPSIS, 0, 0, 0, 0, 0, ID_ADDRTXT2);

    // --- Lista (la usan las dos pantallas) ---
    ctl("STATIC", "", SS_ENDELLIPSIS, 0, 0, 0, 0, 0, ID_LISTLBL);
    let lv = ctl("SysListView32", "", LVS_REPORT | LVS_SHOWSELALWAYS | WS_TABSTOP | WS_GROUP, WS_EX_CLIENTEDGE, 0, 0, 0, 0, ID_LIST);
    SendMessageW(lv, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, 0x20 | 0x1_0000); // fila completa + doble buffer
    for (i, (t, cx, right)) in [("Nombre", 300, false), ("Tamaño", 90, true), ("Fecha", 150, false)].iter().enumerate() {
        let mut s = w(t);
        let mut c: LVCOLUMNW = zeroed();
        c.mask = 1 | 2 | 4;
        c.fmt = *right as i32;
        c.cx = sc(*cx);
        c.pszText = s.as_mut_ptr();
        SendMessageW(lv, LVM_INSERTCOLUMNW, i, &c as *const _ as isize);
    }

    // --- Botones de abajo ---
    ctl("BUTTON", "Abrir", WS_TABSTOP | WS_GROUP, 0, 0, 0, 0, 0, ID_OPEN);
    ctl("BUTTON", "Abrir carpeta", WS_TABSTOP, 0, 0, 0, 0, 0, ID_FOLDER);
    ctl("BUTTON", "Borrar", WS_TABSTOP, 0, 0, 0, 0, 0, ID_DEL);
    ctl("BUTTON", "Permitir en firewall", WS_TABSTOP, 0, 0, 0, 0, 0, ID_FW);
    ctl("msctls_statusbar32", "", 0, 0, 0, 0, 0, 0, ID_STATUS);

    let others: Vec<String> = st().ips.iter().skip(1).map(|i| crate::addr(i, st().port)).collect();
    status(&if others.is_empty() { "Listo.".to_string() } else { format!("Listo. Otras direcciones de esta PC: {}", others.join(" · ")) });
}

/// Acomoda todos los controles según el tamaño actual de la ventana.
fn layout() {
    let (cw, ch) = (CW.load(Relaxed) as i32, CH.load(Relaxed) as i32);
    let m = 16; // margen
    let ww = cw - 2 * m; // ancho útil
    let send = VIEW.load(Relaxed) == 0;
    let cel = CEL.load(Relaxed);

    // alto real de la barra de estado
    let sb = unsafe {
        let mut r = RECT::default();
        GetWindowRect(item(ID_STATUS), &mut r);
        (r.bottom - r.top) * 96 / DPI.load(Relaxed) as i32
    };

    let half = (ww - 12) / 2;
    place(ID_VSEND, m, 14, half, 58);
    place(ID_VRECV, m + half + 12, 14, ww - half - 12, 58);
    place(ID_HINT, m, 82, ww, 22);

    // Enviar
    place(ID_GDEST, m, 112, ww, 104);
    place(ID_RPC, m + 16, 138, 140, 26);
    place(ID_RCEL, m + 170, 138, 180, 26);
    place(ID_IPLBL, m + 16, 174, 120, 28);
    place(ID_IP, m + 140, 174, 210, 28);
    place(ID_TEST, m + 360, 173, 96, 30);
    place(ID_PEER, m + 466, 174, (ww - 482).max(0), 28);
    place(ID_CELTXT, m + 16, 174, ww - 32, 28);
    place(ID_PICK, m, 230, 250, 40);
    place(ID_DROP, m + 264, 230, ww - 264, 40);
    place(ID_PROG, m, 286, ww - 96, 18);
    place(ID_PCT, m + ww - 90, 283, 90, 24);

    // Recibir
    place(ID_GADDR, m, 112, ww, 140);
    place(ID_ADDRTXT, m + 16, 136, ww - 32, 22);
    place(ID_MYIP, m + 16, 160, ww - 160, 54);
    place(ID_COPY, m + ww - 126, 170, 110, 34);
    place(ID_ADDRTXT2, m + 16, 218, ww - 32, 24);

    // Botones de abajo
    let by = ch - sb - 12 - 34;
    let with_buttons = !send || cel;
    place(ID_OPEN, m, by, 100, 34);
    place(ID_FOLDER, m + 108, by, 130, 34);
    place(ID_DEL, m + 246, by, 100, 34);
    place(ID_FW, m + ww - 180, by, 180, 34);

    // Lista
    let top = if send { 318 } else { 266 };
    let bottom = if with_buttons { by - 12 } else { ch - sb - 12 };
    place(ID_LISTLBL, m, top, ww, 22);
    place(ID_LIST, m, top + 26, ww, (bottom - top - 26).max(60));
    unsafe {
        let name_w = (ww - 90 - 150 - 26).max(120);
        SendMessageW(item(ID_LIST), LVM_SETCOLUMNWIDTH, 0, sc(name_w) as isize);
        InvalidateRect(hwnd(), null(), 1);
    }
}

/* ---------- ventana ---------- */

pub fn run(state: Arc<State>) {
    let _ = ST.set(state);
    unsafe {
        SetProcessDPIAware();
        let icc = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: 0x1 | 0x4 | 0x8 | 0x20 | 0x4000 };
        InitCommonControlsEx(&icc);
        let dc = GetDC(0);
        DPI.store(GetDeviceCaps(dc, 90).max(96) as isize, Relaxed);
        ReleaseDC(0, dc);
        FONT.store(font(10, 400), Relaxed);

        let inst = GetModuleHandleW(null());
        let mut icon = LoadIconW(inst, 1 as *const u16); // icono embebido por build.rs
        if icon == 0 { icon = LoadIconW(0, 32512 as *const u16); }
        let cls = w("ShareTxShendVentana");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32, style: 0x3, lpfnWndProc: wndproc, cbClsExtra: 0, cbWndExtra: 0,
            hInstance: inst, hIcon: icon, hCursor: LoadCursorW(0, 32512 as *const u16), hbrBackground: 16,
            lpszMenuName: null(), lpszClassName: cls.as_ptr(), hIconSm: 0,
        };
        RegisterClassExW(&wc);

        // Ventana normal: se puede mover, agrandar, maximizar y minimizar. Sale centrada.
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_THICKFRAME | WS_CLIPCHILDREN;
        let ex = WS_EX_ACCEPTFILES | WS_EX_CONTROLPARENT;
        let outer = |cw: i32, chh: i32| {
            let mut r = RECT { left: 0, top: 0, right: sc(cw), bottom: sc(chh) };
            AdjustWindowRectEx(&mut r, style, 0, ex);
            (r.right - r.left, r.bottom - r.top)
        };
        *MIN_PX.lock().unwrap() = outer(MIN_W, MIN_H);
        let mut wa = RECT::default();
        SystemParametersInfoW(0x30, 0, &mut wa as *mut _ as *mut c_void, 0);
        let (aw, ah) = (wa.right - wa.left, wa.bottom - wa.top);
        let (mut ww, mut wh) = outer(CLIENT_W, CLIENT_H);
        // En pantallas chicas, que no se salga: usa lo que haya disponible.
        ww = ww.min(aw * 95 / 100).max(MIN_PX.lock().unwrap().0.min(aw));
        wh = wh.min(ah * 95 / 100).max(MIN_PX.lock().unwrap().1.min(ah));
        let x = wa.left + (aw - ww).max(0) / 2;
        let y = wa.top + (ah - wh).max(0) / 2;
        let h = CreateWindowExW(ex, cls.as_ptr(), w("ShareTxShend").as_ptr(), style, x, y, ww, wh, 0, 0, inst, null_mut());
        if h == 0 { return; }
        HWND.store(h, Relaxed);
        build();
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        SendMessageW(h, WM_SIZE, 0, (((r.bottom as isize) & 0xFFFF) << 16) | ((r.right as isize) & 0xFFFF));
        apply_view();
        ShowWindow(h, 5);
        UpdateWindow(h);
        SetTimer(h, 1, 2000, null());

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            if IsDialogMessageW(h, &mut msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

unsafe extern "system" fn wndproc(h: H, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_COMMAND => {
            let (id, code) = ((wp & 0xFFFF) as i32, (wp >> 16) & 0xFFFF);
            if id == ID_IP && code == EN_CHANGE { set_text(ID_PEER, ""); }
            else if code == 0 { on_click(id); }
            0
        }
        WM_NOTIFY => {
            let nm = &*(lp as *const NMHDR);
            match (nm.idFrom as i32, nm.code as i32) {
                (ID_LIST, NM_DBLCLK) | (ID_LIST, NM_RETURN) => open_selected(),
                _ => {}
            }
            0
        }
        WM_TIMER => { refresh(false); 0 }
        WM_DROPFILES => {
            let d = wp as H;
            let n = DragQueryFileW(d, u32::MAX, null_mut(), 0);
            let mut paths = Vec::new();
            for i in 0..n {
                let len = DragQueryFileW(d, i, null_mut(), 0) as usize;
                let mut b = vec![0u16; len + 1];
                DragQueryFileW(d, i, b.as_mut_ptr(), b.len() as u32);
                paths.push(wide_path(&b[..len]));
            }
            DragFinish(d);
            if VIEW.load(Relaxed) == 1 { status("Para mandar archivos, primero toca Enviar."); } else { start_send(paths); }
            0
        }
        WM_SIZE => {
            SendMessageW(item(ID_STATUS), WM_SIZE, 0, 0);
            if wp != 1 && item(ID_LIST) != 0 { // 1 = minimizada
                let dpi = DPI.load(Relaxed);
                CW.store((lp & 0xFFFF) * 96 / dpi, Relaxed);
                CH.store(((lp >> 16) & 0xFFFF) * 96 / dpi, Relaxed);
                layout();
            }
            0
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp as *mut MINMAXINFO);
            let (mw, mh) = *MIN_PX.lock().unwrap();
            if mw > 0 { mm.min_track = POINT { x: mw, y: mh }; }
            0
        }
        WM_STATUS => { status(&take_text(lp)); 0 }
        WM_PROGRESS => {
            let label = take_text(lp);
            SendMessageW(item(ID_PROG), PBM_SETPOS, wp, 0);
            set_text(ID_PCT, &format!("{wp}%"));
            status(&format!("Enviando {label}…"));
            0
        }
        WM_DONE => {
            let text = take_text(lp);
            BUSY.store(false, Relaxed);
            enable(ID_PICK, true);
            SendMessageW(item(ID_PROG), PBM_SETPOS, if wp > 0 { 100 } else { 0 }, 0);
            set_text(ID_PCT, if wp > 0 { "Listo" } else { "" });
            status(&text);
            refresh(true);
            0
        }
        WM_PEER => {
            let text = take_text(lp);
            set_text(ID_PEER, if wp == 1 { "Conectada" } else { "Sin respuesta" });
            enable(ID_TEST, true);
            status(&text);
            0
        }
        WM_DESTROY => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/* ---------- acciones ---------- */

unsafe fn on_click(id: i32) {
    match id {
        ID_COPY => status(if copy_text(&my_addr()) { "Dirección copiada." } else { "No se pudo copiar." }),
        ID_VSEND => { VIEW.store(0, Relaxed); apply_view() }
        ID_VRECV => { VIEW.store(1, Relaxed); apply_view() }
        ID_RPC => { CEL.store(false, Relaxed); apply_view() }
        ID_RCEL => { CEL.store(true, Relaxed); apply_view() }
        1 | ID_TEST => if VIEW.load(Relaxed) == 0 && !CEL.load(Relaxed) { test_peer() }, // 1 = Enter
        ID_PICK => { let f = pick_files(); start_send(f) }
        ID_OPEN => open_selected(),
        ID_FOLDER => if let Some(d) = list_dir() { open_path(d) },
        ID_DEL => delete_selected(),
        ID_FW => status(if firewall() {
            "Acepta el aviso de Windows (Sí) y prueba de nuevo desde el celular o la otra PC."
        } else { "No se pudo abrir el aviso de Windows." }),
        _ => {}
    }
}

/// Muestra la pantalla elegida (Enviar o Recibir) y oculta la otra.
fn apply_view() {
    let send = VIEW.load(Relaxed) == 0;
    let cel = CEL.load(Relaxed);
    unsafe {
        SendMessageW(item(ID_VSEND), BM_SETCHECK, send as usize, 0);
        SendMessageW(item(ID_VRECV), BM_SETCHECK, !send as usize, 0);
        SendMessageW(item(ID_RPC), BM_SETCHECK, !cel as usize, 0);
        SendMessageW(item(ID_RCEL), BM_SETCHECK, cel as usize, 0);
    }
    for id in [ID_GDEST, ID_RPC, ID_RCEL, ID_PICK, ID_DROP, ID_PROG, ID_PCT] { show(id, send); }
    for id in [ID_IPLBL, ID_IP, ID_TEST, ID_PEER] { show(id, send && !cel); }
    show(ID_CELTXT, send && cel);
    for id in [ID_GADDR, ID_ADDRTXT, ID_MYIP, ID_COPY, ID_ADDRTXT2, ID_FW] { show(id, !send); }
    for id in [ID_OPEN, ID_FOLDER, ID_DEL] { show(id, !send || cel); }
    set_text(ID_DEL, if send { "Quitar" } else { "Borrar" });
    set_text(ID_DROP, if cel { "o arrástralos aquí: quedan listos para el celular" } else { "o arrástralos a esta ventana" });

    if send {
        set_text(ID_HINT, "Manda archivos desde esta PC a otra PC o a un celular.");
        set_text(ID_LISTLBL, if cel { "Listos para el celular (en el celular toca Recibir):" } else { "Enviados ahora:" });
    } else {
        set_text(ID_HINT, "Aquí llegan los archivos que te mandan desde otra PC o desde el celular.");
        set_text(ID_LISTLBL, "Archivos que te mandaron:");
        NEW.store(0, Relaxed);
        set_text(ID_VRECV, "Recibir");
    }
    layout();
    refresh(true);
}

fn test_peer() {
    let ip = get_text(ID_IP).trim().to_string();
    if ip.is_empty() { status("Escribe la IP de la otra PC."); unsafe { SetFocus(item(ID_IP)); } return; }
    enable(ID_TEST, false);
    set_text(ID_PEER, "Buscando…");
    let h = hwnd();
    thread::spawn(move || match find_peer(&ip) {
        Some(a) => post_text(h, WM_PEER, 1, format!("La otra PC ({a}) responde. Ya puedes enviar.")),
        None => post_text(h, WM_PEER, 0, format!("{ip} no responde. Revisa la IP y que la otra PC tenga ShareTxShend abierto.")),
    });
}

fn start_send(paths: Vec<PathBuf>) {
    if paths.is_empty() { return; }
    let files: Vec<PathBuf> = paths.into_iter().filter(|p| p.is_file()).collect();
    if files.is_empty() { status("Solo se pueden enviar archivos, no carpetas."); return; }
    if BUSY.load(Relaxed) { status("Espera a que termine el envío actual."); return; }
    let target = if CEL.load(Relaxed) { None } else {
        let ip = get_text(ID_IP).trim().to_string();
        if ip.is_empty() {
            status("Escribe la IP de la otra PC.");
            unsafe { SetFocus(item(ID_IP)); }
            return;
        }
        let f = ip_file();
        if let Some(d) = f.parent() { let _ = fs::create_dir_all(d); }
        let _ = fs::write(f, &ip);
        Some(ip)
    };
    BUSY.store(true, Relaxed);
    enable(ID_PICK, false);
    unsafe { SendMessageW(item(ID_PROG), PBM_SETPOS, 0, 0); }
    set_text(ID_PCT, "");
    let (h, outbox) = (hwnd(), st().outbox.clone());
    thread::spawn(move || {
        let peer = match &target {
            Some(ip) => {
                post_text(h, WM_STATUS, 0, format!("Buscando {ip}…"));
                match find_peer(ip) {
                    Some(a) => Some(a),
                    None => return post_text(h, WM_DONE, 0,
                        format!("{ip} no responde. Revisa la IP y que la otra PC tenga ShareTxShend abierto.")),
                }
            }
            None => None,
        };
        let total = files.len();
        let (mut ok, mut err) = (0usize, String::new());
        for (i, f) in files.iter().enumerate() {
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "archivo".into());
            let label = if total > 1 { format!("({}/{}) {name}", i + 1, total) } else { name.clone() };
            let mut last = usize::MAX;
            let mut prog = |done: u64, len: u64| {
                let p = if len == 0 { 100 } else { (done * 100 / len) as usize };
                if p != last { last = p; post_text(h, WM_PROGRESS, p, label.clone()); }
            };
            let r = match &peer {
                Some(a) => upload_to(a, f, &name, &mut prog),
                None => copy_into(&outbox, f, &name, &mut prog),
            };
            match r {
                Ok(()) => {
                    ok += 1;
                    if peer.is_some() {
                        let size = fs::metadata(f).map(|m| m.len()).unwrap_or(0);
                        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                        SENT.lock().unwrap().insert(0, (name.clone(), size, now));
                    }
                }
                Err(e) => err = format!("{name}: {e}"),
            }
        }
        let msg = match (ok, err.is_empty(), &peer) {
            (_, false, _) => format!("Se enviaron {ok} de {total}. Error en {err}"),
            (1, true, Some(_)) => "Archivo enviado.".into(),
            (n, true, Some(_)) => format!("{n} archivos enviados."),
            (1, true, None) => "Listo para el celular: en el celular toca Recibir.".into(),
            (n, true, None) => format!("{n} archivos listos para el celular: en el celular toca Recibir."),
        };
        post_text(h, WM_DONE, ok, msg);
    });
}

fn copy_into(dir: &Path, src: &Path, name: &str, prog: &mut dyn FnMut(u64, u64)) -> Result<(), String> {
    let mut f = File::open(src).map_err(|e| e.to_string())?;
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = dir.join(format!(".{nanos}.part"));
    let res = (|| -> std::io::Result<()> {
        let mut out = File::create(&tmp)?;
        let mut buf = vec![0u8; crate::CHUNK];
        let mut done = 0u64;
        prog(0, len);
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 { break; }
            out.write_all(&buf[..n])?;
            done += n as u64;
            prog(done, len);
        }
        out.flush()
    })();
    if let Err(e) = res { let _ = fs::remove_file(&tmp); return Err(e.to_string()); }
    fs::rename(&tmp, unique_path(dir, &crate::safe_name(name))).map_err(|e| { let _ = fs::remove_file(&tmp); e.to_string() })
}

fn selected() -> Vec<String> {
    let rows = SHOWN.lock().unwrap().clone();
    let lv = item(ID_LIST);
    let mut out = Vec::new();
    let mut i: isize = -1;
    loop {
        i = unsafe { SendMessageW(lv, LVM_GETNEXTITEM, i as usize, LVNI_SELECTED) };
        if i < 0 { break; }
        if let Some(r) = rows.get(i as usize) { out.push(r.0.clone()); }
    }
    out
}

fn open_selected() {
    let names = selected();
    let Some(dir) = list_dir() else { return };
    if names.is_empty() { return status("Selecciona un archivo de la lista."); }
    for n in names { open_path(&dir.join(n)); }
}

fn delete_selected() {
    let names = selected();
    let Some(dir) = list_dir() else { return };
    if names.is_empty() { return status("Selecciona un archivo de la lista."); }
    let quitar = src() == 1;
    let q = match (names.len(), quitar) {
        (1, false) => format!("¿Borrar \"{}\"?", names[0]),
        (n, false) => format!("¿Borrar {n} archivos?"),
        (1, true) => format!("¿Quitar \"{}\" de lo que ve el celular?", names[0]),
        (n, true) => format!("¿Quitar {n} archivos de lo que ve el celular?"),
    };
    let r = unsafe { MessageBoxW(hwnd(), w(&q).as_ptr(), w("ShareTxShend").as_ptr(), 0x4 | 0x20) };
    if r != 6 { return; }
    let fails = names.iter().filter(|n| fs::remove_file(dir.join(n)).is_err()).count();
    status(if fails == 0 { "Hecho." } else { "Algunos archivos no se pudieron borrar (¿están abiertos?)." });
    refresh(true);
}

unsafe fn copy_text(s: &str) -> bool {
    let v = w(s);
    if OpenClipboard(hwnd()) == 0 { return false; }
    EmptyClipboard();
    let m = GlobalAlloc(2, v.len() * 2);
    let ok = m != 0 && {
        let p = GlobalLock(m) as *mut u16;
        std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len());
        GlobalUnlock(m);
        SetClipboardData(13, m) != 0
    };
    CloseClipboard();
    ok
}

unsafe fn pick_files() -> Vec<PathBuf> {
    let mut buf = vec![0u16; 64 * 1024];
    let filter = w("Todos los archivos\0*.*\0");
    let title = w("Elegir archivos para enviar");
    let mut o: OPENFILENAMEW = zeroed();
    o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    o.hwndOwner = hwnd();
    o.lpstrFilter = filter.as_ptr();
    o.lpstrFile = buf.as_mut_ptr();
    o.nMaxFile = buf.len() as u32;
    o.lpstrTitle = title.as_ptr();
    o.Flags = 0x200 | 0x8_0000 | 0x1000 | 0x800 | 0x8; // multiselección, explorer, deben existir, no cambiar carpeta
    if GetOpenFileNameW(&mut o) == 0 { return Vec::new(); }
    let parts: Vec<&[u16]> = buf.split(|c| *c == 0).take_while(|p| !p.is_empty()).collect();
    match parts.len() {
        0 => Vec::new(),
        1 => vec![wide_path(parts[0])],
        _ => { let dir = wide_path(parts[0]); parts[1..].iter().map(|p| dir.join(wide_path(p))).collect() }
    }
}

/* ---------- lista de archivos ---------- */

fn size_txt(n: u64) -> String {
    let u = ["B", "KB", "MB", "GB"];
    let (mut v, mut i) = (n as f64, 0);
    while v >= 1024.0 && i < 3 { v /= 1024.0; i += 1; }
    if i == 0 { format!("{n} B") } else { format!("{v:.1} {}", u[i]) }
}

fn date_txt(secs: u64) -> String {
    if secs == 0 { return String::new(); }
    let t = (secs + 11_644_473_600) * 10_000_000;
    let ft = FILETIME { lo: t as u32, hi: (t >> 32) as u32 };
    let mut lft = FILETIME { lo: 0, hi: 0 };
    let mut s = SYSTEMTIME::default();
    unsafe {
        if FileTimeToLocalFileTime(&ft, &mut lft) == 0 || FileTimeToSystemTime(&lft, &mut s) == 0 { return String::new(); }
    }
    format!("{:02}/{:02}/{} {:02}:{:02}", s.d, s.mo, s.y, s.h, s.mi)
}

fn flash() {
    let f = FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd: hwnd(), dwFlags: 2 | 0xC, uCount: 3, dwTimeout: 0 };
    unsafe { FlashWindowEx(&f); }
}

fn refresh(force: bool) {
    let inbox = list_files(&st().inbox);

    // ¿Llegó algo nuevo?
    let fresh: Vec<String> = {
        let mut k = KNOWN.lock().unwrap();
        let fresh = match &*k {
            Some(old) => inbox.iter().filter(|r| !old.contains(&r.0)).map(|r| r.0.clone()).collect(),
            None => Vec::new(),
        };
        *k = Some(inbox.iter().map(|r| r.0.clone()).collect());
        fresh
    };
    if !fresh.is_empty() {
        status(&format!("Recibido: {}", fresh.join(", ")));
        flash();
        if VIEW.load(Relaxed) == 0 {
            let n = NEW.fetch_add(fresh.len(), Relaxed) + fresh.len();
            set_text(ID_VRECV, &if n == 1 { "Recibir  (1 nuevo)".to_string() } else { format!("Recibir  ({n} nuevos)") });
        }
    }

    let rows = match src() { 0 => inbox, 1 => list_files(&st().outbox), _ => SENT.lock().unwrap().clone() };
    {
        let mut shown = SHOWN.lock().unwrap();
        if !force && *shown == rows { return; }
        *shown = rows.clone();
    }
    let lv = item(ID_LIST);
    unsafe {
        SendMessageW(lv, WM_SETREDRAW, 0, 0);
        SendMessageW(lv, LVM_DELETEALLITEMS, 0, 0);
        for (i, (name, size, modified)) in rows.iter().enumerate() {
            let mut t = w(name);
            let mut it: LVITEMW = zeroed();
            it.mask = 1;
            it.iItem = i as i32;
            it.pszText = t.as_mut_ptr();
            SendMessageW(lv, LVM_INSERTITEMW, 0, &it as *const _ as isize);
            for (sub, txt) in [(1, size_txt(*size)), (2, date_txt(*modified))] {
                let mut t = w(&txt);
                let mut s: LVITEMW = zeroed();
                s.iSubItem = sub;
                s.pszText = t.as_mut_ptr();
                SendMessageW(lv, LVM_SETITEMTEXTW, i, &s as *const _ as isize);
            }
        }
        SendMessageW(lv, WM_SETREDRAW, 1, 0);
        InvalidateRect(lv, null(), 1);
    }
}
