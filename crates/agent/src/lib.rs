//! Circus build agent.
//!
//! A long-running daemon on each build host. Dials the queue-runner over
//! capnp-rpc, registers, and serves the `Builder` capability the runner
//! uses to push build assignments.
//!
//! Layout:
//! - [`config`]  CLI + on-disk TOML
//! - [`session`] capnp-rpc bootstrap, register, heartbeat loop
//! - [`build`]   one-shot nix build runner + log streaming
//! - [`effect`]  post-build effect execution and local secret resolution
//! - [`psi`]     /proc/pressure parser
//! - [`tls`]     rustls connector builder

pub mod build;
pub mod cli;
pub mod config;
pub mod drv_sink;
pub mod effect;
pub mod local_effect;
mod process;
pub mod psi;
pub mod sandbox;
pub mod session;
pub mod store_upload;
pub mod tls;
pub mod upload;
