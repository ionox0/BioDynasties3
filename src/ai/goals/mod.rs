//! AI goals — what the AI has decided to do, separate from doing it.
//!
//! ```text
//! strategy systems (read-only) ──► GoalQueue ──► goal_executor (events only)
//! ```
//!
//! The executor turns goals into the same events player input uses, so gathering,
//! movement, production and combat don't know who gave an order. The queue is
//! emptied every frame, so stale goals never accumulate.
//!
//! To add a goal: add a `UnifiedGoal` variant, push it from a system in `strategy/`,
//! and handle it in `goal_executor`.

pub mod types;
mod executors;

pub use executors::goal_executor;
