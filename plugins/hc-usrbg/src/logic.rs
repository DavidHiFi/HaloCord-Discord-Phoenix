//! Where a USRBG banner lives and when it wins, with no Sunbird calls, so it tests on the host.

/// The list of everyone with a USRBG banner.
pub const LIST_URL: &str = "https://usrbg.is-hardly.online/users";

/// The banner picture of `user`, whose list entry is `etag`, as USRBG serves it.
#[must_use]
pub fn banner_url(endpoint: &str, bucket: &str, prefix: &str, user: u64, etag: &str) -> String {
    format!(
        "{}/{bucket}/{prefix}{user}?{etag}",
        endpoint.trim_end_matches('/')
    )
}

/// Whether the USRBG banner replaces what Discord sent: always, unless `nitro_first` and the
/// person has a banner of their own.
#[must_use]
pub fn replaces(nitro_first: bool, own: &[Option<&str>]) -> bool {
    !nitro_first || !own.iter().flatten().any(|hash| !hash.is_empty())
}

/// Whether a list fetched at `fetched` (ms) is older than `hours` at `now` (ms). A list never
/// fetched is stale, and 0 hours keeps the first one.
#[must_use]
pub fn stale(fetched: Option<u64>, now: u64, hours: f64) -> bool {
    let Some(fetched) = fetched else { return true };
    if hours <= 0.0 {
        return false;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "hours is small and positive"
    )]
    let span = (hours * 3_600_000.0) as u64;
    now.saturating_sub(fetched) >= span
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_the_banner_link() {
        assert_eq!(
            banner_url("https://usrbg.is-hardly.online/", "usrbg", "v2/", 42, "abc"),
            "https://usrbg.is-hardly.online/usrbg/v2/42?abc"
        );
    }

    #[test]
    fn nitro_banners_win_only_when_asked() {
        assert!(replaces(true, &[None, None]));
        assert!(replaces(true, &[Some(""), None]));
        assert!(!replaces(true, &[None, Some("a_1")]));
        assert!(replaces(false, &[Some("a_1"), Some("b")]));
    }

    #[test]
    fn refreshes_after_the_chosen_hours() {
        assert!(stale(None, 5, 6.0));
        assert!(!stale(Some(0), 3_600_000, 6.0));
        assert!(stale(Some(0), 6 * 3_600_000, 6.0));
        assert!(!stale(Some(0), u64::MAX, 0.0));
    }
}
