//! Saves to Supabase tables through its REST API (`PostgREST`): the device
//! checks' table, and any other table a component names.

use std::fmt;

use reqwest::{Client, RequestBuilder, header::HeaderValue};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::{History, Sample};
use crate::{config::supabase::SupabaseConfig, prelude::*};

/// How many rows Supabase returns at most per request, by default.
const PAGE: usize = 1000;

/// A Supabase project, and its table of device checks.
#[derive(Clone)]
pub(crate) struct Store {
    /// HTTP client, reused across requests.
    client: Client,
    /// `<url>/rest/v1`.
    base: String,
    /// Table of the device checks.
    table: String,
    /// The project's secret key, sent as `apikey`.
    key: HeaderValue,
    /// `Bearer <key>` for a legacy `service_role` key, a JWT: the gateway
    /// only turns a new `sb_secret_` key into a role by itself.
    bearer: Option<HeaderValue>,
}

impl fmt::Debug for Store {
    // Leaves the key out.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Store")
            .field("base", &self.base)
            .field("table", &self.table)
            .finish_non_exhaustive()
    }
}

/// One row of the table.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Row {
    /// Device id.
    device: String,
    /// When it was taken, in seconds since the Unix epoch.
    t: u64,
    /// Whether the device was online.
    up: bool,
    /// Seconds since the device was last seen.
    age: Option<u64>,
}

impl Store {
    /// Reads the key `config` names.
    ///
    /// # Errors
    ///
    /// Returns an error if there is no key, or it isn't a valid header value.
    pub(crate) fn new(config: &SupabaseConfig) -> Result<Self> {
        let secret = config.secret_key()?;
        let header = |value: &str| {
            let mut header = HeaderValue::from_str(value).map_err(|_| {
                Error::Config("the Supabase secret key is not a valid API key".into())
            })?;
            header.set_sensitive(true);
            Ok::<_, Error>(header)
        };
        let key = header(&secret)?;
        let bearer = if secret.starts_with("sb_") {
            None
        } else {
            Some(header(&format!("Bearer {secret}"))?)
        };
        let base = format!("{}/rest/v1", config.url.trim_end_matches('/'));
        // reqwest is built without a crypto provider; this picks ring. It is
        // an error only if one is already installed, which is just as good.
        #[expect(
            deprecated,
            reason = "aws-lc, the provider with post-quantum key exchange, fails deny.toml's licence list"
        )]
        let _already = rustls::crypto::ring::default_provider().install_default();
        Ok(Self {
            client: Client::builder().build()?,
            base,
            table: config.table.clone(),
            key,
            bearer,
        })
    }

    /// A request to `table`, with the key.
    fn request(
        &self,
        table: &str,
        method: reqwest::Method,
        query: &[(&str, String)],
    ) -> RequestBuilder {
        let request = self
            .client
            .request(method, format!("{}/{table}", self.base))
            .header("apikey", self.key.clone())
            .query(query);
        match &self.bearer {
            Some(bearer) => request.header("authorization", bearer.clone()),
            None => request,
        }
    }

    /// Every row of `table` that `query` selects, a page at a time.
    ///
    /// # Errors
    ///
    /// Returns an error if Supabase can't be reached or answers with an error.
    pub(crate) async fn select<T: DeserializeOwned>(
        &self,
        table: &str,
        query: &[(&str, String)],
    ) -> Result<Vec<T>> {
        let mut rows = Vec::new();
        loop {
            let mut paged = query.to_vec();
            paged.push(("limit", PAGE.to_string()));
            paged.push(("offset", rows.len().to_string()));
            let body = self
                .request(table, reqwest::Method::GET, &paged)
                .send()
                .await?
                .error_for_status()?
                .bytes()
                .await?;
            let page: Vec<T> = serde_json::from_slice(&body).map_err(std::io::Error::other)?;
            let count = page.len();
            rows.extend(page);
            if count < PAGE {
                return Ok(rows);
            }
        }
    }

    /// Adds `rows` to `table`; one whose `on_conflict` columns match a saved
    /// row is left as it is, so a retry is safe.
    ///
    /// # Errors
    ///
    /// Returns an error if Supabase can't be reached or answers with an error.
    pub(crate) async fn upsert<T: Serialize>(
        &self,
        table: &str,
        rows: &[T],
        on_conflict: &str,
    ) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let body = serde_json::to_vec(rows).map_err(std::io::Error::other)?;
        self.request(
            table,
            reqwest::Method::POST,
            &[("on_conflict", on_conflict.to_string())],
        )
        .header("content-type", "application/json")
        .header("prefer", "resolution=ignore-duplicates,return=minimal")
        .body(body)
        .send()
        .await?
        .error_for_status()?;
        Ok(())
    }

    /// Deletes the rows of `table` that `query` selects.
    ///
    /// # Errors
    ///
    /// Returns an error if Supabase can't be reached or answers with an error.
    pub(crate) async fn delete(&self, table: &str, query: &[(&str, String)]) -> Result<()> {
        self.request(table, reqwest::Method::DELETE, query)
            .header("prefer", "return=minimal")
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    /// Every check taken after `since`.
    ///
    /// # Errors
    ///
    /// Returns an error if Supabase can't be reached or answers with an error.
    pub(crate) async fn load(&self, since: u64) -> Result<History> {
        let rows: Vec<Row> = self
            .select(
                &self.table,
                &[
                    ("select", "device,t,up,age".to_string()),
                    ("t", format!("gt.{since}")),
                    ("order", "t.asc,device.asc".to_string()),
                ],
            )
            .await?;
        let mut history = History::new();
        for row in rows {
            history.entry(row.device).or_default().push(Sample {
                t: row.t,
                up: row.up,
                age: row.age,
            });
        }
        Ok(history)
    }

    /// Adds `samples`; one already saved is left as it is, so a retry is safe.
    ///
    /// # Errors
    ///
    /// Returns an error if Supabase can't be reached or answers with an error.
    pub(crate) async fn insert(&self, samples: &[(String, Sample)]) -> Result<()> {
        let rows: Vec<Row> = samples
            .iter()
            .map(|(device, sample)| Row {
                device: device.clone(),
                t: sample.t,
                up: sample.up,
                age: sample.age,
            })
            .collect();
        self.upsert(&self.table, &rows, "device,t").await
    }

    /// Deletes every check taken at or before `before`.
    ///
    /// # Errors
    ///
    /// Returns an error if Supabase can't be reached or answers with an error.
    pub(crate) async fn prune(&self, before: u64) -> Result<()> {
        self.delete(&self.table, &[("t", format!("lte.{before}"))])
            .await
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A config whose key is in `key_file`.
    fn config(key_file: PathBuf) -> SupabaseConfig {
        SupabaseConfig {
            url: "https://ref.supabase.co/".to_string(),
            key_file: Some(key_file),
            table: "monitor_samples".to_string(),
        }
    }

    #[test]
    fn reads_the_key_and_never_prints_it() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "{}-{}-supabase",
            env!("CARGO_PKG_NAME"),
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("key");
        std::fs::write(&path, "sb_secret_hunter2\n")?;
        let store = Store::new(&config(path))?;
        assert_eq!(store.base, "https://ref.supabase.co/rest/v1");
        assert_eq!(store.table, "monitor_samples");
        let printed = format!("{store:?}");
        assert!(!printed.contains("hunter2"), "{printed}");
        Ok(())
    }

    #[test]
    fn a_missing_key_file_is_a_config_error() {
        let result = Store::new(&config(PathBuf::from("/nonexistent/key")));
        assert!(
            matches!(&result, Err(Error::Config(msg)) if msg.contains("/nonexistent/key")),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn an_unreachable_project_is_an_error() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "{}-{}-unreachable",
            env!("CARGO_PKG_NAME"),
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("key");
        std::fs::write(&path, "key")?;
        let mut config = config(path);
        // Nothing listens on port 9 of the loopback.
        config.url = "http://127.0.0.1:9".to_string();
        let store = Store::new(&config)?;
        assert!(store.load(0).await.is_err());
        Ok(())
    }

    /// The local stack's secret key, as `supabase status` prints it: older
    /// CLIs only print the legacy `SERVICE_ROLE_KEY`, which works the same.
    fn local_secret_key() -> Result<String> {
        let out = std::process::Command::new("supabase")
            .args(["status", "--output", "env"])
            .output()?;
        let env = String::from_utf8_lossy(&out.stdout);
        let find = |name: &str| {
            env.lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
                .map(|key| key.trim_matches('"').to_string())
        };
        find("SECRET_KEY")
            .or_else(|| find("SERVICE_ROLE_KEY"))
            .ok_or_else(|| Error::Config("`supabase status` has no secret key".to_string()))
    }

    #[tokio::test]
    #[ignore = "needs the local stack: `just server::test-live` runs it"]
    async fn the_queries_match_the_schema() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "{}-{}-live",
            env!("CARGO_PKG_NAME"),
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("key");
        std::fs::write(&path, local_secret_key()?)?;
        let mut config = config(path);
        config.url = "http://127.0.0.1:54321".to_string();
        let store = Store::new(&config)?;
        // Far in the past, so the seed's rows and the pruning leave each other be.
        let device = format!("personal:live-test-{}", std::process::id());
        let sample = Sample {
            t: 1000,
            up: true,
            age: Some(3),
        };
        store.insert(&[(device.clone(), sample)]).await?;
        // Saving it again is a no-op, not a conflict.
        store.insert(&[(device.clone(), sample)]).await?;
        let history = store.load(999).await?;
        assert_eq!(history.get(&device), Some(&vec![sample]));
        store.prune(1000).await?;
        assert!(!store.load(999).await?.contains_key(&device));
        Ok(())
    }
}
