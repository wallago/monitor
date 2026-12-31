//! Asks each app of the media stack, and sums up their answers.

use std::{
    collections::{BTreeMap, HashMap},
    os::unix::fs::MetadataExt,
    path::Path,
    time::{Duration, Instant},
};

use reqwest::{
    Client, StatusCode,
    header::{HeaderMap, HeaderName, HeaderValue},
};
use serde::{Deserialize, de::DeserializeOwned};

use super::{Download, Drive, Media, Playing, Request, Stage, Upcoming};
use crate::{
    config::media::{AppConfig, MediaConfig},
    prelude::*,
    resources::{read::Reader as Machine, unix_now},
};

/// How far ahead releases are listed, in days.
const AHEAD_DAYS: u64 = 14;
/// Most releases listed.
const UPCOMING: usize = 8;
/// Most requests listed.
const REQUESTS: usize = 10;
/// Seconds between two readings of the library's size, which lists all of it.
const LIBRARY_SECS: u64 = 600;
/// The time left qBittorrent gives when it can't tell.
const ETA_UNKNOWN: u64 = 8_640_000;
/// Jellyfin's unit of time: 100 ns.
const TICKS_PER_SEC: u64 = 10_000_000;

/// Why an app gave nothing, fit to show the user.
type Why = String;

/// One app: where it is, and the header that lets us in.
#[derive(Clone, Debug)]
struct App {
    /// HTTP client, shared by every app.
    client: Client,
    /// Its address, without a trailing `/`.
    url: String,
    /// The headers sent with each request.
    headers: HeaderMap,
}

impl App {
    /// The app at `url`, with no key.
    fn open(client: &Client, url: &str) -> Self {
        Self {
            client: client.clone(),
            url: url.trim_end_matches('/').to_string(),
            headers: HeaderMap::new(),
        }
    }

    /// The app `config` names, with `value` of its key as the header `name`.
    fn keyed(
        client: &Client,
        config: &AppConfig,
        name: &'static str,
        value: impl Fn(&str) -> String,
    ) -> Result<Self> {
        let mut header = HeaderValue::from_str(&value(&config.key()?)).map_err(|_| {
            Error::Config(format!(
                "{}: not a valid API key",
                config.key_file.display()
            ))
        })?;
        header.set_sensitive(true);
        let mut app = Self::open(client, &config.url);
        app.headers.insert(HeaderName::from_static(name), header);
        Ok(app)
    }

    /// What the app answers at `path`.
    async fn get<T: DeserializeOwned>(&self, path: &str) -> std::result::Result<T, Why> {
        let broken = |error: reqwest::Error| {
            if error.is_timeout() {
                "timed out".to_string()
            } else if error.is_connect() {
                "refused the connection".to_string()
            } else {
                "broke off its answer".to_string()
            }
        };
        let response = self
            .client
            .get(format!("{}{path}", self.url))
            .headers(self.headers.clone())
            .send()
            .await
            .map_err(broken)?;
        match response.status() {
            status if status.is_success() => {}
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN if self.headers.is_empty() => {
                return Err("asks for a password".to_string());
            }
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                return Err("refused the API key".to_string());
            }
            status => return Err(format!("answered {status}")),
        }
        let body = response.bytes().await.map_err(broken)?;
        serde_json::from_slice(&body).map_err(|error| {
            tracing::debug!("{}{path}: {error}", self.url);
            "gave an answer this version doesn't understand".to_string()
        })
    }
}

// ── What the apps answer, down to the fields used ──────────────────────

/// A Jellyfin session.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Session {
    /// What it plays, if anything.
    now_playing_item: Option<Item>,
    /// How it plays.
    play_state: Option<PlayState>,
    /// The conversion under way, if any.
    transcoding_info: Option<TranscodingInfo>,
    /// The device's name.
    device_name: Option<String>,
}

/// A film, an episode, a song.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Item {
    /// Its title.
    name: Option<String>,
    /// Its series, for an episode.
    series_name: Option<String>,
    /// Its season's number, for an episode.
    parent_index_number: Option<u32>,
    /// Its number in the season, for an episode.
    index_number: Option<u32>,
    /// How long it is.
    run_time_ticks: Option<u64>,
}

/// How a session plays.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct PlayState {
    /// How far in.
    position_ticks: Option<u64>,
    /// Whether it is paused.
    is_paused: bool,
    /// `Transcode`, `DirectStream` or `DirectPlay`.
    play_method: Option<String>,
}

/// A conversion.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct TranscodingInfo {
    /// Whether the video goes through untouched.
    is_video_direct: bool,
    /// Height of the video it makes.
    height: Option<u32>,
}

/// One page of Radarr's or Sonarr's queue.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Queue {
    /// The downloads.
    records: Vec<Queued>,
}

/// A download Radarr or Sonarr follows. A season in one torrent is one of
/// these per episode, all with the same `download_id`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Queued {
    /// The torrent's hash, in capitals.
    download_id: Option<String>,
    /// The torrent's name.
    title: Option<String>,
    /// Bytes to download.
    size: f64,
    /// Bytes left.
    sizeleft: f64,
    /// `downloading`, `importPending`, `importBlocked`, `failed`...
    tracked_download_state: Option<String>,
    /// `ok`, `warning` or `error`.
    tracked_download_status: Option<String>,
    /// Its film, from Radarr.
    movie: Option<Titled>,
    /// Its series, from Sonarr.
    series: Option<Titled>,
    /// Its episode, from Sonarr.
    episode: Option<Episode>,
}

/// A film or a series, by its title.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Titled {
    /// The title.
    title: String,
}

/// An episode, in Sonarr's queue and calendar.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Episode {
    /// Its season.
    season_number: u32,
    /// Its number in the season.
    #[serde(rename = "episodeNumber")]
    number: u32,
    /// When it airs.
    air_date_utc: Option<String>,
    /// Whether it is in the library already.
    has_file: bool,
    /// Its series, in the calendar.
    series: Option<Titled>,
}

/// A film, in Radarr's calendar and library.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Movie {
    /// Its title.
    title: String,
    /// When it can be streamed.
    digital_release: Option<String>,
    /// When it is out on disc.
    physical_release: Option<String>,
    /// Whether it is in the library already.
    has_file: bool,
    /// Space it takes.
    size_on_disk: u64,
}

/// A series, in Sonarr's library.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Series {
    /// Its numbers.
    statistics: Option<SeriesStatistics>,
}

/// A series' numbers.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct SeriesStatistics {
    /// Space it takes.
    size_on_disk: u64,
}

/// One page of Seerr's requests.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RequestPage {
    /// The requests.
    results: Vec<SeerrRequest>,
}

/// A request in Seerr, which names what is wanted only by its id.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SeerrRequest {
    /// `movie` or `tv`.
    #[serde(rename = "type")]
    kind: String,
    /// What is wanted.
    media: SeerrMedia,
    /// Seasons wanted, for a series.
    seasons: Vec<SeerrSeason>,
}

/// What a request wants.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct SeerrMedia {
    /// Its id on TMDB.
    tmdb_id: u64,
}

/// A season wanted.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct SeerrSeason {
    /// Its number.
    season_number: u32,
}

/// A film's or a series' details in Seerr.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SeerrDetails {
    /// A film's title.
    title: Option<String>,
    /// A series' title.
    name: Option<String>,
}

/// A torrent in qBittorrent.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Torrent {
    /// Its hash.
    hash: String,
    /// Its name.
    name: String,
    /// `downloading`, `stalledDL`, `pausedDL`, `uploading`...
    state: String,
    /// Share downloaded, from 0 to 1.
    progress: f64,
    /// Bytes to download; it may be -1 until the metadata is there.
    size: i64,
    /// Bytes left.
    amount_left: i64,
    /// Seconds left.
    eta: i64,
}

/// qBittorrent's totals.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Transfer {
    /// Download speed, in bytes per second.
    dl_info_speed: u64,
}

// ── Summing up ─────────────────────────────────────────────────────────

/// "Severance S02E04".
fn episode_title(series: &str, season: u32, episode: u32) -> String {
    format!("{series} S{season:02}E{episode:02}")
}

/// What a Jellyfin session plays, if anything.
fn playing(session: Session) -> Option<Playing> {
    let item = session.now_playing_item?;
    let state = session.play_state.unwrap_or_default();
    let transcoding = session.transcoding_info.unwrap_or_default();
    let name = item.name.unwrap_or_else(|| "Untitled".to_string());
    let title = match (
        item.series_name,
        item.parent_index_number,
        item.index_number,
    ) {
        (Some(series), Some(season), Some(episode)) => episode_title(&series, season, episode),
        (Some(series), _, _) => format!("{series}: {name}"),
        (None, _, _) => name,
    };
    let converts =
        state.play_method.as_deref() == Some("Transcode") && !transcoding.is_video_direct;
    Some(Playing {
        title,
        device: session.device_name,
        position_secs: state.position_ticks.map(|ticks| ticks / TICKS_PER_SEC),
        length_secs: item.run_time_ticks.map(|ticks| ticks / TICKS_PER_SEC),
        paused: state.is_paused,
        transcoding: converts,
        height: transcoding.height.filter(|_| converts),
    })
}

/// A byte count the *arr apps give as a float.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a size in bytes: positive, and far below 2^53"
)]
fn bytes(size: f64) -> u64 {
    size.max(0.0) as u64
}

/// What a queued download is called: its film, its episode, its season if
/// it holds several episodes, else the torrent's name.
fn queued_title(records: &[Queued]) -> Option<String> {
    let first = records.first()?;
    if let Some(movie) = &first.movie {
        return Some(movie.title.clone());
    }
    if let (Some(series), Some(episode)) = (&first.series, &first.episode) {
        return Some(if records.len() > 1 {
            format!("{} S{:02}", series.title, episode.season_number)
        } else {
            episode_title(&series.title, episode.season_number, episode.number)
        });
    }
    first.title.clone()
}

/// Where a finished download is at, by its records in Radarr's or Sonarr's
/// queue; none once it is in the library.
fn import_stage(records: &[Queued]) -> Option<Stage> {
    let first = records.first()?;
    match first.tracked_download_state.as_deref().unwrap_or_default() {
        "imported" | "ignored" => None,
        "importBlocked" => Some(Stage::Blocked),
        "failed" | "failedPending" => Some(Stage::Failed),
        // Before `importBlocked` existed, a warning was how it told.
        "importPending" if first.tracked_download_status.as_deref() == Some("warning") => {
            Some(Stage::Blocked)
        }
        _ => Some(Stage::Importing),
    }
}

/// Where an unfinished torrent is at.
fn torrent_stage(state: &str) -> Stage {
    match state {
        "stalledDL" => Stage::Stalled,
        "pausedDL" | "stoppedDL" => Stage::Paused,
        "queuedDL" | "metaDL" | "forcedMetaDL" | "checkingDL" | "checkingResumeData"
        | "allocating" => Stage::Queued,
        "error" | "missingFiles" => Stage::Failed,
        _ => Stage::Downloading,
    }
}

/// The downloads: qBittorrent's unfinished torrents under the name Radarr
/// or Sonarr knows them by, then the finished ones these still have to move
/// to the library. Without qBittorrent's answer, what the two know alone.
fn downloads(torrents: Option<Vec<Torrent>>, queued: Vec<Queued>) -> Vec<Download> {
    let mut by_hash: BTreeMap<String, Vec<Queued>> = BTreeMap::new();
    for record in queued {
        if let Some(id) = &record.download_id {
            by_hash
                .entry(id.to_ascii_uppercase())
                .or_default()
                .push(record);
        }
    }
    let known = torrents.is_some();
    let mut finished = Vec::new();
    let mut list = Vec::new();
    for torrent in torrents.unwrap_or_default() {
        let hash = torrent.hash.to_ascii_uppercase();
        // A torrent still fetching its metadata has no size, nor progress.
        if torrent.progress >= 1.0 {
            finished.push(hash);
            continue;
        }
        let records = by_hash.remove(&hash).unwrap_or_default();
        let stage = torrent_stage(&torrent.state);
        let count = |value: i64| u64::try_from(value).unwrap_or_default();
        let size = count(torrent.size);
        list.push(Download {
            title: queued_title(&records).unwrap_or(torrent.name),
            stage,
            size,
            done: size.saturating_sub(count(torrent.amount_left)),
            eta_secs: Some(count(torrent.eta))
                .filter(|&eta| stage == Stage::Downloading && eta < ETA_UNKNOWN),
        });
    }
    // Under way first, then the ones closest to done.
    list.sort_by(|a, b| {
        let rank = |download: &Download| download.stage != Stage::Downloading;
        rank(a)
            .cmp(&rank(b))
            .then(
                a.eta_secs
                    .unwrap_or(u64::MAX)
                    .cmp(&b.eta_secs.unwrap_or(u64::MAX)),
            )
            .then_with(|| a.title.cmp(&b.title))
    });
    for (hash, records) in by_hash {
        let Some(first) = records.first() else {
            continue;
        };
        let (size, left) = (bytes(first.size), bytes(first.sizeleft));
        let tracked = first.tracked_download_state.as_deref().unwrap_or_default();
        let waiting = tracked.is_empty() || tracked == "downloading";
        let stage = if waiting && !known && left > 0 {
            Some(Stage::Downloading)
        } else if waiting && known && !finished.contains(&hash) {
            // Gone from qBittorrent; the app will notice soon.
            None
        } else {
            import_stage(&records)
        };
        if let Some(stage) = stage {
            list.push(Download {
                title: queued_title(&records).unwrap_or_else(|| "Untitled".to_string()),
                stage,
                size,
                done: size.saturating_sub(left),
                eta_secs: None,
            });
        }
    }
    list
}

/// `YYYY-MM-DD`, `days` after the Unix epoch.
fn date(days: u64) -> String {
    // Howard Hinnant's `civil_from_days`, for days after 1970 only.
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The episodes and films out from `start` to before `end`, soonest first,
/// leaving out those already in the library. Dates are in ISO 8601, which
/// sorts as text.
fn upcoming(episodes: Vec<Episode>, movies: Vec<Movie>, start: &str, end: &str) -> Vec<Upcoming> {
    let within = |at: &String| at.as_str() >= start && at.as_str() < end;
    let episodes = episodes
        .into_iter()
        .filter(|episode| !episode.has_file)
        .filter_map(|episode| {
            Some(Upcoming {
                title: episode_title(
                    &episode.series?.title,
                    episode.season_number,
                    episode.number,
                ),
                at: episode.air_date_utc.filter(within)?,
                film: false,
            })
        });
    let movies = movies
        .into_iter()
        .filter(|movie| !movie.has_file)
        .filter_map(|movie| {
            // Cinemas don't count: it can't be downloaded yet.
            let at = [movie.digital_release, movie.physical_release]
                .into_iter()
                .flatten()
                .min()
                .filter(within)?;
            Some(Upcoming {
                title: movie.title,
                at,
                film: true,
            })
        });
    let mut list: Vec<Upcoming> = episodes.chain(movies).collect();
    list.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.title.cmp(&b.title)));
    list.truncate(UPCOMING);
    list
}

/// "Shōgun, season 1", "Flow".
fn request_title(name: &str, seasons: &[SeerrSeason]) -> String {
    match seasons {
        [] => name.to_string(),
        [season] => format!("{name}, season {}", season.season_number),
        several => format!("{name}, {} seasons", several.len()),
    }
}

// ── Asking ─────────────────────────────────────────────────────────────

/// Keeps `result`'s value, or notes under `app` why there is none. An app
/// asked several things is listed once.
fn note<T>(
    errors: &mut BTreeMap<String, Why>,
    app: &str,
    result: Option<std::result::Result<T, Why>>,
) -> Option<T> {
    match result? {
        Ok(value) => Some(value),
        Err(why) => {
            errors.entry(app.to_string()).or_insert(why);
            None
        }
    }
}

/// What `app` answers at `path`, if it is configured.
async fn ask<T: DeserializeOwned>(
    app: Option<&App>,
    path: &str,
) -> Option<std::result::Result<T, Why>> {
    match app {
        Some(app) => Some(app.get(path).await),
        None => None,
    }
}

/// Whether something is mounted at `path`. An unplugged drive leaves an empty
/// folder there, whose space would be the system disk's.
fn is_mounted(path: &Path) -> bool {
    let device = |path: &Path| std::fs::metadata(path).ok().map(|data| data.dev());
    match path.parent() {
        Some(parent) => device(path).is_some_and(|own| Some(own) != device(parent)),
        None => true,
    }
}

/// Space the library takes, read now and then.
#[derive(Clone, Copy, Debug, Default)]
struct Library {
    /// When it was read.
    read: Option<Instant>,
    /// Space films take.
    films: Option<u64>,
    /// Space series take.
    series: Option<u64>,
}

/// Reads the media stack a config describes.
#[derive(Debug)]
pub(crate) struct Reader {
    /// What to read, and what the page is told as is.
    config: MediaConfig,
    /// Jellyfin, if configured.
    jellyfin: Option<App>,
    /// Radarr, if configured.
    radarr: Option<App>,
    /// Sonarr, if configured.
    sonarr: Option<App>,
    /// Seerr, if configured.
    seerr: Option<App>,
    /// qBittorrent, if configured.
    qbittorrent: Option<App>,
    /// The library's size.
    library: Library,
    /// Titles Seerr gave, by its path to the film or series.
    titles: HashMap<String, String>,
}

impl Reader {
    /// A reader of the apps `config` lists.
    ///
    /// # Errors
    ///
    /// Returns an error if an API key can't be read.
    pub(crate) fn new(config: &MediaConfig) -> Result<Self> {
        // reqwest is built without a crypto provider; this picks ring. It is
        // an error only if one is already installed, which is just as good.
        #[expect(
            deprecated,
            reason = "aws-lc, the provider with post-quantum key exchange, fails deny.toml's licence list"
        )]
        let _already = rustls::crypto::ring::default_provider().install_default();
        let client = Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs.max(1)))
            .build()?;
        let arr = |app: &Option<AppConfig>| {
            app.as_ref()
                .map(|app| App::keyed(&client, app, "x-api-key", str::to_string))
                .transpose()
        };
        Ok(Self {
            jellyfin: config
                .jellyfin
                .as_ref()
                .map(|app| {
                    App::keyed(&client, app, "authorization", |key| {
                        format!("MediaBrowser Token=\"{key}\"")
                    })
                })
                .transpose()?,
            radarr: arr(&config.radarr)?,
            sonarr: arr(&config.sonarr)?,
            seerr: arr(&config.seerr)?,
            qbittorrent: config
                .qbittorrent
                .as_ref()
                .map(|app| App::open(&client, &app.url)),
            library: Library::default(),
            titles: HashMap::new(),
            config: config.clone(),
        })
    }

    /// Asks every app at once, and sums up what they answer.
    pub(crate) async fn read(&mut self) -> Media {
        let today = unix_now() / 86_400;
        let (start, end) = (date(today), date(today + AHEAD_DAYS));
        let range = format!("start={start}&end={end}&unmonitored=false");
        let (radarr, sonarr) = (self.radarr.as_ref(), self.sonarr.as_ref());
        let (films_queue, series_queue, movies, episodes) = (
            "/api/v3/queue?pageSize=200&includeMovie=true",
            "/api/v3/queue?pageSize=200&includeSeries=true&includeEpisode=true",
            format!("/api/v3/calendar?{range}"),
            format!("/api/v3/calendar?{range}&includeSeries=true"),
        );
        let (sessions, torrents, transfer, films_queue, series_queue, movies, episodes) = tokio::join!(
            ask::<Vec<Session>>(self.jellyfin.as_ref(), "/Sessions"),
            ask::<Vec<Torrent>>(self.qbittorrent.as_ref(), "/api/v2/torrents/info"),
            ask::<Transfer>(self.qbittorrent.as_ref(), "/api/v2/transfer/info"),
            ask::<Queue>(radarr, films_queue),
            ask::<Queue>(sonarr, series_queue),
            ask::<Vec<Movie>>(radarr, &movies),
            ask::<Vec<Episode>>(sonarr, &episodes),
        );

        let mut errors = BTreeMap::new();
        let sessions = note(&mut errors, "jellyfin", sessions);
        let torrents = note(&mut errors, "qbittorrent", torrents);
        let transfer = note(&mut errors, "qbittorrent", transfer);
        let films_queue = note(&mut errors, "radarr", films_queue);
        let series_queue = note(&mut errors, "sonarr", series_queue);
        let movies = note(&mut errors, "radarr", movies);
        let episodes = note(&mut errors, "sonarr", episodes);
        let requests = self.requests(&mut errors).await;
        self.weigh_library(&mut errors).await;

        let drive = note(&mut errors, "drive", self.drive());

        let has_downloads = torrents.is_some() || films_queue.is_some() || series_queue.is_some();
        let has_upcoming = movies.is_some() || episodes.is_some();
        let mut queued = films_queue.unwrap_or_default().records;
        queued.extend(series_queue.unwrap_or_default().records);
        Media {
            playing: sessions.map(|list| list.into_iter().filter_map(playing).collect()),
            downloads: has_downloads.then(|| downloads(torrents, queued)),
            speed: transfer.map(|transfer| transfer.dl_info_speed),
            upcoming: has_upcoming.then(|| {
                upcoming(
                    episodes.unwrap_or_default(),
                    movies.unwrap_or_default(),
                    &start,
                    &end,
                )
            }),
            requests,
            drive,
            links: self.config.links.clone(),
            vpn: self.config.vpn.clone(),
            checks: self.config.checks.clone(),
            errors,
        }
    }

    /// Seerr's requests: the ones to approve, then the ones on their way.
    async fn requests(&mut self, errors: &mut BTreeMap<String, Why>) -> Option<Vec<Request>> {
        let seerr = self.seerr.clone()?;
        let (pending, processing) = (
            format!("/api/v1/request?take={REQUESTS}&filter=pending"),
            format!("/api/v1/request?take={REQUESTS}&filter=processing"),
        );
        let (pending, processing) = tokio::join!(
            seerr.get::<RequestPage>(&pending),
            seerr.get::<RequestPage>(&processing),
        );
        let pending = note(errors, "seerr", Some(pending))?;
        let processing = note(errors, "seerr", Some(processing))?;
        let mut list = Vec::new();
        let all = pending
            .results
            .iter()
            .map(|request| (request, true))
            .chain(processing.results.iter().map(|request| (request, false)));
        for (request, waiting) in all.take(REQUESTS) {
            let kind = if request.kind == "tv" { "tv" } else { "movie" };
            let path = format!("/api/v1/{kind}/{}", request.media.tmdb_id);
            if !self.titles.contains_key(&path)
                && let Ok(details) = seerr.get::<SeerrDetails>(&path).await
                && let Some(title) = details.title.or(details.name)
            {
                self.titles.insert(path.clone(), title);
            }
            let name = self
                .titles
                .get(&path)
                .map_or("Title unknown", String::as_str);
            list.push(Request {
                title: request_title(name, &request.seasons),
                waiting,
            });
        }
        Some(list)
    }

    /// Reads the library's size again, if it is time to.
    async fn weigh_library(&mut self, errors: &mut BTreeMap<String, Why>) {
        let due = self
            .library
            .read
            .is_none_or(|read| read.elapsed() >= Duration::from_secs(LIBRARY_SECS));
        if self.config.drive.is_none() || !due {
            return;
        }
        let (films, series) = tokio::join!(
            ask::<Vec<Movie>>(self.radarr.as_ref(), "/api/v3/movie"),
            ask::<Vec<Series>>(self.sonarr.as_ref(), "/api/v3/series"),
        );
        let answered = !matches!(films, Some(Err(_))) && !matches!(series, Some(Err(_)));
        if let Some(films) = note(errors, "radarr", films) {
            self.library.films = Some(films.iter().map(|movie| movie.size_on_disk).sum());
        }
        if let Some(series) = note(errors, "sonarr", series) {
            self.library.series = Some(
                series
                    .iter()
                    .filter_map(|series| series.statistics.as_ref())
                    .map(|statistics| statistics.size_on_disk)
                    .sum(),
            );
        }
        if answered {
            self.library.read = Some(Instant::now());
        }
    }

    /// The media drive's space, if one is configured.
    fn drive(&self) -> Option<std::result::Result<Drive, Why>> {
        let path = self.config.drive.as_ref()?;
        let mount = is_mounted(Path::new(path))
            .then(|| Machine::new("/", Vec::new()).mounts(std::slice::from_ref(path)))
            .and_then(|mounts| mounts.into_iter().next());
        Some(
            mount
                .map(|mount| Drive {
                    path: mount.path,
                    total: mount.total,
                    used: mount.used,
                    films: self.library.films,
                    series: self.library.series,
                })
                .ok_or_else(|| format!("{path} isn't mounted")),
        )
    }
}

#[cfg(test)]
mod tests {
    use axum::{Json, Router, http::HeaderMap as Headers, routing::get};
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    use super::*;

    /// `value` as an app's answer.
    fn answer<T: DeserializeOwned>(value: Value) -> Result<T> {
        serde_json::from_value(value).map_err(|error| Error::Config(error.to_string()))
    }

    /// A download as the page lists it.
    fn download(title: &str, stage: Stage, done: u64, eta_secs: Option<u64>) -> Download {
        Download {
            title: title.to_string(),
            stage,
            size: 100,
            done,
            eta_secs,
        }
    }

    #[test]
    fn dates_days_since_the_epoch() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(11_016), "2000-02-29");
        assert_eq!(date(20_818), "2026-12-31");
        assert_eq!(date(20_819), "2027-01-01");
    }

    #[test]
    fn sums_up_what_plays() -> Result<()> {
        let sessions: Vec<Session> = answer(json!([
            { "DeviceName": "Phone" },
            {
                "DeviceName": "Living room TV",
                "NowPlayingItem": { "Name": "Dune", "RunTimeTicks": 99_600_000_000_u64 },
                "PlayState": { "PositionTicks": 43_200_000_000_u64, "PlayMethod": "Transcode" },
                "TranscodingInfo": { "IsVideoDirect": false, "Height": 1080 }
            },
            {
                "NowPlayingItem": {
                    "Name": "Woe's Hollow", "SeriesName": "Severance",
                    "ParentIndexNumber": 2, "IndexNumber": 4
                },
                "PlayState": { "IsPaused": true, "PlayMethod": "Transcode" },
                "TranscodingInfo": { "IsVideoDirect": true, "Height": 2160 }
            }
        ]))?;
        let list: Vec<Playing> = sessions.into_iter().filter_map(playing).collect();
        assert_eq!(
            list,
            vec![
                Playing {
                    title: "Dune".to_string(),
                    device: Some("Living room TV".to_string()),
                    position_secs: Some(4320),
                    length_secs: Some(9960),
                    paused: false,
                    transcoding: true,
                    height: Some(1080),
                },
                Playing {
                    title: "Severance S02E04".to_string(),
                    paused: true,
                    ..Playing::default()
                },
            ],
            "an idle session is left out, and only converting the sound isn't transcoding"
        );
        Ok(())
    }

    /// A queue with a film being moved, one stuck, one gone, an episode
    /// under way and a whole season in one torrent.
    fn queue() -> Result<Vec<Queued>> {
        let queue: Queue = answer(json!({ "records": [
            { "downloadId": "AA", "size": 100.0, "sizeleft": 40.0,
                "trackedDownloadState": "downloading", "trackedDownloadStatus": "ok",
                "series": { "title": "Severance" },
                "episode": { "seasonNumber": 2, "episodeNumber": 4 } },
            { "downloadId": "BB", "size": 100.0, "sizeleft": 90.0,
                "trackedDownloadState": "downloading",
                "series": { "title": "Andor" }, "episode": { "seasonNumber": 1, "episodeNumber": 1 } },
            { "downloadId": "BB", "size": 100.0, "sizeleft": 90.0,
                "trackedDownloadState": "downloading",
                "series": { "title": "Andor" }, "episode": { "seasonNumber": 1, "episodeNumber": 2 } },
            { "downloadId": "CC", "size": 100.0, "sizeleft": 0.0,
                "trackedDownloadState": "importPending", "trackedDownloadStatus": "ok",
                "movie": { "title": "Paddington" } },
            { "downloadId": "DD", "size": 100.0, "sizeleft": 0.0,
                "trackedDownloadState": "importPending", "trackedDownloadStatus": "warning",
                "movie": { "title": "Flow" } },
            { "downloadId": "EE", "size": 100.0, "sizeleft": 50.0,
                "trackedDownloadState": "downloading", "movie": { "title": "Gone" } }
        ]}))?;
        Ok(queue.records)
    }

    #[test]
    fn names_torrents_as_their_app_does() -> Result<()> {
        let torrents: Vec<Torrent> = answer(json!([
            { "hash": "ff", "name": "seeding", "state": "uploading", "progress": 1, "size": 100 },
            { "hash": "bb", "name": "Andor.S01", "state": "stalledDL", "progress": 0.1,
                "size": 100, "amount_left": 90, "eta": 8_640_000 },
            { "hash": "aa", "name": "Severance.S02E04", "state": "downloading", "progress": 0.6,
                "size": 100, "amount_left": 40, "eta": 720 },
            { "hash": "11", "name": "by.hand", "state": "metaDL", "progress": 0,
                "size": -1, "amount_left": 0, "eta": 8_640_000 },
            { "hash": "cc", "name": "Paddington", "state": "stalledUP", "progress": 1, "size": 100 }
        ]))?;
        let list = downloads(Some(torrents), queue()?);
        assert_eq!(
            list,
            vec![
                download("Severance S02E04", Stage::Downloading, 60, Some(720)),
                download("Andor S01", Stage::Stalled, 10, None),
                Download {
                    size: 0,
                    ..download("by.hand", Stage::Queued, 0, None)
                },
                download("Paddington", Stage::Importing, 100, None),
                download("Flow", Stage::Blocked, 100, None),
            ]
        );
        Ok(())
    }

    #[test]
    fn makes_do_without_qbittorrent() -> Result<()> {
        let titles: Vec<(String, Stage)> = downloads(None, queue()?)
            .into_iter()
            .map(|download| (download.title, download.stage))
            .collect();
        assert_eq!(
            titles,
            vec![
                ("Severance S02E04".to_string(), Stage::Downloading),
                ("Andor S01".to_string(), Stage::Downloading),
                ("Paddington".to_string(), Stage::Importing),
                ("Flow".to_string(), Stage::Blocked),
                ("Gone".to_string(), Stage::Downloading),
            ]
        );
        Ok(())
    }

    #[test]
    fn lists_what_is_out_soon() -> Result<()> {
        let episodes = answer(json!([
            { "seasonNumber": 2, "episodeNumber": 5, "airDateUtc": "2027-01-01T02:00:00Z",
                "series": { "title": "Severance" } },
            { "seasonNumber": 2, "episodeNumber": 4, "airDateUtc": "2026-12-31T02:00:00Z",
                "hasFile": true, "series": { "title": "Severance" } }
        ]))?;
        let movies = answer(json!([
            { "title": "Discs later", "digitalRelease": "2026-12-31T00:00:00Z",
                "physicalRelease": "2027-01-10T00:00:00Z" },
            { "title": "Only in cinemas", "inCinemas": "2027-01-02T00:00:00Z" },
            { "title": "Out for long", "digitalRelease": "2026-06-01T00:00:00Z",
                "physicalRelease": "2027-01-05T00:00:00Z" }
        ]))?;
        let titles: Vec<(String, bool)> = upcoming(episodes, movies, "2026-12-31", "2027-01-14")
            .into_iter()
            .map(|release| (release.title, release.film))
            .collect();
        assert_eq!(
            titles,
            vec![
                ("Discs later".to_string(), true),
                ("Severance S02E05".to_string(), false),
            ]
        );
        Ok(())
    }

    #[test]
    fn an_unplugged_drive_is_not_mounted() {
        assert!(is_mounted(Path::new("/")));
        assert!(is_mounted(Path::new("/proc")));
        assert!(!is_mounted(Path::new("/nonexistent")));
        assert!(
            !is_mounted(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").as_path()),
            "a plain folder counted as a drive"
        );
    }

    /// Radarr and Seerr on a port of their own, wanting `key`.
    async fn stub() -> Result<String> {
        /// `value` for whoever has the key.
        fn keyed(headers: &Headers, value: Value) -> (StatusCode, Json<Value>) {
            if headers.get("x-api-key").is_some_and(|key| key == "key") {
                (StatusCode::OK, Json(value))
            } else {
                (StatusCode::UNAUTHORIZED, Json(Value::Null))
            }
        }
        let app = Router::new()
            .route(
                "/api/v3/queue",
                get(async |headers: Headers| keyed(&headers, json!({ "records": [] }))),
            )
            .route(
                "/api/v3/calendar",
                get(async |headers: Headers| keyed(&headers, json!([]))),
            )
            .route(
                "/api/v1/request",
                get(async |headers: Headers, uri: axum::http::Uri| {
                    let pending = uri.query().is_some_and(|query| query.contains("pending"));
                    keyed(
                        &headers,
                        if pending {
                            json!({ "results": [{ "type": "tv", "media": { "tmdbId": 7 },
                                                    "seasons": [{ "seasonNumber": 1 }] }] })
                        } else {
                            json!({ "results": [{ "type": "movie", "media": { "tmdbId": 8 } }] })
                        },
                    )
                }),
            )
            .route(
                "/api/v1/tv/7",
                get(async |headers: Headers| keyed(&headers, json!({ "name": "Shōgun" }))),
            )
            .route(
                "/api/v1/movie/8",
                get(async |headers: Headers| keyed(&headers, json!({ "title": "Flow" }))),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        tokio::spawn(async move { axum::serve(listener, app).await });
        Ok(format!("http://{address}/"))
    }

    /// An app at `url` whose key file, unique to `test`, holds `key`.
    fn app(url: &str, test: &str, key: &str) -> Result<AppConfig> {
        let key_file = std::env::temp_dir().join(format!(
            "{}-{}-media-{test}",
            env!("CARGO_PKG_NAME"),
            std::process::id()
        ));
        std::fs::write(&key_file, format!("{key}\n"))?;
        Ok(AppConfig {
            url: url.to_string(),
            key_file,
        })
    }

    #[tokio::test]
    async fn one_app_failing_leaves_the_others() -> Result<()> {
        let url = stub().await?;
        let mut reader = Reader::new(&MediaConfig {
            radarr: Some(app(&url, "right", "key")?),
            seerr: Some(app(&url, "seerr", "key")?),
            sonarr: Some(app(&url, "wrong", "guess")?),
            // Nothing listens on port 9 of the loopback.
            jellyfin: Some(app("http://127.0.0.1:9", "nowhere", "key")?),
            drive: Some("/nonexistent".to_string()),
            ..MediaConfig::default()
        })?;
        let media = reader.read().await;
        assert_eq!(media.playing, None);
        assert_eq!(media.downloads, Some(Vec::new()));
        assert_eq!(media.upcoming, Some(Vec::new()));
        assert_eq!(
            media.requests,
            Some(vec![
                Request {
                    title: "Shōgun, season 1".to_string(),
                    waiting: true,
                },
                Request {
                    title: "Flow".to_string(),
                    waiting: false,
                },
            ])
        );
        let error = |app: &str| media.errors.get(app).map(String::as_str);
        assert_eq!(error("jellyfin"), Some("refused the connection"));
        assert_eq!(error("sonarr"), Some("refused the API key"));
        assert_eq!(error("drive"), Some("/nonexistent isn't mounted"));
        assert_eq!(error("seerr"), None);
        Ok(())
    }
}
