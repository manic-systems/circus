//! Common types and utilities for CI

pub mod alerts;
pub mod audit;
pub mod crypto;
pub mod database;
pub mod db;
pub mod error;
pub mod gc_roots;
pub mod gerrit;
pub mod github_app;
pub mod glob;
pub mod jwt;
pub mod log_storage;
pub mod migrate;
pub mod migrate_cli;
pub mod models;
pub mod narinfo_signing;
pub mod pg_notify;
pub mod psi;
pub mod repo;
pub mod repository;
pub mod systems;

pub mod bootstrap;
pub mod roles;
pub mod service_heartbeat;
pub mod validate;
pub mod validation;
pub mod version;

pub use circus_logs::{TracingConfig, init_tracing};
pub use circus_types::{
  AuthKind,
  ForgeType,
  GlobalRole,
  InputType,
  NotificationType,
  ProjectRole,
};
pub use crypto::install_crypto_provider;
pub use database::*;
pub use db::{
  DbClient,
  DbTransaction,
  GenericClient,
  PgPool,
  build_pool,
  is_unique_violation,
};
pub use error::*;
pub use migrate::*;
pub use models::*;
pub use validate::Validate;
pub use validation::*;
