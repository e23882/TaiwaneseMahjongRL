//! 在本機網頁觀看對局。
//!
//! 觀看的每一局都能由 `HandId` 完整重現，不需保存；真人下場的對局存在 `runs/play`。

pub mod finder;
pub mod live;
pub mod narrate;
pub mod opponents;
pub mod play;
pub mod replay;
pub mod rig;
pub mod routes;
pub mod simulate;
pub mod training;
