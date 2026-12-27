#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]
mod build;
use build::{Event, Project};
use std::{
    cell::RefCell,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
    ptr::null_mut as nil,
    sync::mpsc::{self, Receiver},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{Com::*, DataExchange::*, LibraryLoader::*, Memory::*},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

mod clock;
mod draw;
use std::collections::VecDeque;
const WM_MOUSELEAVE: u32 = 0x02a3;
const FRAME_MS: u32 = 16;
const OPEN_MS: f32 = 90.;
const CLOSE_MS: f32 = 80.;
const W: i32 = 776;
const H: i32 = 620;
type Area = [i32; 4];
fn area(id: usize) -> Area {
    match id {
        1 => [32, 70, 712, 192],
        2 => [576, 302, 168, 48],
        3 => [474, 390, 136, 36],
        4 => [206, 302, 354, 48],
        5 => [666, 14, 42, 40],
        6 => [715, 14, 42, 40],
        7 => [630, 390, 114, 36],
        8 => [727, 448, 12, 129],
        9 => [260, 345, 118, 40],
        16 => [422, 268, 138, 30],
        15 => [394, 345, 126, 40],
        10..=14 => [212, 362 + 41 * (id - 10) as i32, 342, 41],
        _ => [0; 4],
    }
}
enum Prompt {
    Flags,
    Install(String),
    Close,
}
#[derive(Default)]
struct App {
    project: Option<Project>,
    result: Option<PathBuf>,
    worker: Option<Receiver<Event>>,
    mode: usize,
    focus: usize,
    hot: usize,
    down: usize,
    hover: [f32; 17],
    press: [f32; 17],
    tick: i32,
    menu: bool,
    settings: bool,
    flags: [String; 5],
    draft: String,
    caret: usize,
    selected: bool,
    hint: String,
    options: [bool; 3],
    prompt: Option<Prompt>,
    open: f32,
    lines: VecDeque<String>,
    messages: VecDeque<String>,
    scroll: usize,
    copied: i32,
    error: bool,
    scale: f32,
    dirty: bool,
    last_frame: Option<std::time::Instant>,
    cursor: [f32; 2],
    field: [f32; 2],
}
impl App {
    fn ask(&mut self, prompt: Prompt) {
        self.prompt = Some(prompt);
        self.menu = false;
        self.focus = 9;
        self.dirty = true;
        self.hot = 0;
    }
    fn enabled(&self, id: usize) -> bool {
        if self.prompt.is_some() {
            return id == 9 || id == 15;
        }
        if self.menu {
            if self.settings {
                return (10..11 + self.project.as_ref().unwrap().options().len()).contains(&id);
            }
            return id >= 10 && id < 10 + self.project.as_ref().unwrap().modes().len();
        }
        match id {
            1 => self.worker.is_none(),
            2 | 4 | 16 => self.worker.is_none() && self.project.is_some(),
            3 => self.result.is_some(),
            5 | 6 => true,
            7 => !self.lines.is_empty(),
            8 => self.lines.len() > 6,
            _ => false,
        }
    }
    fn hit(&self, x: i32, y: i32) -> usize {
        (1..17)
            .find(|&id| {
                let [l, t, w, h] = area(id);
                self.enabled(id) && x >= l && x < l + w && y >= t && y < t + h
            })
            .unwrap_or(0)
    }
    fn reset(&mut self) {
        self.lines.clear();
        self.messages.clear();
        self.scroll = 0;
        self.error = false;
        self.result = None;
        self.copied = 0;
        self.dirty = true;
    }
    fn log(&mut self, s: &str) {
        for line in s.lines() {
            let line = line.replace('\t', "    ");
            self.messages.push_back(line.clone());
            let mut chars = line.chars();
            loop {
                let row: String = chars.by_ref().take(76).collect();
                self.lines.push_back(row);
                if self.scroll > 0 {
                    self.scroll += 1
                }
                if chars.as_str().is_empty() {
                    break;
                }
            }
        }
        while self.lines.len() > 5000 {
            self.lines.pop_front();
        }
        while self.messages.len() > 5000 {
            self.messages.pop_front();
        }
        self.scroll = self.scroll.min(self.lines.len().saturating_sub(6));
        self.dirty = true;
    }
    fn drag(&mut self, y: i32) {
        let max = self.lines.len().saturating_sub(6);
        self.scroll =
            (max as f32 * (1. - ((y - 459) as f32 / 107.).clamp(0., 1.))).round() as usize;
        self.dirty = true
    }
    fn update(&mut self, elapsed_ms: f32) {
        let response = 1. - (-elapsed_ms / 30.).exp();
        for (now, target) in self.field.iter_mut().zip(self.cursor) {
            let delta = target - *now;
            if delta.abs() > 0.15 {
                *now += delta * response;
                self.dirty = true;
            }
        }
        if self.worker.is_some() {
            self.tick = (self.tick + 6) % 600;
            self.dirty = true;
            for _ in 0..100 {
                match self.worker.as_ref().unwrap().try_recv() {
                    Ok(Event::Line(line)) => self.log(&line),
                    Err(mpsc::TryRecvError::Empty) => break,
                    done => {
                        self.worker = None;
                        self.scroll = 0;
                        match done {
                            Ok(Event::Done(Ok(p))) => {
                                self.log(&format!("Готово! {}", p.display()));
                                self.result = Some(p)
                            }
                            Ok(Event::Done(Err(e))) => {
                                self.error = true;
                                self.log(&e)
                            }
                            _ => {
                                self.error = true;
                                self.log("Сборка прервалась.")
                            }
                        }
                        break;
                    }
                }
            }
        }
        if self.copied > 0 {
            self.copied -= 1;
            if self.copied == 0 {
                self.dirty = true
            }
        }
        let target = if self.menu { 1.0 } else { 0.0 };
        if self.open != target {
            let step = elapsed_ms / if self.menu { OPEN_MS } else { CLOSE_MS };
            self.open += (target - self.open).clamp(-step, step);
            if (self.open - target).abs() < 0.001 {
                self.open = target;
            }
            self.dirty = true
        }
        for i in 1..17 {
            let hot = self.hot == i && self.enabled(i);
            for (val, on) in [
                (&mut self.hover[i], hot),
                (&mut self.press[i], self.down == i),
            ] {
                let target = if on { 1. } else { 0. };
                if *val != target {
                    *val += (target - *val) * response;
                    if (*val - target).abs() < 0.015 {
                        *val = target
                    }
                    self.dirty = true
                }
            }
        }
    }
}
thread_local! {static APP:RefCell<App>=RefCell::default();static CANVAS:RefCell<Option<draw::Canvas>>=const{RefCell::new(None)};}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn select(_: HWND, path: PathBuf) {
    APP.with_borrow_mut(|a| {
        if a.worker.is_some() || a.prompt.is_some() {
            return;
        }
        a.reset();
        a.menu = false;
        a.open = 0.;
        a.mode = 0;
        a.settings = false;
        a.options = [false; 3];
        a.flags = Default::default();
        a.focus = 0;
        a.project = None;
        match Project::detect(&path) {
            Ok(p) => {
                a.log(&format!("{}  /  {}", p.label(), p.path().display()));
                a.project = Some(p);
            }
            Err(e) => {
                a.log(&e);
                a.error = true
            }
        }
    })
}
unsafe fn copy_log(h: HWND) {
    let msg =
        APP.with_borrow(|a| wide(&a.messages.iter().cloned().collect::<Vec<_>>().join("\r\n")));
    if OpenClipboard(h) == 0 {
        return;
    }
    let mem = GlobalAlloc(GMEM_MOVEABLE, msg.len() * 2);
    if !mem.is_null() {
        let p = GlobalLock(mem);
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(msg.as_ptr(), p.cast(), msg.len());
            GlobalUnlock(mem);
            EmptyClipboard();
            if !SetClipboardData(13, mem).is_null() {
                APP.with_borrow_mut(|a| a.copied = 75)
            } else {
                GlobalFree(mem);
            }
        } else {
            GlobalFree(mem);
        }
    }
    CloseClipboard();
}
unsafe fn action(hwnd: HWND, id: usize) {
    if !APP.with_borrow(|a| a.enabled(id)) {
        return;
    }
    APP.with_borrow_mut(|a| {
        a.press[id] = 1.;
        a.dirty = true
    });
    match id {
        1 => {
            let title = wide("Выбери папку с Cargo.toml, main.rs или файлами Python");
            let info = BROWSEINFOW {
                hwndOwner: hwnd,
                lpszTitle: title.as_ptr(),
                ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX,
                ..Default::default()
            };
            let pidl = SHBrowseForFolderW(&info);
            if !pidl.is_null() {
                let mut buf = [0u16; 260];
                if SHGetPathFromIDListW(pidl, buf.as_mut_ptr()) != 0 {
                    select(
                        hwnd,
                        String::from_utf16_lossy(&buf).trim_end_matches('\0').into(),
                    )
                }
                CoTaskMemFree(pidl.cast());
            }
        }
        9 => APP.with_borrow_mut(|a| {
            a.prompt = None;
            a.focus = 0;
        }),
        2 | 15 => {
            let prompt = APP.with_borrow_mut(|a| a.prompt.take());
            if matches!(prompt, Some(Prompt::Flags)) {
                APP.with_borrow_mut(|a| {
                    if let Err(e) = build::arguments(&a.draft) {
                        a.hint = e;
                        a.prompt = Some(Prompt::Flags);
                        return;
                    }
                    a.flags[a.mode] = a.draft.trim().to_owned();
                    a.focus = 16;
                    a.hot = 0;
                });
                return;
            }
            if matches!(prompt, Some(Prompt::Close)) {
                DestroyWindow(hwnd);
                return;
            }
            let Some(project) = APP.with_borrow(|a| a.project.clone()) else {
                return;
            };
            let flags = APP.with_borrow(|a| a.flags[a.mode].clone());
            let options = APP.with_borrow(|a| a.options);
            let mode = APP.with_borrow(|a| project.modes()[a.mode]);
            let install = matches!(prompt, Some(Prompt::Install(_)));
            if !install && let Project::Python(file) = &project {
                let py = build::python(file.parent().unwrap());
                match Command::new(&py)
                    .args(["-I", "-c", &format!("import {}", mode.module())])
                    .creation_flags(0x08000000)
                    .output()
                {
                    Ok(o) if o.status.success() => {}
                    Ok(_) => {
                        APP.with_borrow_mut(|a| {
                            a.log(&format!("Окружение Python — {}", py.display()));
                            a.ask(Prompt::Install(mode.packages().join(", ")));
                        });
                        return;
                    }
                    Err(_) => {
                        APP.with_borrow_mut(|a| {
                            a.error = true;
                            a.log("Не найден Python. Установи Python 3.11 x64 и добавь его в PATH.")
                        });
                        return;
                    }
                }
            }
            let (tx, rx) = mpsc::channel();
            APP.with_borrow_mut(|a| {
                a.worker = Some(rx);
                a.error = false;
                a.result = None;
                a.reset();
                a.log("Начинаю сборку…");
            });
            std::thread::spawn(move || {
                let r = build::build(project, mode, &tx, install, options, &flags);
                let _ = tx.send(Event::Done(r));
            });
        }
        3 => {
            if let Some(exe) = APP.with_borrow(|a| a.result.clone()) {
                let _ = Command::new("explorer.exe")
                    .arg("/select,")
                    .arg(exe)
                    .spawn();
            }
        }

        4 | 16 => APP.with_borrow_mut(|a| {
            a.menu = true;
            a.settings = id == 16;
            a.focus = if a.settings { 10 } else { 10 + a.mode };
            a.hot = 0
        }),
        5 => {
            ShowWindow(hwnd, SW_MINIMIZE);
        }
        6 => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        7 => copy_log(hwnd),
        10..=14 => APP.with_borrow_mut(|a| {
            if a.settings {
                if id - 10 == a.project.as_ref().unwrap().options().len() {
                    a.draft = a.flags[a.mode].clone();
                    a.caret = a.draft.len();
                    a.selected = false;
                    a.hint.clear();
                    a.ask(Prompt::Flags);
                    a.focus = 15;
                    return;
                }
                a.options[id - 10] = !a.options[id - 10];
                return;
            }
            a.menu = false;
            a.focus = if a.focus == 0 { 0 } else { 4 };
            a.hot = 0;
            if a.mode != id - 10 {
                a.mode = id - 10;
                a.reset();
                a.log(a.project.as_ref().unwrap().modes()[a.mode].title());
            }
        }),
        _ => {}
    }
}
// Keep the Win32 backing bitmap for the lifetime of the window.
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    original: HGDIOBJ,
    data: *mut u8,
    size: SIZE,
}
impl Surface {
    unsafe fn new(width: i32, height: i32) -> Self {
        let dc = CreateCompatibleDC(nil());
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut data = nil();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut data, nil(), 0);
        assert!(!data.is_null() && !dc.is_null());
        let original = SelectObject(dc, bitmap);
        Self {
            dc,
            bitmap,
            original,
            data: data.cast(),
            size: SIZE {
                cx: width,
                cy: height,
            },
        }
    }
    unsafe fn present(&self, h: HWND) {
        CANVAS.with_borrow_mut(|slot| {
            let canvas = slot.as_mut().unwrap();
            APP.with_borrow(|a| canvas.render(a));
            let bytes = canvas.pix.data();
            assert_eq!(
                bytes.len(),
                self.size.cx as usize * self.size.cy as usize * 4
            );
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.data, bytes.len());
        });
        let blend = BLENDFUNCTION {
            BlendOp: 0,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: 1,
        };
        let ok = UpdateLayeredWindow(
            h,
            nil(),
            nil(),
            &self.size,
            self.dc,
            &POINT::default(),
            0,
            &blend,
            ULW_ALPHA,
        );
        debug_assert_ne!(ok, 0);
        #[cfg(test)]
        assert_ne!(ok, 0);
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.original);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
impl App {
    fn insert_flags(&mut self, text: &str) {
        if self.selected {
            self.draft.clear();
            self.caret = 0;
            self.selected = false;
        }
        let text = text.replace(['\n', '\r', '\t'], " ");
        self.draft.insert_str(self.caret, &text);
        self.caret += text.len();
        self.hint.clear();
        self.dirty = true;
    }
}
unsafe fn paste_flags(h: HWND) -> String {
    if OpenClipboard(h) == 0 {
        return String::new();
    }
    let mut result = String::new();
    let mem = GetClipboardData(13);
    if !mem.is_null() {
        let ptr = GlobalLock(mem);
        if !ptr.is_null() {
            let chars = std::slice::from_raw_parts(ptr.cast::<u16>(), GlobalSize(mem) / 2);
            let end = chars.iter().position(|&x| x == 0).unwrap_or(chars.len());
            result = String::from_utf16_lossy(&chars[..end]);
            GlobalUnlock(mem);
        }
    }
    CloseClipboard();
    result
}
unsafe fn key(h: HWND, k: usize) {
    let ctrl = GetKeyState(17) < 0;
    if APP.with_borrow(|a| matches!(a.prompt, Some(Prompt::Flags))) && !matches!(k, 9 | 13 | 27) {
        let paste = if ctrl && k == 86 {
            paste_flags(h)
        } else {
            String::new()
        };
        APP.with_borrow_mut(|a| {
            a.dirty = true;
            let left = a.draft[..a.caret]
                .char_indices()
                .next_back()
                .map_or(0, |(i, _)| i);
            let right = a.caret + a.draft[a.caret..].chars().next().map_or(0, char::len_utf8);
            match k {
                65 if ctrl => {
                    a.selected = true;
                    return;
                }
                86 if ctrl && !paste.is_empty() => a.insert_flags(&paste),
                8 | 46 if a.selected => a.insert_flags(""),
                8 => {
                    a.draft.drain(left..a.caret);
                    a.caret = left;
                }
                46 => {
                    a.draft.drain(a.caret..right);
                }
                37 => a.caret = left,
                39 => a.caret = right,
                36 => a.caret = 0,
                35 => a.caret = a.draft.len(),
                _ => return,
            }
            a.selected = false;
        });
        return;
    }
    let shift = GetKeyState(16) < 0;
    let id = APP.with_borrow_mut(|a| {
        a.dirty = true;
        match k {
            27 => {
                a.prompt = None;
                a.menu = false;
                a.focus = 0;
            }
            9 | 38 | 40 => {
                let list: Vec<_> = [1, 4, 2, 16, 3, 7, 5, 6, 10, 11, 12, 13, 14, 9, 15]
                    .into_iter()
                    .filter(|&i| a.enabled(i))
                    .collect();
                let n = list.len();
                let prev = k == 38 || (k == 9 && shift);
                let i = list
                    .iter()
                    .position(|&id| id == a.focus)
                    .map(|i| if prev { (i + n - 1) % n } else { (i + 1) % n })
                    .unwrap_or(if prev { n - 1 } else { 0 });
                a.focus = list[i];
            }
            13 | 32 => {
                return if a.enabled(a.focus) {
                    a.focus
                } else if a.project.is_some() {
                    2
                } else {
                    1
                };
            }
            67 if ctrl => return 7,
            79 if ctrl => return 1,
            33 => a.scroll = (a.scroll + 6).min(a.lines.len().saturating_sub(6)),
            34 => a.scroll = a.scroll.saturating_sub(6),
            _ => {}
        }
        0
    });
    action(h, id)
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_SIZE => APP.with_borrow_mut(|a| a.dirty = true),
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
            let (x, y, id) = APP.with_borrow(|a| {
                let x = (l as i16 as f32 / a.scale) as i32;
                let y = ((l >> 16) as i16 as f32 / a.scale) as i32;
                (x, y, a.hit(x, y))
            });
            if msg == WM_MOUSEMOVE {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
                APP.with_borrow_mut(|a| {
                    if id != 1 || a.hover[1] < 0.01 {
                        a.field = [x as f32, y as f32];
                    }
                    a.cursor = [x as f32, y as f32];
                    a.hot = id;
                    if a.down == 8 {
                        a.drag(y)
                    }
                });
                SetCursor(LoadCursorW(
                    nil(),
                    if id > 0 { IDC_HAND } else { IDC_ARROW },
                ));
            } else if msg == WM_LBUTTONDOWN {
                if APP.with_borrow(|a| a.menu) && id == 0 {
                    APP.with_borrow_mut(|a| {
                        a.menu = false;
                        a.focus = 0;
                        a.dirty = true
                    });
                } else if y < 66 && id == 0 {
                    SendMessageW(
                        h,
                        WM_NCLBUTTONDOWN,
                        HTCAPTION as usize,
                        GetMessagePos() as isize,
                    );
                } else {
                    SetCapture(h);
                    APP.with_borrow_mut(|a| {
                        a.down = id;
                        if a.prompt.is_none() {
                            a.focus = 0;
                        }
                        a.dirty = true;
                        if id == 8 {
                            a.drag(y)
                        }
                    });
                }
            } else {
                let down = APP.with_borrow_mut(|a| std::mem::take(&mut a.down));
                ReleaseCapture();
                if down == id && id != 0 {
                    action(h, id)
                }
            }
        }
        WM_MOUSELEAVE => APP.with_borrow_mut(|a| a.hot = 0),
        WM_CAPTURECHANGED => APP.with_borrow_mut(|a| a.down = 0),
        WM_KILLFOCUS => APP.with_borrow_mut(|a| {
            a.menu = false;
            a.dirty = true;
            a.focus = 0
        }),
        WM_MOUSEWHEEL => APP.with_borrow_mut(|a| {
            if !a.menu {
                a.scroll = a
                    .scroll
                    .saturating_add_signed(((w >> 16) as i16 as isize).signum() * 3)
                    .min(a.lines.len().saturating_sub(6));
                a.dirty = true
            }
        }),
        WM_CHAR => APP.with_borrow_mut(|a| {
            if matches!(a.prompt, Some(Prompt::Flags))
                && let Some(ch) = char::from_u32(w as u32)
                && !ch.is_control()
            {
                a.insert_flags(&ch.to_string());
            }
        }),
        WM_KEYDOWN => key(h, w),
        WM_DROPFILES => {
            let drop = w as HDROP;
            let len = DragQueryFileW(drop, 0, nil(), 0);
            let mut path = vec![0; len as usize + 1];
            DragQueryFileW(drop, 0, path.as_mut_ptr(), len + 1);
            DragFinish(drop);
            select(h, String::from_utf16_lossy(&path[..len as usize]).into());
        }
        WM_CLOSE if APP.with_borrow(|a| a.worker.is_some()) => {
            APP.with_borrow_mut(|a| a.ask(Prompt::Close));
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}
fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        CoInitializeEx(nil(), COINIT_APARTMENTTHREADED as u32);
        let mut screen = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut screen as *mut RECT).cast(), 0);
        let sw = screen.right - screen.left;
        let sh = screen.bottom - screen.top;
        let scale = (GetDpiForSystem() as f32 / 96.)
            .min((sw - 12) as f32 / W as f32)
            .min((sh - 12) as f32 / H as f32)
            .max(0.5);
        APP.with_borrow_mut(|a| a.scale = scale);
        CANVAS.with_borrow_mut(|c| *c = Some(draw::Canvas::new(scale)));
        let instance = GetModuleHandleW(nil());
        let name = wide("vedro build");
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            hCursor: LoadCursorW(nil(), IDC_ARROW),
            hIcon: LoadIconW(instance, 1 as _),
            ..Default::default()
        };
        RegisterClassW(&class);
        let (width, height) = (
            (W as f32 * scale).round() as i32,
            (H as f32 * scale).round() as i32,
        );
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_APPWINDOW,
            name.as_ptr(),
            name.as_ptr(),
            WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
            screen.left + (sw - width) / 2,
            screen.top + (sh - height) / 2,
            width,
            height,
            nil(),
            nil(),
            instance,
            nil(),
        );
        assert!(!h.is_null());
        DragAcceptFiles(h, 1);
        if let Some(arg) = std::env::args_os().nth(1) {
            select(h, std::path::absolute(arg).unwrap_or_default());
        }
        let surface = Surface::new(width, height);
        surface.present(h);
        if cfg!(test) {
            select(h, std::env::current_dir().unwrap().join("demo/hello-rust"));
            key(h, 9);
            key(h, 9);
            key(h, 13);
            assert!(APP.with_borrow(|a| a.menu));
            key(h, 40);
            key(h, 13);
            assert_eq!(APP.with_borrow(|a| a.mode), 1);
            key(h, 9);
            key(h, 13);
        } else {
            ShowWindow(h, SW_SHOW);
        }
        let mut msg = MSG::default();
        let mut clock = clock::FrameClock::new();
        'running: loop {
            for _ in 0..64 {
                if PeekMessageW(&mut msg, nil(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                if msg.message == WM_QUIT {
                    break 'running;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if !clock.wait(true) {
                continue;
            }
            let (redraw, idle) = APP.with_borrow_mut(|a| {
                let now = std::time::Instant::now();
                let dt = a.last_frame.replace(now).map_or(FRAME_MS as f32, |last| {
                    now.duration_since(last).as_secs_f32() * 1000.
                });
                a.update(dt);
                let redraw = std::mem::take(&mut a.dirty);
                let idle = !redraw && a.worker.is_none() && a.copied == 0;
                if idle {
                    a.last_frame = None;
                }
                (redraw, idle)
            });
            if redraw && IsIconic(h) == 0 {
                surface.present(h)
            }
            if cfg!(test) && APP.with_borrow(|a| a.worker.is_none()) {
                DestroyWindow(h);
                break;
            }
            if idle {
                MsgWaitForMultipleObjectsEx(0, nil(), u32::MAX, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
        CoUninitialize();
    }
}
#[test]
fn window_builds_demo() {
    main();
    APP.with_borrow(|a| {
        assert!(
            a.result
                .as_ref()
                .is_some_and(|p| p.ends_with("hello-builder.exe"))
        )
    });
}
#[test]
fn preview() {
    let mut c = draw::Canvas::new(1.0);
    let mut a = App::default();
    c.render(&a);
    c.pix.save_png("target/preview.png").unwrap();
    a.project = Some(Project::Python(
        "C:\\Projects\\counter-python\\main.py".into(),
    ));
    a.field = [594., 175.];
    a.hover[1] = 1.;
    a.menu = true;
    a.open = 1.;
    a.hover[12] = 1.;
    a.log("Python  /  C:\\Projects\\counter-python\\main.py");
    c.render(&a);
    c.pix.save_png("target/menu.png").unwrap();
    a.ask(Prompt::Flags);
    a.open = 0.;
    a.insert_flags("--jobs=2 --lto=no");
    c.render(&a);
    c.pix.save_png("target/flags.png").unwrap();
    a.ask(Prompt::Install("nuitka, ordered-set, zstandard".into()));
    c.render(&a);
    c.pix.save_png("target/dialog.png").unwrap();
    assert_eq!(a.hit(420, 360), 15);
    assert!(!a.enabled(2));
}

#[test]
fn menu_closes_smoothly_and_can_reverse() {
    let mut a = App {
        project: Some(Project::Rust("demo/hello-rust".into())),
        open: 1.,
        ..Default::default()
    };
    let mut canvas = draw::Canvas::new(1.);
    a.update(40.);
    assert!((a.open - 0.5).abs() < 0.01);
    canvas.render(&a);
    canvas.pix.save_png("target/closing.png").unwrap();
    a.menu = true;
    a.update(16.);
    assert!(a.open > 0.5 && a.open < 1.);
    a.menu = false;
    for _ in 0..10 {
        a.update(16.);
    }
    assert_eq!(a.open, 0.);
}

#[test]
fn menu_timing_with_missed_frames() {
    let mut a = App {
        menu: true,
        ..Default::default()
    };
    for ms in [15., 42., 33.] {
        a.update(ms);
    }
    assert_eq!(a.open, 1.);
    a.menu = false;
    for ms in [16., 32., 32.] {
        a.update(ms);
    }
    assert_eq!(a.open, 0.);
}

#[test]
#[ignore = "Local frame timing benchmark"]
fn frame_timings() {
    use std::time::Instant;
    unsafe {
        let h = CreateWindowExW(
            WS_EX_LAYERED,
            wide("STATIC").as_ptr(),
            nil(),
            WS_POPUP,
            0,
            0,
            W,
            H,
            nil(),
            nil(),
            nil(),
            nil(),
        );
        assert!(!h.is_null());
        CANVAS.with_borrow_mut(|c| *c = Some(draw::Canvas::new(1.)));
        APP.with_borrow_mut(|a| {
            a.project = Some(Project::Python("test/main.py".into()));
            a.hover[1] = 1.;
        });
        let mut intervals = vec![];
        let mut times = vec![];
        let mut prev = Instant::now();
        let surface = Surface::new(W, H);
        let mut clock = clock::FrameClock::new();
        for i in 0..130 {
            clock.wait(false);
            let start = Instant::now();
            APP.with_borrow_mut(|a| {
                a.field = [340. + 220. * (i as f32 * 0.13).sin(), 160.];
                a.open = if i % 24 < 12 {
                    (i % 12) as f32 / 12.
                } else {
                    0.
                };
            });
            surface.present(h);
            if i >= 10 {
                intervals.push(start.duration_since(prev).as_secs_f64() * 1000.);
                times.push(start.elapsed().as_secs_f64() * 1000.);
            }
            prev = start;
        }

        DestroyWindow(h);
        for (name, mut data) in [("interval", intervals), ("render", times)] {
            data.sort_by(f64::total_cmp);
            println!(
                "{name} ms median {:.2} p95 {:.2} max {:.2}",
                data[60], data[113], data[119]
            );
        }
    }
}

#[test]
fn settings_keep_mode_and_toggle_independently() {
    APP.with_borrow_mut(|a| {
        *a = App::default();
        a.project = Some(Project::Python("demo/hello-python/main.py".into()));
        a.mode = 3;
    });
    unsafe {
        action(nil(), 16);
        action(nil(), 10);
        action(nil(), 11);
        action(nil(), 10);
    }
    APP.with_borrow_mut(|a| {
        assert_eq!(a.options, [false, true, false]);
        assert_eq!(a.mode, 3);
        assert!(a.enabled(12));
        assert!(!a.enabled(13));
        *a = App::default();
    });
}
