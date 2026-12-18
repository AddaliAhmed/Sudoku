use std::ptr;
use std::time::{Duration, Instant};

use crate::sudoku::{Difficulty, Game, PlaceOutcome, Rng};
use crate::win32::*;

const LOGICAL_W: i32 = 836;
const LOGICAL_H: i32 = 636;
const TIMER_ID: usize = 1;

// Color palette (modern light-slate aesthetic)
const COL_BG: COLORREF = rgb(243, 245, 249);
const COL_SURFACE: COLORREF = rgb(255, 255, 255);
const COL_BORDER: COLORREF = rgb(214, 222, 234);
const COL_BORDER_STRONG: COLORREF = rgb(51, 65, 85);
const COL_SHADOW: COLORREF = rgb(224, 230, 240);

const COL_TEXT_DARK: COLORREF = rgb(30, 41, 59);
const COL_TEXT_MUTED: COLORREF = rgb(100, 116, 139);
const COL_TEXT_SOFT: COLORREF = rgb(148, 163, 184);

const COL_ACCENT: COLORREF = rgb(37, 99, 235);
const COL_ACCENT_HOVER: COLORREF = rgb(29, 78, 216);
const COL_ACCENT_SOFT: COLORREF = rgb(239, 246, 255);

const COL_CELL_SELECTED: COLORREF = rgb(191, 219, 254);
const COL_CELL_PEER: COLORREF = rgb(236, 243, 252);
const COL_CELL_SAME: COLORREF = rgb(212, 230, 250);
const COL_CELL_ERROR: COLORREF = rgb(254, 226, 226);
const COL_CELL_ERROR_SEL: COLORREF = rgb(254, 202, 202);
const COL_FLASH_GOOD: COLORREF = rgb(167, 243, 208);
const COL_FLASH_BAD: COLORREF = rgb(252, 165, 165);

const COL_PLAYER_TEXT: COLORREF = rgb(29, 78, 216);
const COL_HINT_TEXT: COLORREF = rgb(5, 150, 105);
const COL_ERROR_TEXT: COLORREF = rgb(220, 38, 38);
const COL_NOTE_TEXT: COLORREF = rgb(100, 116, 139);
const COL_NOTE_ACTIVE: COLORREF = rgb(37, 99, 235);

const COL_NOTES_ON_BG: COLORREF = rgb(79, 70, 229);
const COL_NOTES_ON_HOVER: COLORREF = rgb(67, 56, 202);
const COL_DANGER_SOFT: COLORREF = rgb(254, 242, 242);
const COL_DANGER_TEXT: COLORREF = rgb(185, 28, 28);
const COL_SUCCESS_TEXT: COLORREF = rgb(4, 120, 87);
const COL_SUCCESS_BG: COLORREF = rgb(236, 253, 245);

#[derive(Clone, Copy, PartialEq, Eq)]
enum HitTarget {
    Cell(usize, usize),
    Diff(Difficulty),
    PauseToggle,
    Undo,
    Erase,
    NotesToggle,
    Hint,
    Digit(u8),
    Check,
    Solve,
    NewGame,
    OverlayPrimary,
    OverlaySecondary,
}

#[derive(Clone, Copy)]
struct Confetti {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    size: f32,
    color: COLORREF,
}

#[derive(Clone, Copy)]
enum ToastKind {
    Info,
    Success,
    Error,
}

struct Toast {
    text: String,
    kind: ToastKind,
    until: Instant,
}

struct Fonts {
    title: HFONT,
    cell: HFONT,
    note: HFONT,
    note_bold: HFONT,
    numpad: HFONT,
    numpad_sub: HFONT,
    btn: HFONT,
    btn_bold: HFONT,
    stat_label: HFONT,
    stat_val: HFONT,
    small: HFONT,
    tiny: HFONT,
    overlay_title: HFONT,
    overlay_body: HFONT,
}

impl Fonts {
    fn new(scale: f32) -> Self {
        let px = |logical: f32| -> i32 { (logical * scale).round().max(8.0) as i32 };
        let face = "Segoe UI";
        Self {
            title: create_ui_font(face, px(26.0), FW_BOLD),
            cell: create_ui_font(face, px(28.0), FW_SEMIBOLD),
            note: create_ui_font(face, px(12.0), FW_NORMAL),
            note_bold: create_ui_font(face, px(12.0), FW_BOLD),
            numpad: create_ui_font(face, px(28.0), FW_SEMIBOLD),
            numpad_sub: create_ui_font(face, px(11.0), FW_MEDIUM),
            btn: create_ui_font(face, px(13.0), FW_MEDIUM),
            btn_bold: create_ui_font(face, px(14.0), FW_SEMIBOLD),
            stat_label: create_ui_font(face, px(10.0), FW_BOLD),
            stat_val: create_ui_font(face, px(16.0), FW_BOLD),
            small: create_ui_font(face, px(12.0), FW_MEDIUM),
            tiny: create_ui_font(face, px(11.0), FW_NORMAL),
            overlay_title: create_ui_font(face, px(28.0), FW_BOLD),
            overlay_body: create_ui_font(face, px(14.0), FW_NORMAL),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.title);
            DeleteObject(self.cell);
            DeleteObject(self.note);
            DeleteObject(self.note_bold);
            DeleteObject(self.numpad);
            DeleteObject(self.numpad_sub);
            DeleteObject(self.btn);
            DeleteObject(self.btn_bold);
            DeleteObject(self.stat_label);
            DeleteObject(self.stat_val);
            DeleteObject(self.small);
            DeleteObject(self.tiny);
            DeleteObject(self.overlay_title);
            DeleteObject(self.overlay_body);
        }
    }
}

#[derive(Clone, Copy)]
struct Layout {
    scale: f32,
    client_w: i32,
    client_h: i32,
    board: RECT,
    cell: i32,
    diff_rects: [(Difficulty, RECT); 3],
    mistakes_pill: RECT,
    hints_pill: RECT,
    timer_pill: RECT,
    btn_undo: RECT,
    btn_erase: RECT,
    btn_notes: RECT,
    btn_hint: RECT,
    numpad: [RECT; 9],
    btn_check: RECT,
    btn_solve: RECT,
    btn_new: RECT,
    shortcuts_card: RECT,
    toast_rect: RECT,
    overlay_card: RECT,
    overlay_primary: RECT,
}

impl Layout {
    fn new(scale: f32) -> Self {
        let s = |v: i32| -> i32 { (v as f32 * scale).round() as i32 };
        let r = |x: i32, y: i32, w: i32, h: i32| -> RECT {
            RECT::new(s(x), s(y), s(x + w), s(y + h))
        };

        let cell = s(56);
        let board_left = s(24);
        let board_top = s(90);
        let board = RECT::new(
            board_left,
            board_top,
            board_left + cell * 9,
            board_top + cell * 9,
        );

        let diff_rects = [
            (Difficulty::Easy, r(184, 28, 76, 36)),
            (Difficulty::Medium, r(264, 28, 86, 36)),
            (Difficulty::Hard, r(354, 28, 76, 36)),
        ];

        let mut numpad = [RECT::default(); 9];
        for idx in 0..9 {
            let row = (idx / 3) as i32;
            let col = (idx % 3) as i32;
            numpad[idx] = r(552 + col * 89, 166 + row * 84, 81, 76);
        }

        let card_w = s(360);
        let card_h = s(240);
        let cx = (board.left + board.right) / 2;
        let cy = (board.top + board.bottom) / 2;
        let overlay_card = RECT::new(
            cx - card_w / 2,
            cy - card_h / 2,
            cx + card_w / 2,
            cy + card_h / 2,
        );
        let overlay_primary = RECT::new(
            cx - s(130),
            overlay_card.bottom - s(76),
            cx + s(130),
            overlay_card.bottom - s(32),
        );

        Self {
            scale,
            client_w: s(LOGICAL_W),
            client_h: s(LOGICAL_H),
            board,
            cell,
            diff_rects,
            mistakes_pill: r(456, 22, 114, 48),
            hints_pill: r(578, 22, 74, 48),
            timer_pill: r(660, 22, 152, 48),
            btn_undo: r(552, 90, 59, 60),
            btn_erase: r(619, 90, 59, 60),
            btn_notes: r(686, 90, 59, 60),
            btn_hint: r(753, 90, 59, 60),
            numpad,
            btn_check: r(552, 424, 126, 46),
            btn_solve: r(686, 424, 126, 46),
            btn_new: r(552, 482, 260, 52),
            shortcuts_card: r(552, 546, 260, 48),
            toast_rect: r(24, 602, 788, 26),
            overlay_card,
            overlay_primary,
        }
    }

    fn s(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }

    fn cell_rect(&self, row: usize, col: usize) -> RECT {
        let left = self.board.left + (col as i32) * self.cell;
        let top = self.board.top + (row as i32) * self.cell;
        RECT::new(left, top, left + self.cell, top + self.cell)
    }

    fn hit_test(&self, x: i32, y: i32, state: OverlayState) -> Option<HitTarget> {
        for &(diff, rc) in &self.diff_rects {
            if rc.contains(x, y) {
                return Some(HitTarget::Diff(diff));
            }
        }
        if self.timer_pill.contains(x, y) {
            return Some(HitTarget::PauseToggle);
        }
        if self.btn_new.contains(x, y) {
            return Some(HitTarget::NewGame);
        }

        match state {
            OverlayState::Paused => {
                if self.overlay_primary.contains(x, y) {
                    return Some(HitTarget::OverlayPrimary);
                }
                return None;
            }
            OverlayState::Won => {
                if self.overlay_primary.contains(x, y) {
                    return Some(HitTarget::OverlayPrimary);
                }
                return None;
            }
            OverlayState::GameOver => {
                let p_rect = self.game_over_primary_rect();
                let s_rect = self.game_over_secondary_rect();
                if p_rect.contains(x, y) {
                    return Some(HitTarget::OverlayPrimary);
                }
                if s_rect.contains(x, y) {
                    return Some(HitTarget::OverlaySecondary);
                }
                return None;
            }
            OverlayState::Playing | OverlayState::Revealed => {}
        }

        if self.btn_undo.contains(x, y) {
            return Some(HitTarget::Undo);
        }
        if self.btn_erase.contains(x, y) {
            return Some(HitTarget::Erase);
        }
        if self.btn_notes.contains(x, y) {
            return Some(HitTarget::NotesToggle);
        }
        if self.btn_hint.contains(x, y) {
            return Some(HitTarget::Hint);
        }
        for (idx, rc) in self.numpad.iter().enumerate() {
            if rc.contains(x, y) {
                return Some(HitTarget::Digit((idx + 1) as u8));
            }
        }
        if self.btn_check.contains(x, y) {
            return Some(HitTarget::Check);
        }
        if self.btn_solve.contains(x, y) {
            return Some(HitTarget::Solve);
        }
        if self.board.contains(x, y) {
            let col = ((x - self.board.left) / self.cell).clamp(0, 8) as usize;
            let row = ((y - self.board.top) / self.cell).clamp(0, 8) as usize;
            return Some(HitTarget::Cell(row, col));
        }
        None
    }

    fn game_over_primary_rect(&self) -> RECT {
        let cx = (self.overlay_card.left + self.overlay_card.right) / 2;
        RECT::new(
            cx - self.s(146),
            self.overlay_card.bottom - self.s(68),
            cx - self.s(6),
            self.overlay_card.bottom - self.s(26),
        )
    }

    fn game_over_secondary_rect(&self) -> RECT {
        let cx = (self.overlay_card.left + self.overlay_card.right) / 2;
        RECT::new(
            cx + self.s(6),
            self.overlay_card.bottom - self.s(68),
            cx + self.s(146),
            self.overlay_card.bottom - self.s(26),
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OverlayState {
    Playing,
    Paused,
    Won,
    GameOver,
    Revealed,
}

struct App {
    hwnd: HWND,
    layout: Layout,
    fonts: Fonts,
    rng: Rng,
    game: Game,
    selected: Option<(usize, usize)>,
    hovered: Option<HitTarget>,
    tracking_mouse: bool,
    notes_mode: bool,
    paused: bool,
    elapsed_before_pause: Duration,
    run_started: Option<Instant>,
    last_displayed_secs: u64,
    flash: Option<(usize, usize, COLORREF, Instant)>,
    toast: Option<Toast>,
    confetti: Vec<Confetti>,
    win_celebrated: bool,
    cursor_arrow: HCURSOR,
    cursor_hand: HCURSOR,
}

impl App {
    fn new(hwnd: HWND, scale: f32) -> Self {
        let mut rng = Rng::from_time();
        let game = Game::new(Difficulty::Medium, &mut rng);
        let selected = find_first_empty(&game);
        let cursor_arrow = unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW as *const u16) };
        let cursor_hand = unsafe { LoadCursorW(ptr::null_mut(), IDC_HAND as *const u16) };
        Self {
            hwnd,
            layout: Layout::new(scale),
            fonts: Fonts::new(scale),
            rng,
            game,
            selected,
            hovered: None,
            tracking_mouse: false,
            notes_mode: false,
            paused: false,
            elapsed_before_pause: Duration::ZERO,
            run_started: Some(Instant::now()),
            last_displayed_secs: 0,
            flash: None,
            toast: Some(Toast {
                text: "Select a cell and press 1-9 (or click the number pad). Hold Shift for quick notes."
                    .to_string(),
                kind: ToastKind::Info,
                until: Instant::now() + Duration::from_secs(7),
            }),
            confetti: Vec::new(),
            win_celebrated: false,
            cursor_arrow,
            cursor_hand,
        }
    }

    fn overlay_state(&self) -> OverlayState {
        if self.paused {
            OverlayState::Paused
        } else if self.game.solved_via_button {
            OverlayState::Revealed
        } else if self.game.is_solved() {
            OverlayState::Won
        } else if self.game.is_game_over() {
            OverlayState::GameOver
        } else {
            OverlayState::Playing
        }
    }

    fn elapsed_duration(&self) -> Duration {
        match self.run_started {
            Some(start) => self.elapsed_before_pause + start.elapsed(),
            None => self.elapsed_before_pause,
        }
    }

    fn stop_clock(&mut self) {
        if let Some(start) = self.run_started.take() {
            self.elapsed_before_pause += start.elapsed();
        }
    }

    fn start_clock(&mut self) {
        if self.run_started.is_none() && self.overlay_state() == OverlayState::Playing {
            self.run_started = Some(Instant::now());
        }
    }

    fn show_toast(&mut self, text: impl Into<String>, kind: ToastKind, secs: u64) {
        self.toast = Some(Toast {
            text: text.into(),
            kind,
            until: Instant::now() + Duration::from_secs(secs),
        });
    }

    fn start_new_game(&mut self, diff: Difficulty) {
        self.game = Game::new(diff, &mut self.rng);
        self.selected = find_first_empty(&self.game);
        self.notes_mode = false;
        self.paused = false;
        self.elapsed_before_pause = Duration::ZERO;
        self.run_started = Some(Instant::now());
        self.last_displayed_secs = 0;
        self.flash = None;
        self.confetti.clear();
        self.win_celebrated = false;
        self.show_toast(
            format!("New {} puzzle ready. Good luck!", diff.label()),
            ToastKind::Info,
            3,
        );
        self.repaint();
    }

    fn toggle_pause(&mut self) {
        match self.overlay_state() {
            OverlayState::Playing => {
                self.stop_clock();
                self.paused = true;
                self.repaint();
            }
            OverlayState::Paused => {
                self.paused = false;
                self.start_clock();
                self.repaint();
            }
            _ => {}
        }
    }

    fn spawn_confetti(&mut self) {
        let palette = [
            rgb(37, 99, 235),
            rgb(16, 185, 129),
            rgb(245, 158, 11),
            rgb(239, 68, 68),
            rgb(139, 92, 246),
            rgb(236, 72, 153),
        ];
        self.confetti.clear();
        let w = self.layout.client_w as f32;
        for _ in 0..75 {
            let x = self.rng.next_f32() * w;
            let y = -self.rng.next_f32() * 260.0;
            let vx = (self.rng.next_f32() - 0.5) * 3.0;
            let vy = 2.8 + self.rng.next_f32() * 4.2;
            let size = (5.0 + self.rng.next_f32() * 6.0) * self.layout.scale;
            let color = palette[(self.rng.next_u64() as usize) % palette.len()];
            self.confetti.push(Confetti {
                x,
                y,
                vx,
                vy,
                size,
                color,
            });
        }
    }

    fn check_victory_or_gameover(&mut self) {
        if self.game.is_solved() && !self.game.solved_via_button && !self.win_celebrated {
            self.stop_clock();
            self.win_celebrated = true;
            self.spawn_confetti();
            self.show_toast("Congratulations! You solved the puzzle!", ToastKind::Success, 10);
        } else if self.game.is_game_over() {
            self.stop_clock();
            self.show_toast(
                "3 mistakes reached. Start a new game or click Keep Playing.",
                ToastKind::Error,
                8,
            );
        }
    }

    fn place_digit(&mut self, digit: u8, force_note: bool) {
        if self.overlay_state() != OverlayState::Playing {
            return;
        }
        let Some((r, c)) = self.selected else {
            self.show_toast("Click a cell on the board first.", ToastKind::Info, 2);
            self.repaint();
            return;
        };

        if digit == 0 {
            match self.game.set_cell(r, c, 0) {
                PlaceOutcome::FixedCell => {
                    self.show_toast("Starting clues cannot be erased.", ToastKind::Info, 2);
                }
                _ => {}
            }
            self.repaint();
            return;
        }

        if self.notes_mode || force_note {
            match self.game.toggle_note(r, c, digit) {
                PlaceOutcome::FixedCell => {
                    self.show_toast("Clear the cell first to add notes.", ToastKind::Info, 2);
                }
                _ => {}
            }
            self.repaint();
            return;
        }

        match self.game.set_cell(r, c, digit) {
            PlaceOutcome::PlacedCorrect => {
                self.flash = Some((r, c, COL_FLASH_GOOD, Instant::now()));
                self.check_victory_or_gameover();
            }
            PlaceOutcome::PlacedWrong => {
                self.flash = Some((r, c, COL_FLASH_BAD, Instant::now()));
                let msg = if self.game.mistake_limit_enabled {
                    format!(
                        "Oops! That's incorrect ({}/{} mistakes).",
                        self.game.mistakes, self.game.max_mistakes
                    )
                } else {
                    "That number doesn't belong there.".to_string()
                };
                self.show_toast(msg, ToastKind::Error, 3);
                self.check_victory_or_gameover();
            }
            PlaceOutcome::FixedCell => {
                self.show_toast("Starting clues cannot be changed.", ToastKind::Info, 2);
            }
            _ => {}
        }
        self.repaint();
    }

    fn do_undo(&mut self) {
        if self.overlay_state() != OverlayState::Playing {
            return;
        }
        if self.game.undo() {
            self.show_toast("Undid last move.", ToastKind::Info, 2);
        } else {
            self.show_toast("Nothing to undo.", ToastKind::Info, 2);
        }
        self.repaint();
    }

    fn do_hint(&mut self) {
        if self.overlay_state() != OverlayState::Playing {
            return;
        }
        if let Some((r, c, v)) = self.game.give_hint(self.selected, &mut self.rng) {
            self.selected = Some((r, c));
            self.flash = Some((r, c, COL_FLASH_GOOD, Instant::now()));
            let row_ch = (b'A' + r as u8) as char;
            self.show_toast(
                format!("Hint placed {v} at {row_ch}{}.", c + 1),
                ToastKind::Success,
                3,
            );
            self.check_victory_or_gameover();
        } else {
            self.show_toast("No hints available.", ToastKind::Info, 2);
        }
        self.repaint();
    }

    fn do_check(&mut self) {
        if self.overlay_state() != OverlayState::Playing {
            return;
        }
        let wrong = self.game.count_mistakes_on_board();
        if wrong == 0 {
            self.show_toast(
                format!("Looking great! No mistakes ({} cells left).", self.game.empty_cells()),
                ToastKind::Success,
                4,
            );
        } else {
            self.show_toast(
                format!("{wrong} incorrect cell(s) highlighted in red."),
                ToastKind::Error,
                4,
            );
        }
        self.repaint();
    }

    fn do_solve(&mut self) {
        if self.overlay_state() != OverlayState::Playing {
            return;
        }
        self.stop_clock();
        self.game.reveal_solution();
        self.show_toast("Solution revealed. Click New Game to play again.", ToastKind::Info, 5);
        self.repaint();
    }

    fn move_selection(&mut self, dr: i32, dc: i32) {
        if self.overlay_state() != OverlayState::Playing {
            return;
        }
        let (r, c) = self.selected.unwrap_or((4, 4));
        let nr = ((r as i32 + dr).rem_euclid(9)) as usize;
        let nc = ((c as i32 + dc).rem_euclid(9)) as usize;
        self.selected = Some((nr, nc));
        self.repaint();
    }

    fn handle_click(&mut self, x: i32, y: i32) {
        let state = self.overlay_state();
        let Some(target) = self.layout.hit_test(x, y, state) else {
            return;
        };
        match target {
            HitTarget::Cell(r, c) => {
                self.selected = Some((r, c));
                self.repaint();
            }
            HitTarget::Diff(diff) => self.start_new_game(diff),
            HitTarget::PauseToggle => self.toggle_pause(),
            HitTarget::Undo => self.do_undo(),
            HitTarget::Erase => self.place_digit(0, false),
            HitTarget::NotesToggle => {
                self.notes_mode = !self.notes_mode;
                self.show_toast(
                    if self.notes_mode {
                        "Notes mode ON — digits toggle pencil marks."
                    } else {
                        "Notes mode OFF — digits fill cells directly."
                    },
                    ToastKind::Info,
                    2,
                );
                self.repaint();
            }
            HitTarget::Hint => self.do_hint(),
            HitTarget::Digit(d) => self.place_digit(d, key_down(VK_SHIFT)),
            HitTarget::Check => self.do_check(),
            HitTarget::Solve => self.do_solve(),
            HitTarget::NewGame => self.start_new_game(self.game.difficulty),
            HitTarget::OverlayPrimary => match state {
                OverlayState::Paused => self.toggle_pause(),
                OverlayState::Won | OverlayState::GameOver => {
                    self.start_new_game(self.game.difficulty);
                }
                _ => {}
            },
            HitTarget::OverlaySecondary => {
                if state == OverlayState::GameOver {
                    self.game.mistake_limit_enabled = false;
                    self.start_clock();
                    self.show_toast("Mistake limit disabled — keep going!", ToastKind::Info, 3);
                    self.repaint();
                }
            }
        }
    }

    fn handle_right_click(&mut self, x: i32, y: i32) {
        if self.overlay_state() != OverlayState::Playing {
            return;
        }
        if let Some(HitTarget::Cell(r, c)) = self.layout.hit_test(x, y, OverlayState::Playing) {
            self.selected = Some((r, c));
            self.place_digit(0, false);
        }
    }

    fn handle_mouse_move(&mut self, x: i32, y: i32) {
        if !self.tracking_mouse {
            let mut tme = TRACKMOUSEEVENT {
                cb_size: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dw_flags: TME_LEAVE,
                hwnd_track: self.hwnd,
                dw_hover_time: 0,
            };
            unsafe {
                TrackMouseEvent(&mut tme);
            }
            self.tracking_mouse = true;
        }
        let next = self.layout.hit_test(x, y, self.overlay_state());
        if next != self.hovered {
            self.hovered = next;
            self.repaint();
        }
    }

    fn handle_mouse_leave(&mut self) {
        self.tracking_mouse = false;
        if self.hovered.is_some() {
            self.hovered = None;
            self.repaint();
        }
    }

    fn handle_key(&mut self, vk: WPARAM) {
        let ctrl = key_down(VK_CONTROL);
        let shift = key_down(VK_SHIFT);

        if ctrl && (vk == b'Z' as usize) {
            self.do_undo();
            return;
        }
        if ctrl && (vk == b'N' as usize) {
            self.start_new_game(self.game.difficulty);
            return;
        }

        match vk {
            VK_LEFT | 0x41 => self.move_selection(0, -1),  // Left / A
            VK_RIGHT | 0x44 => self.move_selection(0, 1),  // Right / D
            VK_UP | 0x57 => self.move_selection(-1, 0),    // Up / W
            VK_DOWN | 0x53 => self.move_selection(1, 0),   // Down / S
            VK_BACK | VK_DELETE | 0x30 | VK_NUMPAD0 => self.place_digit(0, false),
            0x31..=0x39 => self.place_digit((vk - 0x30) as u8, shift),
            0x61..=VK_NUMPAD9 => self.place_digit((vk - 0x60) as u8, shift),
            0x4E => {
                // N
                if self.overlay_state() == OverlayState::Playing {
                    self.notes_mode = !self.notes_mode;
                    self.repaint();
                }
            }
            0x48 => self.do_hint(),  // H
            0x43 => self.do_check(), // C
            0x55 | 0x5A => self.do_undo(), // U / Z
            0x50 | VK_SPACE => self.toggle_pause(), // P / Space
            VK_ESCAPE => {
                if self.paused {
                    self.toggle_pause();
                } else {
                    self.selected = None;
                    self.repaint();
                }
            }
            _ => {}
        }
    }

    fn on_timer(&mut self) {
        let mut need_repaint = false;

        let secs = self.elapsed_duration().as_secs();
        if secs != self.last_displayed_secs && self.overlay_state() == OverlayState::Playing {
            self.last_displayed_secs = secs;
            need_repaint = true;
        }

        if let Some((_, _, _, started)) = self.flash {
            if started.elapsed() >= Duration::from_millis(360) {
                self.flash = None;
            }
            need_repaint = true;
        }

        if let Some(toast) = &self.toast {
            if Instant::now() >= toast.until {
                self.toast = None;
                need_repaint = true;
            }
        }

        if !self.confetti.is_empty() {
            let h = self.layout.client_h as f32;
            let w = self.layout.client_w as f32;
            for p in &mut self.confetti {
                p.x += p.vx;
                p.y += p.vy;
                p.vy += 0.04;
                if p.y > h + 20.0 {
                    p.y = -20.0;
                    p.x = (p.x + w * 0.37) % w;
                    p.vy = 2.8 + (p.vy % 3.5);
                }
            }
            need_repaint = true;
        }

        if need_repaint {
            self.repaint();
        }
    }

    fn repaint(&self) {
        unsafe {
            InvalidateRect(self.hwnd, ptr::null(), 0);
        }
    }

    fn paint(&self, hdc: HDC) {
        let l = &self.layout;
        let state = self.overlay_state();

        // Background
        fill_solid_rect(hdc, RECT::new(0, 0, l.client_w, l.client_h), COL_BG);

        // Header
        self.paint_header(hdc, state);

        // Board shadow + white board card
        let shadow = RECT::new(
            l.board.left - l.s(1),
            l.board.top + l.s(4),
            l.board.right + l.s(1),
            l.board.bottom + l.s(5),
        );
        draw_rounded_rect(hdc, shadow, l.s(10), COL_SHADOW, None);
        self.paint_board(hdc, state);

        // Right control panel
        self.paint_sidebar(hdc, state);

        // Toast / status bar
        self.paint_toast(hdc);

        // Overlay cards
        match state {
            OverlayState::Paused => self.paint_paused_overlay(hdc),
            OverlayState::Won => {
                self.paint_confetti(hdc);
                self.paint_won_overlay(hdc);
            }
            OverlayState::GameOver => self.paint_gameover_overlay(hdc),
            _ => {}
        }
    }

    fn paint_header(&self, hdc: HDC, state: OverlayState) {
        let l = &self.layout;

        // Title
        draw_text_rect(
            hdc,
            "SUDOKU",
            RECT::new(l.s(24), l.s(20), l.s(180), l.s(56)),
            self.fonts.title,
            COL_TEXT_DARK,
            DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_rect(
            hdc,
            "CLASSIC PUZZLE",
            RECT::new(l.s(26), l.s(52), l.s(180), l.s(70)),
            self.fonts.stat_label,
            COL_TEXT_MUTED,
            DT_VCENTER | DT_SINGLELINE,
        );

        // Difficulty pill track
        let track = RECT::new(l.s(180), l.s(24), l.s(434), l.s(68));
        draw_rounded_rect(hdc, track, l.s(10), rgb(228, 234, 243), None);

        for &(diff, rc) in &l.diff_rects {
            let active = self.game.difficulty == diff;
            let hovered = self.hovered == Some(HitTarget::Diff(diff));
            let (fill, text_col, font) = if active {
                (COL_SURFACE, COL_ACCENT, self.fonts.btn_bold)
            } else if hovered {
                (rgb(238, 242, 248), COL_TEXT_DARK, self.fonts.btn)
            } else {
                (rgb(228, 234, 243), COL_TEXT_MUTED, self.fonts.btn)
            };
            if active || hovered {
                draw_rounded_rect(hdc, rc, l.s(8), fill, None);
            }
            draw_text_rect(
                hdc,
                diff.label(),
                rc,
                font,
                text_col,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }

        // Mistakes pill
        let mistake_val = if self.game.mistake_limit_enabled {
            format!("{}/{}", self.game.mistakes, self.game.max_mistakes)
        } else {
            format!("{}", self.game.mistakes)
        };
        let mistake_col = if self.game.mistakes > 0 {
            COL_ERROR_TEXT
        } else {
            COL_TEXT_DARK
        };
        draw_rounded_rect(
            hdc,
            l.mistakes_pill,
            l.s(10),
            COL_SURFACE,
            Some((COL_BORDER, 1)),
        );
        draw_text_rect(
            hdc,
            "MISTAKES",
            RECT::new(l.mistakes_pill.left, l.mistakes_pill.top + l.s(5), l.mistakes_pill.right, l.mistakes_pill.top + l.s(20)),
            self.fonts.stat_label,
            COL_TEXT_MUTED,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_rect(
            hdc,
            &mistake_val,
            RECT::new(l.mistakes_pill.left, l.mistakes_pill.top + l.s(19), l.mistakes_pill.right, l.mistakes_pill.bottom - l.s(4)),
            self.fonts.stat_val,
            mistake_col,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        // Hints pill
        draw_rounded_rect(
            hdc,
            l.hints_pill,
            l.s(10),
            COL_SURFACE,
            Some((COL_BORDER, 1)),
        );
        draw_text_rect(
            hdc,
            "HINTS",
            RECT::new(l.hints_pill.left, l.hints_pill.top + l.s(5), l.hints_pill.right, l.hints_pill.top + l.s(20)),
            self.fonts.stat_label,
            COL_TEXT_MUTED,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_rect(
            hdc,
            &format!("{}", self.game.hints_used),
            RECT::new(l.hints_pill.left, l.hints_pill.top + l.s(19), l.hints_pill.right, l.hints_pill.bottom - l.s(4)),
            self.fonts.stat_val,
            COL_TEXT_DARK,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        // Timer + Pause pill
        let timer_hover = self.hovered == Some(HitTarget::PauseToggle);
        let timer_fill = if timer_hover {
            COL_ACCENT_SOFT
        } else {
            COL_SURFACE
        };
        let timer_border = if timer_hover {
            COL_ACCENT
        } else {
            COL_BORDER
        };
        draw_rounded_rect(
            hdc,
            l.timer_pill,
            l.s(10),
            timer_fill,
            Some((timer_border, 1)),
        );
        let secs = self.elapsed_duration().as_secs();
        let time_str = format!("{:02}:{:02}", secs / 60, secs % 60);
        draw_text_rect(
            hdc,
            "TIME",
            RECT::new(l.timer_pill.left + l.s(14), l.timer_pill.top + l.s(5), l.timer_pill.right - l.s(44), l.timer_pill.top + l.s(20)),
            self.fonts.stat_label,
            COL_TEXT_MUTED,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_rect(
            hdc,
            &time_str,
            RECT::new(l.timer_pill.left + l.s(14), l.timer_pill.top + l.s(19), l.timer_pill.right - l.s(44), l.timer_pill.bottom - l.s(4)),
            self.fonts.stat_val,
            COL_TEXT_DARK,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        // Pause / Play mini icon button on right side of timer pill
        let icon_cx = l.timer_pill.right - l.s(24);
        let icon_cy = (l.timer_pill.top + l.timer_pill.bottom) / 2;
        let badge_r = l.s(14);
        let badge_rect = RECT::new(icon_cx - badge_r, icon_cy - badge_r, icon_cx + badge_r, icon_cy + badge_r);
        let badge_bg = if state == OverlayState::Paused {
            COL_ACCENT
        } else {
            rgb(236, 241, 248)
        };
        draw_rounded_rect(hdc, badge_rect, l.s(7), badge_bg, None);

        if state == OverlayState::Paused {
            // Draw small play triangle using thin vertical scanlines (no extra GDI polygon boilerplate needed)
            let left = icon_cx - l.s(3);
            let h = l.s(6);
            for dx in 0..=l.s(7) {
                let half = (h * (l.s(7) - dx)) / l.s(7).max(1);
                draw_line(
                    hdc,
                    left + dx,
                    icon_cy - half,
                    left + dx,
                    icon_cy + half,
                    COL_SURFACE,
                    1,
                );
            }
        } else {
            // Draw two crisp pause bars
            let bar_w = l.s(3).max(2);
            let bar_h = l.s(11);
            fill_solid_rect(
                hdc,
                RECT::new(icon_cx - l.s(5), icon_cy - bar_h / 2, icon_cx - l.s(5) + bar_w, icon_cy + bar_h / 2),
                COL_TEXT_DARK,
            );
            fill_solid_rect(
                hdc,
                RECT::new(icon_cx + l.s(2), icon_cy - bar_h / 2, icon_cx + l.s(2) + bar_w, icon_cy + bar_h / 2),
                COL_TEXT_DARK,
            );
        }
    }

    fn paint_board(&self, hdc: HDC, state: OverlayState) {
        let l = &self.layout;
        let sel_val = self
            .selected
            .map(|(sr, sc)| self.game.board[sr][sc])
            .unwrap_or(0);

        // Draw cells
        for r in 0..9 {
            for c in 0..9 {
                let rc = l.cell_rect(r, c);
                let val = self.game.board[r][c];
                let is_sel = self.selected == Some((r, c)) && state == OverlayState::Playing;
                let is_peer = self.selected.map_or(false, |(sr, sc)| {
                    state == OverlayState::Playing
                        && (r == sr || c == sc || (r / 3 == sr / 3 && c / 3 == sc / 3))
                });
                let is_same = state == OverlayState::Playing
                    && sel_val != 0
                    && val == sel_val
                    && !is_sel;
                let is_wrong = self.game.is_wrong(r, c);
                let is_conflict = self.game.has_conflict(r, c) && !self.game.fixed[r][c];

                let mut bg = if is_sel && (is_wrong || is_conflict) {
                    COL_CELL_ERROR_SEL
                } else if is_wrong {
                    COL_CELL_ERROR
                } else if is_sel {
                    COL_CELL_SELECTED
                } else if is_same {
                    COL_CELL_SAME
                } else if is_peer {
                    COL_CELL_PEER
                } else if self.hovered == Some(HitTarget::Cell(r, c))
                    && state == OverlayState::Playing
                {
                    rgb(245, 249, 255)
                } else {
                    COL_SURFACE
                };

                // Flash animation
                if let Some((fr, fc, fcol, started)) = self.flash {
                    if fr == r && fc == c {
                        let t = 1.0 - (started.elapsed().as_secs_f32() / 0.36).clamp(0.0, 1.0);
                        bg = blend_color(bg, fcol, t * 0.85);
                    }
                }

                fill_solid_rect(hdc, rc, bg);

                if state == OverlayState::Paused {
                    continue;
                }

                if val != 0 {
                    let text_col = if is_wrong {
                        COL_ERROR_TEXT
                    } else if self.game.fixed[r][c] {
                        COL_TEXT_DARK
                    } else if self.game.hint_cells[r][c] {
                        COL_HINT_TEXT
                    } else {
                        COL_PLAYER_TEXT
                    };
                    draw_text_rect(
                        hdc,
                        &val.to_string(),
                        rc,
                        self.fonts.cell,
                        text_col,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                } else if self.game.notes[r][c] != 0 {
                    let sub_w = rc.width() / 3;
                    let sub_h = rc.height() / 3;
                    for d in 1..=9u8 {
                        if self.game.has_note(r, c, d) {
                            let nr = ((d - 1) / 3) as i32;
                            let nc = ((d - 1) % 3) as i32;
                            let nrc = RECT::new(
                                rc.left + nc * sub_w,
                                rc.top + nr * sub_h,
                                rc.left + (nc + 1) * sub_w,
                                rc.top + (nr + 1) * sub_h,
                            );
                            let highlight = sel_val == d && state == OverlayState::Playing;
                            draw_text_rect(
                                hdc,
                                &d.to_string(),
                                nrc,
                                if highlight {
                                    self.fonts.note_bold
                                } else {
                                    self.fonts.note
                                },
                                if highlight {
                                    COL_NOTE_ACTIVE
                                } else {
                                    COL_NOTE_TEXT
                                },
                                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            );
                        }
                    }
                }
            }
        }

        // Thin grid lines
        for i in 1..9 {
            if i % 3 == 0 {
                continue;
            }
            let x = l.board.left + i * l.cell;
            let y = l.board.top + i * l.cell;
            draw_line(hdc, x, l.board.top, x, l.board.bottom, COL_BORDER, 1);
            draw_line(hdc, l.board.left, y, l.board.right, y, COL_BORDER, 1);
        }

        // Thick 3x3 box borders
        let thick = l.s(2).max(2);
        for i in [3, 6] {
            let x = l.board.left + i * l.cell;
            let y = l.board.top + i * l.cell;
            draw_line(hdc, x, l.board.top, x, l.board.bottom, COL_BORDER_STRONG, thick);
            draw_line(hdc, l.board.left, y, l.board.right, y, COL_BORDER_STRONG, thick);
        }

        // Selected cell crisp focus ring
        if let Some((sr, sc)) = self.selected {
            if state == OverlayState::Playing {
                let rc = l.cell_rect(sr, sc);
                let ring = l.s(2).max(2);
                draw_line(hdc, rc.left + 1, rc.top + 1, rc.right - 1, rc.top + 1, COL_ACCENT, ring);
                draw_line(hdc, rc.left + 1, rc.bottom - 1, rc.right - 1, rc.bottom - 1, COL_ACCENT, ring);
                draw_line(hdc, rc.left + 1, rc.top + 1, rc.left + 1, rc.bottom - 1, COL_ACCENT, ring);
                draw_line(hdc, rc.right - 1, rc.top + 1, rc.right - 1, rc.bottom - 1, COL_ACCENT, ring);
            }
        }

        // Outer border
        let outer = thick;
        draw_line(hdc, l.board.left, l.board.top, l.board.right, l.board.top, COL_BORDER_STRONG, outer);
        draw_line(hdc, l.board.left, l.board.bottom, l.board.right, l.board.bottom, COL_BORDER_STRONG, outer);
        draw_line(hdc, l.board.left, l.board.top, l.board.left, l.board.bottom, COL_BORDER_STRONG, outer);
        draw_line(hdc, l.board.right, l.board.top, l.board.right, l.board.bottom, COL_BORDER_STRONG, outer);
    }

    fn paint_sidebar(&self, hdc: HDC, state: OverlayState) {
        let l = &self.layout;
        let interactive = state == OverlayState::Playing;

        // Top action toolbar: Undo, Erase, Notes, Hint
        self.paint_action_btn(
            hdc,
            l.btn_undo,
            "\u{21A9}",
            "Undo",
            false,
            interactive && self.hovered == Some(HitTarget::Undo),
            interactive && self.game.can_undo(),
        );
        self.paint_action_btn(
            hdc,
            l.btn_erase,
            "\u{00D7}",
            "Erase",
            false,
            interactive && self.hovered == Some(HitTarget::Erase),
            interactive,
        );
        self.paint_action_btn(
            hdc,
            l.btn_notes,
            if self.notes_mode { "ON" } else { "OFF" },
            "Notes",
            self.notes_mode,
            interactive && self.hovered == Some(HitTarget::NotesToggle),
            interactive,
        );
        self.paint_action_btn(
            hdc,
            l.btn_hint,
            "?",
            "Hint",
            false,
            interactive && self.hovered == Some(HitTarget::Hint),
            interactive,
        );

        // 3x3 Number Pad
        for d in 1..=9u8 {
            let rc = l.numpad[(d - 1) as usize];
            let count = self.game.correct_count_of(d);
            let remaining = 9usize.saturating_sub(count);
            let done = remaining == 0;
            let hovered = interactive && self.hovered == Some(HitTarget::Digit(d));

            let (fill, border, num_col, sub_col) = if done {
                (rgb(235, 240, 247), rgb(222, 228, 238), COL_TEXT_SOFT, COL_TEXT_SOFT)
            } else if hovered && self.notes_mode {
                (rgb(238, 242, 255), COL_NOTES_ON_BG, COL_NOTES_ON_BG, COL_NOTES_ON_BG)
            } else if hovered {
                (COL_ACCENT_SOFT, COL_ACCENT, COL_ACCENT, COL_ACCENT)
            } else if self.notes_mode {
                (COL_SURFACE, rgb(199, 210, 254), COL_NOTES_ON_BG, COL_TEXT_MUTED)
            } else {
                (COL_SURFACE, COL_BORDER, COL_ACCENT, COL_TEXT_MUTED)
            };

            draw_rounded_rect(hdc, rc, l.s(12), fill, Some((border, 1)));
            draw_text_rect(
                hdc,
                &d.to_string(),
                RECT::new(rc.left, rc.top + l.s(4), rc.right, rc.bottom - l.s(18)),
                self.fonts.numpad,
                num_col,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            let sub = if done {
                "done".to_string()
            } else {
                format!("{remaining} left")
            };
            draw_text_rect(
                hdc,
                &sub,
                RECT::new(rc.left, rc.bottom - l.s(22), rc.right, rc.bottom - l.s(4)),
                self.fonts.numpad_sub,
                sub_col,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }

        // Utility buttons: Check & Solve
        self.paint_secondary_btn(
            hdc,
            l.btn_check,
            "Check Board",
            interactive && self.hovered == Some(HitTarget::Check),
            interactive,
        );
        self.paint_secondary_btn(
            hdc,
            l.btn_solve,
            "Solve Puzzle",
            interactive && self.hovered == Some(HitTarget::Solve),
            interactive,
        );

        // Primary New Game button
        let new_hover = self.hovered == Some(HitTarget::NewGame);
        draw_rounded_rect(
            hdc,
            l.btn_new,
            l.s(12),
            if new_hover {
                COL_ACCENT_HOVER
            } else {
                COL_ACCENT
            },
            None,
        );
        draw_text_rect(
            hdc,
            "New Game",
            l.btn_new,
            self.fonts.btn_bold,
            COL_SURFACE,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        // Keyboard shortcuts hint box
        draw_rounded_rect(
            hdc,
            l.shortcuts_card,
            l.s(10),
            rgb(234, 239, 246),
            None,
        );
        draw_text_rect(
            hdc,
            "Arrows/Click: Move  |  1-9: Fill  |  N: Notes",
            RECT::new(l.shortcuts_card.left, l.shortcuts_card.top + l.s(6), l.shortcuts_card.right, l.shortcuts_card.top + l.s(24)),
            self.fonts.tiny,
            COL_TEXT_MUTED,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_rect(
            hdc,
            "Del: Erase  |  H: Hint  |  Ctrl+Z: Undo  |  P: Pause",
            RECT::new(l.shortcuts_card.left, l.shortcuts_card.top + l.s(23), l.shortcuts_card.right, l.shortcuts_card.bottom - l.s(6)),
            self.fonts.tiny,
            COL_TEXT_MUTED,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }

    fn paint_action_btn(
        &self,
        hdc: HDC,
        rc: RECT,
        glyph: &str,
        label: &str,
        active: bool,
        hovered: bool,
        enabled: bool,
    ) {
        let l = &self.layout;
        let (fill, border, fg) = if active {
            (
                if hovered {
                    COL_NOTES_ON_HOVER
                } else {
                    COL_NOTES_ON_BG
                },
                COL_NOTES_ON_BG,
                COL_SURFACE,
            )
        } else if !enabled {
            (rgb(237, 241, 247), COL_BORDER, COL_TEXT_SOFT)
        } else if hovered {
            (COL_ACCENT_SOFT, COL_ACCENT, COL_ACCENT)
        } else {
            (COL_SURFACE, COL_BORDER, COL_TEXT_DARK)
        };

        draw_rounded_rect(hdc, rc, l.s(11), fill, Some((border, 1)));
        draw_text_rect(
            hdc,
            glyph,
            RECT::new(rc.left, rc.top + l.s(8), rc.right, rc.top + l.s(34)),
            self.fonts.btn_bold,
            fg,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_rect(
            hdc,
            label,
            RECT::new(rc.left, rc.bottom - l.s(24), rc.right, rc.bottom - l.s(6)),
            self.fonts.small,
            if active {
                COL_SURFACE
            } else if enabled {
                COL_TEXT_MUTED
            } else {
                COL_TEXT_SOFT
            },
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }

    fn paint_secondary_btn(&self, hdc: HDC, rc: RECT, label: &str, hovered: bool, enabled: bool) {
        let l = &self.layout;
        let (fill, border, fg) = if !enabled {
            (rgb(237, 241, 247), COL_BORDER, COL_TEXT_SOFT)
        } else if hovered {
            (COL_ACCENT_SOFT, COL_ACCENT, COL_ACCENT)
        } else {
            (COL_SURFACE, COL_BORDER, COL_TEXT_DARK)
        };
        draw_rounded_rect(hdc, rc, l.s(10), fill, Some((border, 1)));
        draw_text_rect(
            hdc,
            label,
            rc,
            self.fonts.btn,
            fg,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }

    fn paint_toast(&self, hdc: HDC) {
        let l = &self.layout;
        if let Some(toast) = &self.toast {
            let (bg, fg) = match toast.kind {
                ToastKind::Info => (rgb(232, 238, 247), COL_TEXT_DARK),
                ToastKind::Success => (COL_SUCCESS_BG, COL_SUCCESS_TEXT),
                ToastKind::Error => (COL_DANGER_SOFT, COL_DANGER_TEXT),
            };
            draw_rounded_rect(hdc, l.toast_rect, l.s(6), bg, None);
            draw_text_rect(
                hdc,
                &toast.text,
                l.toast_rect,
                self.fonts.small,
                fg,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        } else {
            draw_text_rect(
                hdc,
                "Tip: Right-click any cell to erase it quickly, or hold Shift + 1-9 for pencil notes.",
                l.toast_rect,
                self.fonts.tiny,
                COL_TEXT_SOFT,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
    }

    fn paint_paused_overlay(&self, hdc: HDC) {
        let l = &self.layout;
        fill_solid_rect(hdc, l.board.inset(l.s(2), l.s(2)), rgb(248, 250, 252));
        let card = l.overlay_card;
        draw_rounded_rect(hdc, card, l.s(16), COL_SURFACE, Some((COL_BORDER, 1)));
        draw_text_rect(
            hdc,
            "Game Paused",
            RECT::new(card.left, card.top + l.s(38), card.right, card.top + l.s(82)),
            self.fonts.overlay_title,
            COL_TEXT_DARK,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_rect(
            hdc,
            "Board is hidden while paused. Ready to continue?",
            RECT::new(card.left + l.s(20), card.top + l.s(92), card.right - l.s(20), card.top + l.s(124)),
            self.fonts.overlay_body,
            COL_TEXT_MUTED,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        let hovered = self.hovered == Some(HitTarget::OverlayPrimary);
        draw_rounded_rect(
            hdc,
            l.overlay_primary,
            l.s(10),
            if hovered { COL_ACCENT_HOVER } else { COL_ACCENT },
            None,
        );
        draw_text_rect(
            hdc,
            "Resume Game",
            l.overlay_primary,
            self.fonts.btn_bold,
            COL_SURFACE,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }

    fn paint_won_overlay(&self, hdc: HDC) {
        let l = &self.layout;
        let card = l.overlay_card;
        let shadow = RECT::new(card.left, card.top + l.s(6), card.right, card.bottom + l.s(6));
        draw_rounded_rect(hdc, shadow, l.s(16), rgb(200, 210, 224), None);
        draw_rounded_rect(hdc, card, l.s(16), COL_SURFACE, Some((COL_HINT_TEXT, 2)));

        draw_text_rect(
            hdc,
            "Puzzle Solved!",
            RECT::new(card.left, card.top + l.s(28), card.right, card.top + l.s(74)),
            self.fonts.overlay_title,
            COL_HINT_TEXT,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        let secs = self.elapsed_duration().as_secs();
        let summary = format!(
            "{}  |  Time {:02}:{:02}",
            self.game.difficulty.label(),
            secs / 60,
            secs % 60
        );
        let details = format!(
            "Mistakes: {}   ·   Hints: {}",
            self.game.mistakes, self.game.hints_used
        );
        draw_text_rect(
            hdc,
            &summary,
            RECT::new(card.left, card.top + l.s(82), card.right, card.top + l.s(110)),
            self.fonts.stat_val,
            COL_TEXT_DARK,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_rect(
            hdc,
            &details,
            RECT::new(card.left, card.top + l.s(112), card.right, card.top + l.s(140)),
            self.fonts.overlay_body,
            COL_TEXT_MUTED,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        let hovered = self.hovered == Some(HitTarget::OverlayPrimary);
        draw_rounded_rect(
            hdc,
            l.overlay_primary,
            l.s(10),
            if hovered { rgb(4, 120, 87) } else { COL_HINT_TEXT },
            None,
        );
        draw_text_rect(
            hdc,
            "Play Again",
            l.overlay_primary,
            self.fonts.btn_bold,
            COL_SURFACE,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }

    fn paint_gameover_overlay(&self, hdc: HDC) {
        let l = &self.layout;
        let card = l.overlay_card;
        let shadow = RECT::new(card.left, card.top + l.s(6), card.right, card.bottom + l.s(6));
        draw_rounded_rect(hdc, shadow, l.s(16), rgb(200, 210, 224), None);
        draw_rounded_rect(hdc, card, l.s(16), COL_SURFACE, Some((COL_ERROR_TEXT, 2)));

        draw_text_rect(
            hdc,
            "Game Over",
            RECT::new(card.left, card.top + l.s(30), card.right, card.top + l.s(76)),
            self.fonts.overlay_title,
            COL_ERROR_TEXT,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_rect(
            hdc,
            "You made 3 mistakes on this puzzle.",
            RECT::new(card.left + l.s(20), card.top + l.s(86), card.right - l.s(20), card.top + l.s(116)),
            self.fonts.overlay_body,
            COL_TEXT_DARK,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_rect(
            hdc,
            "Start a fresh board or keep playing without a limit.",
            RECT::new(card.left + l.s(20), card.top + l.s(114), card.right - l.s(20), card.top + l.s(144)),
            self.fonts.small,
            COL_TEXT_MUTED,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        let p_rect = l.game_over_primary_rect();
        let s_rect = l.game_over_secondary_rect();
        let p_hover = self.hovered == Some(HitTarget::OverlayPrimary);
        let s_hover = self.hovered == Some(HitTarget::OverlaySecondary);

        draw_rounded_rect(
            hdc,
            p_rect,
            l.s(10),
            if p_hover { COL_ACCENT_HOVER } else { COL_ACCENT },
            None,
        );
        draw_text_rect(
            hdc,
            "New Game",
            p_rect,
            self.fonts.btn_bold,
            COL_SURFACE,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        draw_rounded_rect(
            hdc,
            s_rect,
            l.s(10),
            if s_hover { COL_ACCENT_SOFT } else { COL_SURFACE },
            Some((if s_hover { COL_ACCENT } else { COL_BORDER }, 1)),
        );
        draw_text_rect(
            hdc,
            "Keep Playing",
            s_rect,
            self.fonts.btn_bold,
            COL_TEXT_DARK,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }

    fn paint_confetti(&self, hdc: HDC) {
        for p in &self.confetti {
            let x = p.x as i32;
            let y = p.y as i32;
            let w = p.size as i32;
            let h = (p.size * 0.65) as i32;
            fill_solid_rect(hdc, RECT::new(x, y, x + w, y + h.max(3)), p.color);
        }
    }
}

fn find_first_empty(game: &Game) -> Option<(usize, usize)> {
    for r in 0..9 {
        for c in 0..9 {
            if !game.fixed[r][c] {
                return Some((r, c));
            }
        }
    }
    None
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let app_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;

    if msg == WM_DESTROY {
        KillTimer(hwnd, TIMER_ID);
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

            // Double-buffered painting to avoid flicker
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
                let cursor = if app.hovered.is_some() {
                    app.cursor_hand
                } else {
                    app.cursor_arrow
                };
                SetCursor(cursor);
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let (x, y) = lparam_point(lparam);
            app.handle_mouse_move(x, y);
            0
        }
        WM_MOUSELEAVE => {
            app.handle_mouse_leave();
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_point(lparam);
            app.handle_click(x, y);
            0
        }
        WM_RBUTTONDOWN => {
            let (x, y) = lparam_point(lparam);
            app.handle_right_click(x, y);
            0
        }
        WM_KEYDOWN => {
            app.handle_key(wparam);
            0
        }
        WM_TIMER => {
            if wparam == TIMER_ID {
                app.on_timer();
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run() {
    unsafe {
        SetProcessDPIAware();

        let h_instance = GetModuleHandleW(ptr::null());
        let screen_dc = GetDC(ptr::null_mut());
        let dpi = GetDeviceCaps(screen_dc, LOGPIXELSX).max(96);
        ReleaseDC(ptr::null_mut(), screen_dc);
        let scale = (dpi as f32 / 96.0).clamp(1.0, 2.5);

        let class_name = to_wide("RustSudokuGameWindow");
        let title = to_wide("Sudoku");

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

        let client_w = (LOGICAL_W as f32 * scale).round() as i32;
        let client_h = (LOGICAL_H as f32 * scale).round() as i32;
        let mut rect = RECT::new(0, 0, client_w, client_h);
        AdjustWindowRectEx(&mut rect, WS_GAME_WINDOW, 0, 0);

        let win_w = rect.width();
        let win_h = rect.height();
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let pos_x = ((screen_w - win_w) / 2).max(0);
        let pos_y = ((screen_h - win_h) / 2).max(0);

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_GAME_WINDOW,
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

        let app = Box::new(App::new(hwnd, scale));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(app) as isize);

        SetTimer(hwnd, TIMER_ID, 50, ptr::null());
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
