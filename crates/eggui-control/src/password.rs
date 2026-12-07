//! Argon2id password hashing for the control plane.
//!
//! The parameters are the OWASP-recommended Argon2id profile and are written
//! into every stored hash, so a later parameter change does not invalidate
//! existing hashes.

use argon2::password_hash::{SaltString, rand_core::OsRng};
use argon2::{
    Algorithm, Argon2, ParamsBuilder, PasswordHash, PasswordHasher, PasswordVerifier, Version,
};

use crate::ControlError;

/// Memory cost in KiB. 19 MiB is the OWASP Argon2id recommendation.
const MEMORY_KIB: u32 = 19_456;
/// Time cost. Two passes over memory.
const TIME_COST: u32 = 2;
/// Parallelism. One lane keeps the login path cheap on a small host.
const PARALLELISM: u32 = 1;

fn argon2id() -> Result<Argon2<'static>, ControlError> {
    let params = ParamsBuilder::new()
        .m_cost(MEMORY_KIB)
        .t_cost(TIME_COST)
        .p_cost(PARALLELISM)
        .build()
        .map_err(|error| ControlError(format!("Password parameters are invalid: {error}")))?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

/// Hash a password with a fresh random salt. The result is a PHC string that
/// carries its own algorithm, parameters and salt.
pub fn hash_password(plain: &str) -> Result<String, ControlError> {
    let salt = SaltString::generate(&mut OsRng);
    argon2id()?
        .hash_password(plain.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|error| ControlError(format!("Password hashing failed: {error}")))
}

/// Verify a password against a stored PHC hash. A malformed hash is a
/// mismatch, never an error, so a corrupt row cannot crash a login.
pub fn verify_password(hash: &str, plain: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    argon2id().is_ok_and(|hasher| hasher.verify_password(plain.as_bytes(), &parsed).is_ok())
}

/// A hash of a value no account can present. It is compared against when the
/// requested username does not exist so an unknown user costs the same as a
/// known one.
pub fn dummy_hash() -> &'static str {
    static DUMMY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DUMMY.get_or_init(|| {
        hash_password("eggui-control-dummy-password").unwrap_or_else(|_| String::new())
    })
}
