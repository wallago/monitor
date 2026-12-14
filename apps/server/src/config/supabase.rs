use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::prelude::*;

/// Environment variable read for the secret key when no `key_file` is set.
const KEY_ENV: &str = "SUPABASE_SECRET_KEY";

/// A Supabase project's table the history is saved to.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SupabaseConfig {
    /// The project's URL: `https://<ref>.supabase.co`, or the local stack's
    /// (`just db-start`), `http://127.0.0.1:54321`.
    pub(crate) url: String,
    /// File holding the project's secret key; without it, the key comes from
    /// `$SUPABASE_SECRET_KEY`. Read at start, never logged.
    pub(crate) key_file: Option<PathBuf>,
    /// Table the history's samples go to; `supabase/migrations/` creates it.
    #[serde(default = "default_table")]
    pub(crate) table: String,
}

/// The table `supabase/migrations/` creates.
fn default_table() -> String {
    "monitor_samples".to_string()
}

impl SupabaseConfig {
    /// The secret key: the content of `key_file`, else `$SUPABASE_SECRET_KEY`.
    /// The local stack's is in `supabase status`.
    ///
    /// # Errors
    ///
    /// Returns an error if `key_file` can't be read, or if neither gives a key.
    pub(crate) fn secret_key(&self) -> Result<String> {
        let key = match &self.key_file {
            Some(path) => read_key(path)?,
            None => std::env::var(KEY_ENV).unwrap_or_default(),
        };
        let key = key.trim();
        if key.is_empty() {
            return Err(Error::Config(format!(
                "no Supabase secret key: set `[supabase] key_file` or ${KEY_ENV}; \
                `supabase status` shows the local stack's"
            )));
        }
        Ok(key.to_string())
    }
}

/// Reads a key file, naming it on failure.
fn read_key(path: &Path) -> Result<String> {
    std::fs::read_to_string(path)
        .map_err(|error| Error::Config(format!("{}: {error}", path.display())))
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn reads_url_and_key_file() -> std::result::Result<(), toml::de::Error> {
        let config = toml::from_str::<SupabaseConfig>(
            "url = \"https://ref.supabase.co\"\nkey_file = \"/run/key\"",
        )?;
        assert_eq!(config.url, "https://ref.supabase.co");
        assert_eq!(config.key_file, Some(PathBuf::from("/run/key")));
        assert_eq!(config.table, "monitor_samples");
        Ok(())
    }

    #[test]
    fn needs_a_url() {
        let result = toml::from_str::<SupabaseConfig>("key_file = \"/run/key\"");
        assert!(result.is_err(), "{result:?}");
    }

    #[test]
    fn never_takes_the_key_itself() {
        let result = toml::from_str::<SupabaseConfig>(
            "url = \"https://ref.supabase.co\"\nkey = \"sb_secret_x\"",
        );
        assert!(result.is_err(), "{result:?}");
    }

    #[test]
    fn the_key_file_is_read_and_trimmed() -> Result<()> {
        let path = std::env::temp_dir().join(format!(
            "{}-{}-supabase-key",
            env!("CARGO_PKG_NAME"),
            std::process::id()
        ));
        std::fs::write(&path, "sb_secret_abc\n")?;
        let config = SupabaseConfig {
            url: "https://ref.supabase.co".to_string(),
            key_file: Some(path),
            table: default_table(),
        };
        assert_eq!(config.secret_key()?, "sb_secret_abc");
        Ok(())
    }

    #[test]
    fn an_empty_key_file_is_an_error() {
        let config = SupabaseConfig {
            url: "https://ref.supabase.co".to_string(),
            key_file: Some(PathBuf::from("/dev/null")),
            table: default_table(),
        };
        let result = config.secret_key();
        assert!(
            matches!(&result, Err(Error::Config(msg)) if msg.contains("key_file")),
            "{result:?}"
        );
    }
}
