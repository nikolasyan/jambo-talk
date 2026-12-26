//! As telas: mostra o estado do `jambo-app` e devolve o que a pessoa fez. Sem regras aqui.

#![forbid(unsafe_code)]

pub mod art;
mod draft;
mod gpu;
mod jambos;
mod keys;
mod motion;
mod screens;
mod shards;
pub mod theme;
mod ui;
mod widgets;

pub use draft::{Change, GroupStep, OtherStep, Tab};
pub use gpu::{
    is_lost, on_lost,
    sprites::Photo,
    video::{Nv12, Packed, Plane, VideoSlot},
};
pub use ui::{
    Answer, Ask, Dialog, Local, Menu, Message, NameForm, Naming, Output, Person, PhotoTrouble,
    Select, SoundTrouble, Ui, Usage,
};
pub use widgets::{basket::Hand, Moving};
