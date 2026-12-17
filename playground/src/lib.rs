//! 在本機網頁觀看對局。
//!
//! 每一局都能由 `HandId` 完整重現，所以伺服器不保存任何狀態。

pub mod finder;
pub mod narrate;
pub mod replay;
pub mod rig;
pub mod routes;
pub mod simulate;
pub mod training;
