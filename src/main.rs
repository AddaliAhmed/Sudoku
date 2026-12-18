#![cfg_attr(not(test), windows_subsystem = "windows")]

mod gui;
mod sudoku;
mod win32;

fn main() {
    gui::run();
}
