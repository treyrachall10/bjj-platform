use bjj_postgres::DatabaseUrl;

use super::{Reader, Secret};

const URL_KEY: &str = "BJJ_DATABASE_URL";
const DEFAULT_MAX_CONNECTIONS: u32 = 5;

/// PostgreSQL settings. The URL carries the password, so it is a [`Secret`], and it is parsed
/// here so the pool can be opened later without a failure path.
#[derive(Debug)]
pub struct DatabaseConfig {
    pub url: Secret<DatabaseUrl>,
    /// Pool size. Conservative default; pool tuning is deferred.
    pub max_connections: u32,
}

impl DatabaseConfig {
    pub(super) fn load(reader: &mut Reader<'_>) -> Option<Self> {
        let url = match reader.get(URL_KEY) {
            None => {
                reader.fail(URL_KEY, "is required and must be a PostgreSQL URL");
                None
            }
            Some(raw) => match DatabaseUrl::parse(&raw) {
                Ok(url) => Some(url),
                Err(_) => {
                    reader.fail(
                        URL_KEY,
                        "must be a valid PostgreSQL URL such as postgres://user:password@host:5432/database",
                    );
                    None
                }
            },
        };
        let max_connections =
            reader.positive_or("BJJ_DATABASE_MAX_CONNECTIONS", DEFAULT_MAX_CONNECTIONS);
        url.map(|url| Self {
            url: Secret::new(url),
            max_connections,
        })
    }
}
