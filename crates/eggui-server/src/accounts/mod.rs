//! Hosting H002: the account boundary.
//!
//! The control plane holds identity; the account runtime holds content. A
//! request never names an account: the session names it and the account's
//! data root is the only place its content lives.

pub mod adoption;
pub mod paths;
pub mod registry;
pub mod runtime;

#[cfg(test)]
mod isolation;
#[cfg(test)]
mod leak_matrix;
pub use adoption::adopt_legacy_data;
pub use paths::AccountError;
pub use registry::{AccountRegistry, ActiveAccount};
pub use runtime::AccountRuntime;
