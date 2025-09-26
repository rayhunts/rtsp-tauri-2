// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::Emitter;

mod rtsp_handler;

use rtsp_handler::rtsp_server;

fn main() {
    rtsp_server();
}
