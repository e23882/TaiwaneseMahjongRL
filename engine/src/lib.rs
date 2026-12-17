//! 台灣 16 張麻將規則引擎。
//!
//! 狀態不可變：每個動作都回傳新的狀態，原本的狀態不受影響。

pub mod bots;
pub mod claims;
pub mod features;
pub mod game;
pub mod hand;
pub mod match_state;
pub mod meld;
pub mod observation;
pub mod rules;
pub mod scoring;
mod tables;
pub mod tiles;
