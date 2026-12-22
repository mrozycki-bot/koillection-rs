use std::time::{Duration, Instant};

use serde::Deserialize;
use tokio::sync::RwLock;

const GITHUB_TAGS_URL: &str = "https://api.github.com/repos/koillection/koillection/tags";
const CACHE_TTL: Duration = Duration::from_secs(6 * 60 * 60);
const REQUEST_TIMEOUT: Duration = Duration::from_millis(2500);

#[derive(Debug, Clone)]
struct CachedRelease {
    latest_version: Option<String>,
    fetched_at: Instant,
}

#[derive(Debug, Deserialize)]
struct GithubTag {
    name: String,
}

/// Non-blocking, cached GitHub latest release checker (matching `LatestReleaseChecker.php`).
/// Gracefully handles offline/timeout failures without ever failing the admin dashboard.
pub struct LatestReleaseChecker {
    current_version: String,
    cache: RwLock<Option<CachedRelease>>,
    client: reqwest::Client,
}

impl LatestReleaseChecker {
    pub fn new(current_version: String) -> Self {
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .user_agent("koillection-rs")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            current_version,
            cache: RwLock::new(None),
            client,
        }
    }

    pub fn current_version(&self) -> &str {
        &self.current_version
    }

    pub async fn latest_version(&self) -> Option<String> {
        {
            let guard = self.cache.read().await;
            if let Some(ref cached) = *guard {
                if cached.fetched_at.elapsed() < CACHE_TTL {
                    return cached.latest_version.clone();
                }
            }
        }

        let fetched = self.fetch_latest_from_github().await;
        let mut guard = self.cache.write().await;
        *guard = Some(CachedRelease {
            latest_version: fetched.clone(),
            fetched_at: Instant::now(),
        });
        fetched
    }

    async fn fetch_latest_from_github(&self) -> Option<String> {
        let resp = self.client.get(GITHUB_TAGS_URL).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let body = resp.text().await.ok()?;
        let tags: Vec<GithubTag> = serde_json::from_str(&body).ok()?;
        tags.into_iter().next().map(|t| t.name)
    }
}

/// Compares dot-separated semver strings (ignoring leading `v`), returning `true` if `latest > current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.trim()
            .trim_start_matches(['v', 'V'])
            .split(['.', '-', '+'])
            .take(3)
            .map(|part| part.parse::<u64>().unwrap_or(0))
            .collect()
    };

    let cur = parse(current);
    let lat = parse(latest);
    let len = cur.len().max(lat.len());
    for i in 0..len {
        let c = *cur.get(i).unwrap_or(&0);
        let l = *lat.get(i).unwrap_or(&0);
        if l > c {
            return true;
        }
        if l < c {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_versions() {
        assert!(is_newer_version("1.5.0", "1.6.0"));
        assert!(is_newer_version("v1.5.2", "v1.5.10"));
        assert!(!is_newer_version("1.6.0", "1.6.0"));
        assert!(!is_newer_version("2.0.0", "1.9.9"));
    }
}
