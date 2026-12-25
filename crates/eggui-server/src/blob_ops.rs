//! Server-side attachment-object operations.
//!
//! These helpers keep metadata in the control plane and bytes behind the
//! backend-neutral blob store. HTTP handlers and CLI surfaces are wired by the
//! server entry point.

#![allow(dead_code)]

pub mod backup;
pub mod cache;
pub mod doctor;
pub mod gc;
pub mod migrate;
pub mod pending;

#[cfg(test)]
mod gate;

use eggui_control::{ControlError, ControlStore};

/// Server-setting prefix for an account's selected attachment backend.
pub const ATTACHMENT_BACKEND_SETTING_PREFIX: &str = "attachment_backend/";

/// The backend-setting key for one account.
pub fn backend_setting_key(account_id: &str) -> String {
    format!("{ATTACHMENT_BACKEND_SETTING_PREFIX}{account_id}")
}

/// Return an account's selected backend, defaulting to the shipped local store.
pub async fn account_backend(
    control: &ControlStore,
    account_id: &str,
) -> Result<String, ControlError> {
    Ok(control
        .server_setting(&backend_setting_key(account_id))
        .await?
        .unwrap_or_else(|| "local".to_owned()))
}
