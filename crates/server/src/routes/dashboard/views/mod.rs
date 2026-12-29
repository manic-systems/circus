//! Topcoat views for each dashboard area.

#![expect(
  clippy::empty_enums,
  reason = "Topcoat's path_param! generates empty enums as type markers"
)]

pub mod account;
pub mod admin;
pub mod builds;
pub mod evaluations;
pub mod metrics;
pub mod misc;
pub mod project;
pub mod projects;
pub mod users;
