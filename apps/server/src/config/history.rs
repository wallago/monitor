use std::path::PathBuf;

use serde::Deserialize;

/// Background checks and the uptime history they build.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct HistoryConfig {
    /// Seconds between two checks of every device.
    pub(crate) interval_secs: u64,
    /// How far back samples are kept, in seconds.
    pub(crate) keep_secs: u64,
    /// Where the history is saved, so it survives a restart; none keeps it
    /// in memory only.
    pub(crate) supabase: Option<SupabaseConfig>,
}

impl Default for HistoryConfig {
    fn default() -> Self {
        Self {
            interval_secs: 60,
            keep_secs: 24 * 3600,
            supabase: None,
        }
    }
}

/// A Supabase project's table the history is saved to.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SupabaseConfig {
    /// The project's URL, e.g. `https://<ref>.supabase.co`.
    pub(crate) url: String,
    /// File holding the project's secret key; read at start, never logged.
    pub(crate) key_file: PathBuf,
    /// Table the samples go to; see `supabase.sql`.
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
    fn defaults_to_a_day_of_minute_checks_in_memory() -> Result<(), toml::de::Error> {
        let config = toml::from_str::<HistoryConfig>("")?;
        assert_eq!(config.interval_secs, 60);
        assert_eq!(config.keep_secs, 86_400);
        assert!(config.supabase.is_none());
        Ok(())
    }

    #[test]
    fn reads_supabase() -> Result<(), toml::de::Error> {
        let config = toml::from_str::<HistoryConfig>(
            "[supabase]\nurl = \"https://ref.supabase.co\"\nkey_file = \"/run/key\"",
        )?;
        let supabase = config.supabase.unwrap_or_else(|| SupabaseConfig {
            url: String::new(),
            key_file: PathBuf::new(),
            table: String::new(),
        });
        assert_eq!(supabase.url, "https://ref.supabase.co");
        assert_eq!(supabase.key_file, PathBuf::from("/run/key"));
        assert_eq!(supabase.table, "monitor_samples");
        Ok(())
    }
}
