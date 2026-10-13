// Release builds detach the console so launching from Explorer does not flash a
// terminal. A debug build keeps it: without a console a Rust panic on Windows
// prints nowhere, and the process just exits 101 with no message — which is
// exactly how the first Windows run of this shell presented.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    vscodium_rust::app_main();
}