use std::fmt;

/// A value that must never appear in logs, error messages or `Debug` output.
///
/// Every secret configuration value (database URL, exporter headers, ...) is held in this type.
pub struct Secret<T>(T);

impl<T> Secret<T> {
    pub fn new(value: T) -> Self {
        Self(value)
    }

    /// Returns the secret value. Call only where the value is actually consumed.
    pub fn expose(&self) -> &T {
        &self.0
    }
}

impl<T> fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

impl<T> fmt::Display for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

#[cfg(test)]
mod tests {
    use super::Secret;

    #[test]
    fn debug_and_display_never_contain_the_value() {
        let secret = Secret::new("postgres://user:hunter2@host/db".to_owned());

        assert!(!format!("{secret:?}").contains("hunter2"));
        assert!(!format!("{secret}").contains("hunter2"));
        assert_eq!(secret.expose(), "postgres://user:hunter2@host/db");
    }

    #[test]
    fn redaction_holds_when_nested() {
        #[derive(Debug)]
        #[allow(dead_code)]
        struct Holder {
            url: Secret<String>,
        }
        let holder = Holder {
            url: Secret::new("hunter2".to_owned()),
        };

        assert!(!format!("{holder:?}").contains("hunter2"));
        assert!(!format!("{holder:#?}").contains("hunter2"));
    }
}
