pub use env_var::{EnvVar, bool_env_var, env_var};
use std::sync::LazyLock;

/// Whether Lineloft is running in stateless mode.
/// When true, Lineloft will use in-memory databases instead of persistent storage.
pub static LINELOFT_STATELESS: LazyLock<bool> = bool_env_var!("LINELOFT_STATELESS");
