//! O que o Jambo Talk pede ao Windows, fora som e imagem: a tecla de falar, as fotos, o
//! ícone perto do relógio, a atualização, os registros e a garantia de um app só por PC. Não conhece as regras nem as telas.

#![cfg(windows)]

pub mod adapters;
pub mod crash;
pub mod diagnostics;
pub mod keys;
pub mod logs;
pub mod only_one;
pub mod photo;
pub mod shell;
pub mod tray;
pub mod update;
pub mod usage;

/// Texto pro Windows: UTF-16 com zero no fim.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
