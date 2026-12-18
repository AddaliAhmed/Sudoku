#![cfg_attr(not(test), windows_subsystem = "windows")]

mod win32;

use std::env;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr;

use win32::*;

const APP_NAME: &str = "Sudoku";
const APP_VERSION: &str = "1.0.0";
const APP_PUBLISHER: &str = "Rust Sudoku";
const APP_EXE_NAME: &str = "sudoku.exe";
const UNINSTALL_EXE_NAME: &str = "uninstall.exe";
const UNINSTALL_REG_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Sudoku";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static GAME_EXE_BYTES: &[u8] = include_bytes!("../../target/release/sudoku.exe");

// Palette matching the Sudoku app
const COL_BG: COLORREF = rgb(243, 245, 249);
const COL_SURFACE: COLORREF = rgb(255, 255, 255);
const COL_BORDER: COLORREF = rgb(214, 222, 234);
const COL_TEXT_DARK: COLORREF = rgb(30, 41, 59);
const COL_TEXT_MUTED: COLORREF = rgb(100, 116, 139);
const COL_ACCENT: COLORREF = rgb(37, 99, 235);
const COL_ACCENT_HOVER: COLORREF = rgb(29, 78, 216);
const COL_ACCENT_SOFT: COLORREF = rgb(239, 246, 255);
const COL_SUCCESS: COLORREF = rgb(5, 150, 105);
const COL_SUCCESS_HOVER: COLORREF = rgb(4, 120, 87);
const COL_DANGER: COLORREF = rgb(220, 38, 38);
const COL_DANGER_HOVER: COLORREF = rgb(185, 28, 28);
const COL_TRACK: COLORREF = rgb(226, 232, 240);

const TIMER_STEP: usize = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Install,
    Uninstall,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Ready,
    Working(u8),
    Done,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    CheckDesktop,
    CheckStartMenu,
    CheckLaunch,
    PrimaryBtn,
    CancelBtn,
}

struct Fonts {
    title: HFONT,
    subtitle: HFONT,
    label: HFONT,
    body: HFONT,
    small: HFONT,
    btn: HFONT,
}

impl Fonts {
    fn new(scale: f32) -> Self {
        let px = |v: f32| (v * scale).round().max(8.0) as i32;
        Self {
            title: create_ui_font("Segoe UI", px(22.0), FW_BOLD),
            subtitle: create_ui_font("Segoe UI", px(12.0), FW_NORMAL),
            label: create_ui_font("Segoe UI", px(11.0), FW_BOLD),
            body: create_ui_font("Segoe UI", px(13.0), FW_MEDIUM),
            small: create_ui_font("Segoe UI", px(12.0), FW_NORMAL),
            btn: create_ui_font("Segoe UI", px(13.0), FW_SEMIBOLD),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.title);
            DeleteObject(self.subtitle);
            DeleteObject(self.label);
            DeleteObject(self.body);
            DeleteObject(self.small);
            DeleteObject(self.btn);
        }
    }
}

struct Layout {
    scale: f32,
    w: i32,
    h: i32,
    header_rect: RECT,
    icon_pos: (i32, i32, i32),
    path_card: RECT,
    chk_desktop: RECT,
    chk_startmenu: RECT,
    chk_launch: RECT,
    progress_rect: RECT,
    footer_rect: RECT,
    btn_cancel: RECT,
    btn_primary: RECT,
}

impl Layout {
    fn new(scale: f32, mode: Mode) -> Self {
        let s = |v: i32| (v as f32 * scale).round() as i32;
        let r = |x: i32, y: i32, w: i32, h: i32| RECT::new(s(x), s(y), s(x + w), s(y + h));

        let (lw, lh) = match mode {
            Mode::Install => (520, 396),
            Mode::Uninstall => (460, 256),
        };
        let footer_y = lh - 68;
        Self {
            scale,
            w: s(lw),
            h: s(lh),
            header_rect: r(0, 0, lw, 92),
            icon_pos: (s(24), s(20), s(52)),
            path_card: r(24, 108, lw - 48, 66),
            chk_desktop: r(24, 190, lw - 48, 30),
            chk_startmenu: r(24, 224, lw - 48, 30),
            chk_launch: r(24, 258, lw - 48, 30),
            progress_rect: r(24, footer_y - 26, lw - 48, 8),
            footer_rect: r(0, footer_y, lw, 68),
            btn_cancel: r(lw - 236, footer_y + 15, 98, 38),
            btn_primary: r(lw - 126, footer_y + 15, 102, 38),
        }
    }

    fn s(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }

    fn hit_test(&self, x: i32, y: i32, mode: Mode, phase: Phase) -> Option<Hit> {
        if phase == Phase::Ready && mode == Mode::Install {
            if self.chk_desktop.contains(x, y) {
                return Some(Hit::CheckDesktop);
            }
            if self.chk_startmenu.contains(x, y) {
                return Some(Hit::CheckStartMenu);
            }
            if self.chk_launch.contains(x, y) {
                return Some(Hit::CheckLaunch);
            }
        }
        if !matches!(phase, Phase::Working(_)) && self.btn_primary.contains(x, y) {
            return Some(Hit::PrimaryBtn);
        }
        if phase == Phase::Ready && self.btn_cancel.contains(x, y) {
            return Some(Hit::CancelBtn);
        }
        None
    }
}

struct App {
    hwnd: HWND,
    mode: Mode,
    phase: Phase,
    layout: Layout,
    fonts: Fonts,
    app_icon: HICON,
    cursor_arrow: HCURSOR,
    cursor_hand: HCURSOR,
    hovered: Option<Hit>,
    tracking_mouse: bool,
    install_dir: PathBuf,
    create_desktop: bool,
    create_startmenu: bool,
    launch_after: bool,
    status_text: String,
    progress: f32,
}

impl App {
    fn new(hwnd: HWND, scale: f32, mode: Mode, app_icon: HICON, install_dir: PathBuf) -> Self {
        let status_text = match mode {
            Mode::Install => format!(
                "Package size: {:.2} MB  ·  No administrator rights required",
                GAME_EXE_BYTES.len() as f32 / (1024.0 * 1024.0)
            ),
            Mode::Uninstall => "Removes Sudoku, its shortcuts, and Windows uninstall entry.".to_string(),
        };
        Self {
            hwnd,
            mode,
            phase: Phase::Ready,
            layout: Layout::new(scale, mode),
            fonts: Fonts::new(scale),
            app_icon,
            cursor_arrow: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW as *const u16) },
            cursor_hand: unsafe { LoadCursorW(ptr::null_mut(), IDC_HAND as *const u16) },
            hovered: None,
            tracking_mouse: false,
            install_dir,
            create_desktop: true,
            create_startmenu: true,
            launch_after: true,
            status_text,
            progress: 0.0,
        }
    }

    fn repaint(&self) {
        unsafe {
            InvalidateRect(self.hwnd, ptr::null(), 0);
        }
    }

    fn begin_action(&mut self) {
        self.phase = Phase::Working(0);
        self.progress = 0.08;
        self.status_text = match self.mode {
            Mode::Install => "Preparing installation folder...".to_string(),
            Mode::Uninstall => "Removing shortcuts...".to_string(),
        };
        unsafe {
            SetTimer(self.hwnd, TIMER_STEP, 90, ptr::null());
        }
        self.repaint();
    }

    fn step_action(&mut self) {
        let Phase::Working(step) = self.phase else {
            return;
        };

        let result = match self.mode {
            Mode::Install => self.step_install(step),
            Mode::Uninstall => self.step_uninstall(step),
        };

        if let Err(err) = result {
            unsafe {
                KillTimer(self.hwnd, TIMER_STEP);
            }
            self.phase = Phase::Failed;
            self.status_text = err;
            self.repaint();
        }
    }

    fn step_install(&mut self, step: u8) -> Result<(), String> {
        match step {
            0 => {
                fs::create_dir_all(&self.install_dir)
                    .map_err(|e| format!("Could not create folder: {e}"))?;
                self.phase = Phase::Working(1);
                self.progress = 0.30;
                self.status_text = "Copying Sudoku game files...".to_string();
            }
            1 => {
                let exe_path = self.install_dir.join(APP_EXE_NAME);
                fs::write(&exe_path, GAME_EXE_BYTES).map_err(|e| {
                    format!("Could not write sudoku.exe (close it if running): {e}")
                })?;
                if let Ok(self_exe) = env::current_exe() {
                    let uninst_path = self.install_dir.join(UNINSTALL_EXE_NAME);
                    let _ = fs::copy(self_exe, uninst_path);
                }
                self.phase = Phase::Working(2);
                self.progress = 0.62;
                self.status_text = "Creating shortcuts...".to_string();
            }
            2 => {
                let exe_path = self.install_dir.join(APP_EXE_NAME);
                if self.create_desktop {
                    if let Some(desktop) = shell_folder_path(CSIDL_DESKTOPDIRECTORY) {
                        let lnk = PathBuf::from(desktop).join("Sudoku.lnk");
                        create_shortcut(&lnk, &exe_path, &self.install_dir, "Play Sudoku")?;
                    }
                }
                if self.create_startmenu {
                    if let Some(programs) = shell_folder_path(CSIDL_PROGRAMS) {
                        let lnk = PathBuf::from(programs).join("Sudoku.lnk");
                        create_shortcut(&lnk, &exe_path, &self.install_dir, "Play Sudoku")?;
                    }
                }
                self.phase = Phase::Working(3);
                self.progress = 0.85;
                self.status_text = "Registering with Windows Settings...".to_string();
            }
            _ => {
                register_uninstall_entry(&self.install_dir)?;
                unsafe {
                    KillTimer(self.hwnd, TIMER_STEP);
                }
                self.phase = Phase::Done;
                self.progress = 1.0;
                self.status_text = "Sudoku has been installed successfully!".to_string();
            }
        }
        self.repaint();
        Ok(())
    }

    fn step_uninstall(&mut self, step: u8) -> Result<(), String> {
        match step {
            0 => {
                remove_shortcuts();
                self.phase = Phase::Working(1);
                self.progress = 0.45;
                self.status_text = "Removing Windows registration...".to_string();
            }
            1 => {
                unregister_uninstall_entry();
                self.phase = Phase::Working(2);
                self.progress = 0.80;
                self.status_text = "Deleting installed files...".to_string();
            }
            _ => {
                let exe_path = self.install_dir.join(APP_EXE_NAME);
                if exe_path.exists() {
                    fs::remove_file(&exe_path).map_err(|e| {
                        format!("Could not remove sudoku.exe (close it if running): {e}")
                    })?;
                }
                schedule_self_cleanup(&self.install_dir);
                unsafe {
                    KillTimer(self.hwnd, TIMER_STEP);
                }
                self.phase = Phase::Done;
                self.progress = 1.0;
                self.status_text = "Sudoku has been uninstalled from your PC.".to_string();
            }
        }
        self.repaint();
        Ok(())
    }

    fn handle_click(&mut self, x: i32, y: i32) {
        let Some(hit) = self.layout.hit_test(x, y, self.mode, self.phase) else {
            return;
        };
        match hit {
            Hit::CheckDesktop => {
                self.create_desktop = !self.create_desktop;
                self.repaint();
            }
            Hit::CheckStartMenu => {
                self.create_startmenu = !self.create_startmenu;
                self.repaint();
            }
            Hit::CheckLaunch => {
                self.launch_after = !self.launch_after;
                self.repaint();
            }
            Hit::CancelBtn => unsafe {
                DestroyWindow(self.hwnd);
            },
            Hit::PrimaryBtn => match self.phase {
                Phase::Ready => self.begin_action(),
                Phase::Done => {
                    if self.mode == Mode::Install && self.launch_after {
                        let exe_path = self.install_dir.join(APP_EXE_NAME);
                        let _ = Command::new(exe_path)
                            .current_dir(&self.install_dir)
                            .spawn();
                    }
                    unsafe {
                        DestroyWindow(self.hwnd);
                    }
                }
                Phase::Failed => unsafe {
                    DestroyWindow(self.hwnd);
                },
                Phase::Working(_) => {}
            },
        }
    }

    fn paint(&self, hdc: HDC) {
        let l = &self.layout;
        fill_solid_rect(hdc, RECT::new(0, 0, l.w, l.h), COL_BG);

        // White top header with icon + title
        fill_solid_rect(hdc, l.header_rect, COL_SURFACE);
        draw_line(
            hdc,
            0,
            l.header_rect.bottom - 1,
            l.w,
            l.header_rect.bottom - 1,
            COL_BORDER,
            1,
        );

        unsafe {
            if !self.app_icon.is_null() {
                DrawIconEx(
                    hdc,
                    l.icon_pos.0,
                    l.icon_pos.1,
                    self.app_icon,
                    l.icon_pos.2,
                    l.icon_pos.2,
                    0,
                    ptr::null_mut(),
                    DI_NORMAL,
                );
            }
        }

        let title = match self.mode {
            Mode::Install => "Install Sudoku",
            Mode::Uninstall => "Uninstall Sudoku",
        };
        let subtitle = match self.mode {
            Mode::Install => format!("Version {APP_VERSION}  ·  Classic Desktop Puzzle Game"),
            Mode::Uninstall => format!("Version {APP_VERSION}  ·  Installed in your user folder"),
        };
        draw_text_rect(
            hdc,
            title,
            RECT::new(l.s(92), l.s(20), l.w - l.s(24), l.s(54)),
            self.fonts.title,
            COL_TEXT_DARK,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_rect(
            hdc,
            &subtitle,
            RECT::new(l.s(92), l.s(50), l.w - l.s(24), l.s(74)),
            self.fonts.subtitle,
            COL_TEXT_MUTED,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        // Body content
        match self.mode {
            Mode::Install => self.paint_install_body(hdc),
            Mode::Uninstall => self.paint_uninstall_body(hdc),
        }

        // Progress bar (visible while working or done)
        if matches!(self.phase, Phase::Working(_) | Phase::Done) {
            draw_rounded_rect(hdc, l.progress_rect, l.s(4), COL_TRACK, None);
            let fill_w = ((l.progress_rect.width() as f32) * self.progress.clamp(0.0, 1.0)).round() as i32;
            if fill_w > 0 {
                let bar = RECT::new(
                    l.progress_rect.left,
                    l.progress_rect.top,
                    l.progress_rect.left + fill_w.max(l.s(8)).min(l.progress_rect.width()),
                    l.progress_rect.bottom,
                );
                let col = if self.phase == Phase::Done {
                    COL_SUCCESS
                } else {
                    COL_ACCENT
                };
                draw_rounded_rect(hdc, bar, l.s(4), col, None);
            }
        }

        // Status text above progress bar
        let status_y = if matches!(self.phase, Phase::Working(_) | Phase::Done) {
            l.progress_rect.top - l.s(26)
        } else {
            l.footer_rect.top - l.s(30)
        };
        let status_col = match self.phase {
            Phase::Done => COL_SUCCESS,
            Phase::Failed => COL_DANGER,
            _ => COL_TEXT_MUTED,
        };
        draw_text_rect(
            hdc,
            &self.status_text,
            RECT::new(l.s(24), status_y, l.w - l.s(24), status_y + l.s(22)),
            self.fonts.small,
            status_col,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        // Footer bar
        fill_solid_rect(hdc, l.footer_rect, COL_SURFACE);
        draw_line(hdc, 0, l.footer_rect.top, l.w, l.footer_rect.top, COL_BORDER, 1);

        if self.phase == Phase::Ready {
            let hover = self.hovered == Some(Hit::CancelBtn);
            draw_rounded_rect(
                hdc,
                l.btn_cancel,
                l.s(8),
                if hover { COL_ACCENT_SOFT } else { COL_SURFACE },
                Some((if hover { COL_ACCENT } else { COL_BORDER }, 1)),
            );
            draw_text_rect(
                hdc,
                "Cancel",
                l.btn_cancel,
                self.fonts.btn,
                COL_TEXT_DARK,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }

        let (btn_label, bg, hover_bg) = match (self.mode, self.phase) {
            (Mode::Install, Phase::Ready) => ("Install", COL_ACCENT, COL_ACCENT_HOVER),
            (Mode::Uninstall, Phase::Ready) => ("Uninstall", COL_DANGER, COL_DANGER_HOVER),
            (_, Phase::Working(_)) => ("Working...", rgb(148, 163, 184), rgb(148, 163, 184)),
            (_, Phase::Done) => ("Finish", COL_SUCCESS, COL_SUCCESS_HOVER),
            (_, Phase::Failed) => ("Close", COL_TEXT_DARK, COL_TEXT_DARK),
        };
        let p_hover = self.hovered == Some(Hit::PrimaryBtn) && !matches!(self.phase, Phase::Working(_));
        draw_rounded_rect(
            hdc,
            l.btn_primary,
            l.s(8),
            if p_hover { hover_bg } else { bg },
            None,
        );
        draw_text_rect(
            hdc,
            btn_label,
            l.btn_primary,
            self.fonts.btn,
            COL_SURFACE,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }

    fn paint_install_body(&self, hdc: HDC) {
        let l = &self.layout;
        draw_rounded_rect(hdc, l.path_card, l.s(10), COL_SURFACE, Some((COL_BORDER, 1)));
        draw_text_rect(
            hdc,
            "DESTINATION FOLDER",
            RECT::new(l.path_card.left + l.s(16), l.path_card.top + l.s(10), l.path_card.right - l.s(16), l.path_card.top + l.s(28)),
            self.fonts.label,
            COL_TEXT_MUTED,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_rect(
            hdc,
            &self.install_dir.to_string_lossy(),
            RECT::new(l.path_card.left + l.s(16), l.path_card.top + l.s(28), l.path_card.right - l.s(16), l.path_card.bottom - l.s(10)),
            self.fonts.body,
            COL_TEXT_DARK,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_PATH_ELLIPSIS,
        );

        let enabled = self.phase == Phase::Ready;
        self.paint_checkbox(
            hdc,
            l.chk_desktop,
            "Create Desktop shortcut",
            self.create_desktop,
            self.hovered == Some(Hit::CheckDesktop),
            enabled,
        );
        self.paint_checkbox(
            hdc,
            l.chk_startmenu,
            "Add to Start Menu",
            self.create_startmenu,
            self.hovered == Some(Hit::CheckStartMenu),
            enabled,
        );
        self.paint_checkbox(
            hdc,
            l.chk_launch,
            "Launch Sudoku after installation",
            self.launch_after,
            self.hovered == Some(Hit::CheckLaunch),
            enabled,
        );
    }

    fn paint_uninstall_body(&self, hdc: HDC) {
        let l = &self.layout;
        let msg = if self.phase == Phase::Done {
            "All files and shortcuts have been removed."
        } else {
            "Are you sure you want to remove Sudoku from this PC?"
        };
        draw_text_rect(
            hdc,
            msg,
            RECT::new(l.s(24), l.s(110), l.w - l.s(24), l.s(140)),
            self.fonts.body,
            COL_TEXT_DARK,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
    }

    fn paint_checkbox(
        &self,
        hdc: HDC,
        rc: RECT,
        label: &str,
        checked: bool,
        hovered: bool,
        enabled: bool,
    ) {
        let l = &self.layout;
        let box_sz = l.s(18);
        let by = rc.top + (rc.height() - box_sz) / 2;
        let box_rc = RECT::new(rc.left, by, rc.left + box_sz, by + box_sz);

        let (fill, border) = if checked {
            (if enabled { COL_ACCENT } else { rgb(148, 163, 184) }, if enabled { COL_ACCENT } else { rgb(148, 163, 184) })
        } else if hovered && enabled {
            (COL_ACCENT_SOFT, COL_ACCENT)
        } else {
            (COL_SURFACE, COL_BORDER)
        };
        draw_rounded_rect(hdc, box_rc, l.s(4), fill, Some((border, 1)));
        if checked {
            let x1 = box_rc.left + l.s(4);
            let y1 = box_rc.top + l.s(9);
            let x2 = box_rc.left + l.s(7);
            let y2 = box_rc.top + l.s(13);
            let x3 = box_rc.left + l.s(14);
            let y3 = box_rc.top + l.s(5);
            draw_line(hdc, x1, y1, x2, y2, COL_SURFACE, l.s(2).max(2));
            draw_line(hdc, x2, y2, x3, y3, COL_SURFACE, l.s(2).max(2));
        }

        draw_text_rect(
            hdc,
            label,
            RECT::new(box_rc.right + l.s(12), rc.top, rc.right, rc.bottom),
            self.fonts.body,
            if enabled { COL_TEXT_DARK } else { COL_TEXT_MUTED },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
    }
}

fn default_install_dir() -> PathBuf {
    if let Some(local) = shell_folder_path(CSIDL_LOCAL_APPDATA) {
        return PathBuf::from(local).join("Programs").join(APP_NAME);
    }
    if let Ok(profile) = env::var("USERPROFILE") {
        return PathBuf::from(profile).join("Programs").join(APP_NAME);
    }
    PathBuf::from(r"C:\Sudoku")
}

fn ps_escape(s: &str) -> String {
    s.replace('\'', "''")
}

fn create_shortcut(
    lnk_path: &Path,
    target_exe: &Path,
    working_dir: &Path,
    description: &str,
) -> Result<(), String> {
    if let Some(parent) = lnk_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let script = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $sc = $ws.CreateShortcut('{}'); \
         $sc.TargetPath = '{}'; \
         $sc.WorkingDirectory = '{}'; \
         $sc.IconLocation = '{},0'; \
         $sc.Description = '{}'; \
         $sc.Save()",
        ps_escape(&lnk_path.to_string_lossy()),
        ps_escape(&target_exe.to_string_lossy()),
        ps_escape(&working_dir.to_string_lossy()),
        ps_escape(&target_exe.to_string_lossy()),
        ps_escape(description),
    );
    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("Failed to create shortcut: {e}"))?;
    if !status.success() {
        return Err(format!("Shortcut creation failed for {}", lnk_path.display()));
    }
    Ok(())
}

fn remove_shortcuts() {
    if let Some(desktop) = shell_folder_path(CSIDL_DESKTOPDIRECTORY) {
        let _ = fs::remove_file(PathBuf::from(desktop).join("Sudoku.lnk"));
    }
    if let Some(programs) = shell_folder_path(CSIDL_PROGRAMS) {
        let _ = fs::remove_file(PathBuf::from(programs).join("Sudoku.lnk"));
    }
}

fn register_uninstall_entry(install_dir: &Path) -> Result<(), String> {
    let subkey = to_wide(UNINSTALL_REG_SUBKEY);
    let mut hkey: HKEY = ptr::null_mut();
    let mut disp = 0u32;
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            ptr::null_mut(),
            REG_OPTION_NON_VOLATILE,
            KEY_ALL_ACCESS,
            ptr::null(),
            &mut hkey,
            &mut disp,
        )
    };
    if rc != 0 {
        return Err(format!("Registry error ({rc}) while registering app."));
    }

    let exe_path = install_dir.join(APP_EXE_NAME);
    let uninst_path = install_dir.join(UNINSTALL_EXE_NAME);
    let kb_size = ((GAME_EXE_BYTES.len() + 1023) / 1024) as u32;

    reg_set_sz(hkey, "DisplayName", APP_NAME);
    reg_set_sz(hkey, "DisplayVersion", APP_VERSION);
    reg_set_sz(hkey, "Publisher", APP_PUBLISHER);
    reg_set_sz(hkey, "InstallLocation", &install_dir.to_string_lossy());
    reg_set_sz(hkey, "DisplayIcon", &format!("{},0", exe_path.display()));
    reg_set_sz(hkey, "UninstallString", &format!("\"{}\" --uninstall", uninst_path.display()));
    reg_set_dword(hkey, "EstimatedSize", kb_size);
    reg_set_dword(hkey, "NoModify", 1);
    reg_set_dword(hkey, "NoRepair", 1);

    unsafe {
        RegCloseKey(hkey);
    }
    Ok(())
}

fn unregister_uninstall_entry() {
    let subkey = to_wide(UNINSTALL_REG_SUBKEY);
    unsafe {
        RegDeleteTreeW(HKEY_CURRENT_USER, subkey.as_ptr());
    }
}

fn schedule_self_cleanup(install_dir: &Path) {
    let cmd = format!(
        "ping -n 2 127.0.0.1 >nul & rmdir /s /q \"{}\"",
        install_dir.to_string_lossy()
    );
    let _ = Command::new("cmd.exe")
        .args(["/C", &cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

fn run_silent_install(install_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(install_dir).map_err(|e| format!("Create dir failed: {e}"))?;
    let exe_path = install_dir.join(APP_EXE_NAME);
    fs::write(&exe_path, GAME_EXE_BYTES).map_err(|e| format!("Write exe failed: {e}"))?;
    if let Ok(self_exe) = env::current_exe() {
        let _ = fs::copy(self_exe, install_dir.join(UNINSTALL_EXE_NAME));
    }
    Ok(())
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let app_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    if msg == WM_DESTROY {
        KillTimer(hwnd, TIMER_STEP);
        if !app_ptr.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(app_ptr));
        }
        PostQuitMessage(0);
        return 0;
    }
    if app_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let app = &mut *app_ptr;

    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            GetClientRect(hwnd, &mut rc);
            let w = rc.width().max(1);
            let h = rc.height().max(1);
            let mem_dc = CreateCompatibleDC(hdc);
            let mem_bmp = CreateCompatibleBitmap(hdc, w, h);
            let old_bmp = SelectObject(mem_dc, mem_bmp);
            app.paint(mem_dc);
            BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
            SelectObject(mem_dc, old_bmp);
            DeleteObject(mem_bmp);
            DeleteDC(mem_dc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_SETCURSOR => {
            if (lparam & 0xFFFF) == HTCLIENT {
                SetCursor(if app.hovered.is_some() {
                    app.cursor_hand
                } else {
                    app.cursor_arrow
                });
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            if !app.tracking_mouse {
                let mut tme = TRACKMOUSEEVENT {
                    cb_size: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dw_flags: TME_LEAVE,
                    hwnd_track: hwnd,
                    dw_hover_time: 0,
                };
                TrackMouseEvent(&mut tme);
                app.tracking_mouse = true;
            }
            let (x, y) = lparam_point(lparam);
            let next = app.layout.hit_test(x, y, app.mode, app.phase);
            if next != app.hovered {
                app.hovered = next;
                app.repaint();
            }
            0
        }
        WM_MOUSELEAVE => {
            app.tracking_mouse = false;
            if app.hovered.is_some() {
                app.hovered = None;
                app.repaint();
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_point(lparam);
            app.handle_click(x, y);
            0
        }
        WM_KEYDOWN => {
            if wparam == VK_ESCAPE && app.phase == Phase::Ready {
                DestroyWindow(hwnd);
            } else if wparam == VK_RETURN && !matches!(app.phase, Phase::Working(_)) {
                app.handle_click(
                    (app.layout.btn_primary.left + app.layout.btn_primary.right) / 2,
                    (app.layout.btn_primary.top + app.layout.btn_primary.bottom) / 2,
                );
            }
            0
        }
        WM_TIMER => {
            if wparam == TIMER_STEP {
                app.step_action();
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let exe_is_uninstall = env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case(UNINSTALL_EXE_NAME)))
        .unwrap_or(false);

    let mode = if exe_is_uninstall || args.iter().any(|a| a.eq_ignore_ascii_case("--uninstall")) {
        Mode::Uninstall
    } else {
        Mode::Install
    };

    let mut install_dir = default_install_dir();
    if let Some(pos) = args.iter().position(|a| a.eq_ignore_ascii_case("--dir")) {
        if let Some(val) = args.get(pos + 1) {
            install_dir = PathBuf::from(val);
        }
    } else if exe_is_uninstall {
        if let Ok(exe) = env::current_exe() {
            if let Some(parent) = exe.parent() {
                install_dir = parent.to_path_buf();
            }
        }
    }

    if args.iter().any(|a| a.eq_ignore_ascii_case("--silent-extract")) {
        if let Err(err) = run_silent_install(&install_dir) {
            eprintln!("{err}");
            std::process::exit(1);
        }
        return;
    }

    unsafe {
        SetProcessDPIAware();
        let h_instance = GetModuleHandleW(ptr::null());
        let screen_dc = GetDC(ptr::null_mut());
        let dpi = GetDeviceCaps(screen_dc, LOGPIXELSX).max(96);
        ReleaseDC(ptr::null_mut(), screen_dc);
        let scale = (dpi as f32 / 96.0).clamp(1.0, 2.5);

        let mut h_icon = LoadImageW(
            h_instance,
            1usize as *const u16,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXICON),
            GetSystemMetrics(SM_CYICON),
            LR_DEFAULTCOLOR,
        ) as HICON;
        if h_icon.is_null() {
            h_icon = LoadIconW(ptr::null_mut(), IDI_APPLICATION as *const u16);
        }
        let h_icon_sm = LoadImageW(
            h_instance,
            1usize as *const u16,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        ) as HICON;
        let big_icon = LoadImageW(
            h_instance,
            1usize as *const u16,
            IMAGE_ICON,
            (52.0 * scale).round() as i32,
            (52.0 * scale).round() as i32,
            LR_DEFAULTCOLOR,
        ) as HICON;

        let class_name = to_wide("RustSudokuInstallerWindow");
        let title = to_wide(match mode {
            Mode::Install => "Sudoku Setup",
            Mode::Uninstall => "Uninstall Sudoku",
        });

        let wc = WNDCLASSEXW {
            cb_size: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfn_wnd_proc: Some(wnd_proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance,
            h_icon,
            h_cursor: LoadCursorW(ptr::null_mut(), IDC_ARROW as *const u16),
            hbr_background: ptr::null_mut(),
            lpsz_menu_name: ptr::null(),
            lpsz_class_name: class_name.as_ptr(),
            h_icon_sm,
        };
        if RegisterClassExW(&wc) == 0 {
            return;
        }

        let layout = Layout::new(scale, mode);
        let mut rect = RECT::new(0, 0, layout.w, layout.h);
        AdjustWindowRectEx(&mut rect, WS_DIALOG_WINDOW, 0, 0);
        let win_w = rect.width();
        let win_h = rect.height();
        let pos_x = ((GetSystemMetrics(SM_CXSCREEN) - win_w) / 2).max(0);
        let pos_y = ((GetSystemMetrics(SM_CYSCREEN) - win_h) / 2).max(0);

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_DIALOG_WINDOW,
            pos_x,
            pos_y,
            win_w,
            win_h,
            ptr::null_mut(),
            ptr::null_mut(),
            h_instance,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            return;
        }

        let draw_icon = if big_icon.is_null() { h_icon } else { big_icon };
        let app = Box::new(App::new(hwnd, scale, mode, draw_icon, install_dir));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(app) as isize);

        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
