use std::path::PathBuf;

use serde::Deserialize;

/// A Supabase project's table the history is saved to.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SupabaseConfig {
    /// The project's URL, e.g. `https://<ref>.supabase.co`.
    pub(crate) url: String,
    /// File holding the project's secret key; read at start, never logged.
    pub(crate) key_file: PathBuf,
    /// Table the history's samples go to; see `supabase.sql`.
    #[serde(default = "default_table")]
    pub(crate) table: String,
}

/// The table `supabase.sql` creates.
fn default_table() -> String {
    "monitor_samples".to_string()
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn reads_url_and_key_file() -> Result<(), toml::de::Error> {
        let config = toml::from_str::<SupabaseConfig>(
            "url = \"https://ref.supabase.co\"\nkey_file = \"/run/key\"",
        )?;
        assert_eq!(config.url, "https://ref.supabase.co");
        assert_eq!(config.key_file, PathBuf::from("/run/key"));
        assert_eq!(config.table, "monitor_samples");
        Ok(())
    }

    #[test]
    fn needs_a_url() {
        let result = toml::from_str::<SupabaseConfig>("key_file = \"/run/key\"");
        assert!(result.is_err(), "{result:?}");
    }
}
