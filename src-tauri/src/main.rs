// No Windows, esconde a janela de terminal na versão de release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    jambo_talk_lib::run()
}
