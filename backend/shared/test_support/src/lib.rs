//! Shared test helpers for the backend workspace.
//!
//! Database tests call [`database_url`]. When `BJJ_DATABASE_URL` is absent the test prints a
//! skip message and returns, unless `REQUIRE_DB_TESTS=1`, in which case the helper panics so
//! the test fails instead of passing silently.

/// Development Compose URL documented in `docs/TESTING.md`. Tests still read the real
/// environment; this constant is only the documented default.
pub const COMPOSE_DATABASE_URL: &str =
    "postgres://bjj_dev:bjj_dev_password_not_a_secret@127.0.0.1:5432/bjj";

const URL_VAR: &str = "BJJ_DATABASE_URL";
const REQUIRE_VAR: &str = "REQUIRE_DB_TESTS";

/// Outcome of resolving the database-test environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DatabaseTestEnv {
    /// A non-empty `BJJ_DATABASE_URL` is available.
    Ready(String),
    /// The URL is absent and database tests are not required.
    Skip { message: String },
    /// The URL is absent and `REQUIRE_DB_TESTS=1`.
    Fail { message: String },
}

/// Resolves the database-test environment from explicit values, so the policy is unit-tested
/// without mutating the process environment.
pub fn resolve_database_test_env(
    database_url: Option<&str>,
    require_db_tests: Option<&str>,
) -> DatabaseTestEnv {
    if let Some(url) = database_url.map(str::trim).filter(|url| !url.is_empty()) {
        return DatabaseTestEnv::Ready(url.to_owned());
    }

    let required = require_db_tests.is_some_and(|value| value.trim() == "1");
    if required {
        DatabaseTestEnv::Fail {
            message: format!(
                "{REQUIRE_VAR}=1 but {URL_VAR} is not set; database tests cannot run. \
                 Start Compose PostgreSQL and export {URL_VAR}."
            ),
        }
    } else {
        DatabaseTestEnv::Skip {
            message: format!(
                "SKIPPED database test: {URL_VAR} is not set. Start Compose PostgreSQL \
                 (`docker compose up -d --wait`) and export {URL_VAR}, or set {REQUIRE_VAR}=1 \
                 to fail instead of skipping."
            ),
        }
    }
}

/// Returns the database URL for a test that needs PostgreSQL.
///
/// Prints a skip message and returns `None` when the URL is absent. Panics when
/// `REQUIRE_DB_TESTS=1` and the URL is absent.
#[allow(clippy::panic)] // failing the test is the required CI behaviour
pub fn database_url() -> Option<String> {
    match resolve_database_test_env(
        std::env::var(URL_VAR).ok().as_deref(),
        std::env::var(REQUIRE_VAR).ok().as_deref(),
    ) {
        DatabaseTestEnv::Ready(url) => Some(url),
        DatabaseTestEnv::Skip { message } => {
            eprintln!("{message}");
            None
        }
        DatabaseTestEnv::Fail { message } => panic!("{message}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_when_url_is_present() {
        assert_eq!(
            resolve_database_test_env(Some(COMPOSE_DATABASE_URL), None),
            DatabaseTestEnv::Ready(COMPOSE_DATABASE_URL.to_owned())
        );
    }

    #[test]
    fn skip_with_a_clear_message_when_url_is_absent() {
        let DatabaseTestEnv::Skip { message } = resolve_database_test_env(None, None) else {
            panic!("expected skip");
        };
        assert!(message.contains("SKIPPED database test"), "{message}");
        assert!(message.contains(URL_VAR), "{message}");
        assert!(message.contains(REQUIRE_VAR), "{message}");
    }

    #[test]
    fn empty_url_is_treated_as_absent() {
        assert!(matches!(
            resolve_database_test_env(Some("  "), Some("0")),
            DatabaseTestEnv::Skip { .. }
        ));
    }

    #[test]
    fn fail_when_url_is_absent_and_database_tests_are_required() {
        let DatabaseTestEnv::Fail { message } = resolve_database_test_env(None, Some("1")) else {
            panic!("expected fail");
        };
        assert!(message.contains("REQUIRE_DB_TESTS=1"), "{message}");
        assert!(message.contains(URL_VAR), "{message}");
    }
}
