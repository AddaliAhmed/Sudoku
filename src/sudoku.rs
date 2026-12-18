use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Difficulty {
    Easy,
    Medium,
    Hard,
}

impl Difficulty {
    pub fn label(self) -> &'static str {
        match self {
            Difficulty::Easy => "Easy",
            Difficulty::Medium => "Medium",
            Difficulty::Hard => "Hard",
        }
    }

    fn clues_target(self) -> usize {
        match self {
            Difficulty::Easy => 40,
            Difficulty::Medium => 32,
            Difficulty::Hard => 25,
        }
    }
}

/// Simple xorshift64 PRNG so we have zero external crate dependencies.
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn from_time() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self::new(nanos ^ 0xA076_1D64_78BD_642F)
    }

    pub fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    pub fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = (self.next_u64() as usize) % (i + 1);
            slice.swap(i, j);
        }
    }
}

pub type Grid = [[u8; 9]; 9];
pub type NotesGrid = [[u16; 9]; 9];

#[derive(Clone)]
struct Snapshot {
    board: Grid,
    notes: NotesGrid,
    hint_cells: [[bool; 9]; 9],
}

#[derive(Clone)]
pub struct Game {
    pub board: Grid,
    pub notes: NotesGrid,
    pub fixed: [[bool; 9]; 9],
    pub hint_cells: [[bool; 9]; 9],
    pub solution: Grid,
    pub difficulty: Difficulty,
    history: Vec<Snapshot>,
    pub hints_used: usize,
    pub mistakes: usize,
    pub max_mistakes: usize,
    pub mistake_limit_enabled: bool,
    pub moves: usize,
    pub solved_via_button: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PlaceOutcome {
    PlacedCorrect,
    PlacedWrong,
    NoteToggled,
    Unchanged,
    FixedCell,
    OutOfBounds,
}

impl Game {
    pub fn new(difficulty: Difficulty, rng: &mut Rng) -> Self {
        let solution = generate_full_board(rng);
        let board = carve_puzzle(&solution, difficulty.clues_target(), rng);
        let mut fixed = [[false; 9]; 9];
        for r in 0..9 {
            for c in 0..9 {
                fixed[r][c] = board[r][c] != 0;
            }
        }
        Self {
            board,
            notes: [[0u16; 9]; 9],
            fixed,
            hint_cells: [[false; 9]; 9],
            solution,
            difficulty,
            history: Vec::new(),
            hints_used: 0,
            mistakes: 0,
            max_mistakes: 3,
            mistake_limit_enabled: true,
            moves: 0,
            solved_via_button: false,
        }
    }

    fn push_snapshot(&mut self) {
        self.history.push(Snapshot {
            board: self.board,
            notes: self.notes,
            hint_cells: self.hint_cells,
        });
    }

    pub fn set_cell(&mut self, row: usize, col: usize, val: u8) -> PlaceOutcome {
        if row >= 9 || col >= 9 || val > 9 {
            return PlaceOutcome::OutOfBounds;
        }
        if self.fixed[row][col] {
            return PlaceOutcome::FixedCell;
        }
        if val == 0 {
            if self.board[row][col] == 0 && self.notes[row][col] == 0 {
                return PlaceOutcome::Unchanged;
            }
            self.push_snapshot();
            if self.board[row][col] != 0 {
                self.board[row][col] = 0;
                self.hint_cells[row][col] = false;
            } else {
                self.notes[row][col] = 0;
            }
            self.moves += 1;
            return PlaceOutcome::PlacedCorrect;
        }

        if self.board[row][col] == val {
            return PlaceOutcome::Unchanged;
        }

        self.push_snapshot();
        self.board[row][col] = val;
        self.notes[row][col] = 0;
        self.hint_cells[row][col] = false;
        self.moves += 1;

        if self.solution[row][col] == val {
            self.clear_peer_notes(row, col, val);
            PlaceOutcome::PlacedCorrect
        } else {
            self.mistakes += 1;
            PlaceOutcome::PlacedWrong
        }
    }

    pub fn toggle_note(&mut self, row: usize, col: usize, val: u8) -> PlaceOutcome {
        if row >= 9 || col >= 9 || !(1..=9).contains(&val) {
            return PlaceOutcome::OutOfBounds;
        }
        if self.fixed[row][col] || self.board[row][col] != 0 {
            return PlaceOutcome::FixedCell;
        }
        self.push_snapshot();
        let bit = 1u16 << val;
        self.notes[row][col] ^= bit;
        PlaceOutcome::NoteToggled
    }

    fn clear_peer_notes(&mut self, row: usize, col: usize, val: u8) {
        let mask = !(1u16 << val);
        for i in 0..9 {
            self.notes[row][i] &= mask;
            self.notes[i][col] &= mask;
        }
        let br = (row / 3) * 3;
        let bc = (col / 3) * 3;
        for r in br..br + 3 {
            for c in bc..bc + 3 {
                self.notes[r][c] &= mask;
            }
        }
    }

    pub fn has_note(&self, row: usize, col: usize, val: u8) -> bool {
        (self.notes[row][col] & (1u16 << val)) != 0
    }

    pub fn undo(&mut self) -> bool {
        if let Some(snap) = self.history.pop() {
            self.board = snap.board;
            self.notes = snap.notes;
            self.hint_cells = snap.hint_cells;
            true
        } else {
            false
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn give_hint(
        &mut self,
        preferred: Option<(usize, usize)>,
        rng: &mut Rng,
    ) -> Option<(usize, usize, u8)> {
        let target = if let Some((r, c)) = preferred {
            if r < 9 && c < 9 && !self.fixed[r][c] && self.board[r][c] != self.solution[r][c] {
                Some((r, c))
            } else {
                None
            }
        } else {
            None
        };

        let (r, c) = if let Some(pos) = target {
            pos
        } else {
            let mut candidates = Vec::new();
            for r in 0..9 {
                for c in 0..9 {
                    if !self.fixed[r][c] && self.board[r][c] != self.solution[r][c] {
                        candidates.push((r, c));
                    }
                }
            }
            if candidates.is_empty() {
                return None;
            }
            rng.shuffle(&mut candidates);
            candidates[0]
        };

        self.push_snapshot();
        let val = self.solution[r][c];
        self.board[r][c] = val;
        self.notes[r][c] = 0;
        self.hint_cells[r][c] = true;
        self.clear_peer_notes(r, c, val);
        self.hints_used += 1;
        Some((r, c, val))
    }

    pub fn reveal_solution(&mut self) {
        self.push_snapshot();
        self.board = self.solution;
        self.notes = [[0u16; 9]; 9];
        self.solved_via_button = true;
    }

    pub fn count_mistakes_on_board(&self) -> usize {
        let mut count = 0;
        for r in 0..9 {
            for c in 0..9 {
                let v = self.board[r][c];
                if v != 0 && v != self.solution[r][c] {
                    count += 1;
                }
            }
        }
        count
    }

    pub fn is_wrong(&self, row: usize, col: usize) -> bool {
        let v = self.board[row][col];
        v != 0 && !self.fixed[row][col] && v != self.solution[row][col]
    }

    pub fn is_game_over(&self) -> bool {
        self.mistake_limit_enabled && self.mistakes >= self.max_mistakes && !self.is_solved()
    }

    pub fn empty_cells(&self) -> usize {
        let mut count = 0;
        for r in 0..9 {
            for c in 0..9 {
                if self.board[r][c] == 0 {
                    count += 1;
                }
            }
        }
        count
    }

    /// Returns how many times `val` (1..=9) is correctly placed on the board.
    pub fn correct_count_of(&self, val: u8) -> usize {
        let mut count = 0;
        for r in 0..9 {
            for c in 0..9 {
                if self.board[r][c] == val && self.solution[r][c] == val {
                    count += 1;
                }
            }
        }
        count
    }

    pub fn is_solved(&self) -> bool {
        self.board == self.solution
    }

    pub fn has_conflict(&self, row: usize, col: usize) -> bool {
        let val = self.board[row][col];
        if val == 0 {
            return false;
        }
        for i in 0..9 {
            if i != col && self.board[row][i] == val {
                return true;
            }
            if i != row && self.board[i][col] == val {
                return true;
            }
        }
        let br = (row / 3) * 3;
        let bc = (col / 3) * 3;
        for r in br..br + 3 {
            for c in bc..bc + 3 {
                if (r != row || c != col) && self.board[r][c] == val {
                    return true;
                }
            }
        }
        false
    }
}

pub fn is_valid_placement(grid: &Grid, row: usize, col: usize, val: u8) -> bool {
    for i in 0..9 {
        if grid[row][i] == val || grid[i][col] == val {
            return false;
        }
    }
    let br = (row / 3) * 3;
    let bc = (col / 3) * 3;
    for r in br..br + 3 {
        for c in bc..bc + 3 {
            if grid[r][c] == val {
                return false;
            }
        }
    }
    true
}

fn find_best_empty(grid: &Grid) -> Option<(usize, usize, Vec<u8>)> {
    let mut best: Option<(usize, usize, Vec<u8>)> = None;
    for r in 0..9 {
        for c in 0..9 {
            if grid[r][c] == 0 {
                let mut opts = Vec::with_capacity(9);
                for v in 1..=9 {
                    if is_valid_placement(grid, r, c, v) {
                        opts.push(v);
                    }
                }
                if opts.is_empty() {
                    return Some((r, c, opts));
                }
                if best.as_ref().map_or(true, |b| opts.len() < b.2.len()) {
                    let len = opts.len();
                    best = Some((r, c, opts));
                    if len == 1 {
                        return best;
                    }
                }
            }
        }
    }
    best
}

pub fn generate_full_board(rng: &mut Rng) -> Grid {
    let mut grid = [[0u8; 9]; 9];
    fill_board(&mut grid, rng);
    grid
}

fn fill_board(grid: &mut Grid, rng: &mut Rng) -> bool {
    let Some((r, c, mut opts)) = find_best_empty(grid) else {
        return true;
    };
    if opts.is_empty() {
        return false;
    }
    rng.shuffle(&mut opts);
    for v in opts {
        grid[r][c] = v;
        if fill_board(grid, rng) {
            return true;
        }
        grid[r][c] = 0;
    }
    false
}

/// Counts solutions up to `limit` (pass 2 to check uniqueness).
pub fn count_solutions(grid: &mut Grid, limit: usize) -> usize {
    let Some((r, c, opts)) = find_best_empty(grid) else {
        return 1;
    };
    if opts.is_empty() {
        return 0;
    }
    let mut total = 0;
    for v in opts {
        grid[r][c] = v;
        total += count_solutions(grid, limit - total);
        grid[r][c] = 0;
        if total >= limit {
            return total;
        }
    }
    total
}

fn carve_puzzle(solution: &Grid, target_clues: usize, rng: &mut Rng) -> Grid {
    let mut puzzle = *solution;
    let mut cells: Vec<(usize, usize)> = Vec::with_capacity(81);
    for r in 0..9 {
        for c in 0..9 {
            cells.push((r, c));
        }
    }
    rng.shuffle(&mut cells);

    let mut clues = 81;
    for (r, c) in cells {
        if clues <= target_clues {
            break;
        }
        let backup = puzzle[r][c];
        puzzle[r][c] = 0;
        let mut test = puzzle;
        if count_solutions(&mut test, 2) == 1 {
            clues -= 1;
        } else {
            puzzle[r][c] = backup;
        }
    }
    puzzle
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_unique_puzzle() {
        let mut rng = Rng::new(42);
        let game = Game::new(Difficulty::Medium, &mut rng);

        for r in 0..9 {
            for c in 0..9 {
                let v = game.solution[r][c];
                assert!((1..=9).contains(&v));
                let mut check = game.solution;
                check[r][c] = 0;
                assert!(is_valid_placement(&check, r, c, v));
            }
        }

        let mut test_board = game.board;
        assert_eq!(count_solutions(&mut test_board, 2), 1);
    }

    #[test]
    fn undo_restores_previous_value_and_notes() {
        let mut rng = Rng::new(123);
        let mut game = Game::new(Difficulty::Easy, &mut rng);
        let (r, c) = (0..9)
            .flat_map(|r| (0..9).map(move |c| (r, c)))
            .find(|&(r, c)| !game.fixed[r][c])
            .expect("puzzle should have at least one empty cell");

        assert_eq!(game.board[r][c], 0);
        assert_eq!(game.toggle_note(r, c, 4), PlaceOutcome::NoteToggled);
        assert!(game.has_note(r, c, 4));

        game.set_cell(r, c, 5);
        assert_eq!(game.board[r][c], 5);
        assert!(!game.has_note(r, c, 4));

        assert!(game.undo());
        assert_eq!(game.board[r][c], 0);
        assert!(game.has_note(r, c, 4));
    }

    #[test]
    fn correct_placement_clears_peer_notes() {
        let mut rng = Rng::new(77);
        let mut game = Game::new(Difficulty::Easy, &mut rng);
        let empties: Vec<(usize, usize)> = (0..9)
            .flat_map(|r| (0..9).map(move |c| (r, c)))
            .filter(|&(r, c)| !game.fixed[r][c])
            .collect();

        let (r1, c1) = empties[0];
        let val = game.solution[r1][c1];
        if let Some(&(r2, c2)) = empties
            .iter()
            .find(|&&(r, c)| (r, c) != (r1, c1) && (r == r1 || c == c1 || (r / 3 == r1 / 3 && c / 3 == c1 / 3)))
        {
            game.toggle_note(r2, c2, val);
            assert!(game.has_note(r2, c2, val));
            assert_eq!(game.set_cell(r1, c1, val), PlaceOutcome::PlacedCorrect);
            assert!(!game.has_note(r2, c2, val));
        }
    }

    #[test]
    fn hint_fills_solution_and_tracks_count() {
        let mut rng = Rng::new(99);
        let mut game = Game::new(Difficulty::Easy, &mut rng);
        let (r, c, v) = game.give_hint(None, &mut rng).expect("should give hint");
        assert_eq!(game.board[r][c], v);
        assert_eq!(game.solution[r][c], v);
        assert!(game.hint_cells[r][c]);
        assert_eq!(game.hints_used, 1);
    }
}
