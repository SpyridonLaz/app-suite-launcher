//! Release versions: tags are SemVer, optionally prefixed with `v` (`v1.2.0`).

use semver::Version;

/// `v1.2.3` / `1.2.3` → a version. Anything else (`latest`, `1.2`, `release-3`) → `None`.
pub fn parse_tag(tag: &str) -> Option<Version> {
    let tag = tag.trim();
    let bare = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    Version::parse(bare).ok()
}

/// The highest version among `tags`. Pre-releases (`1.3.0-beta.1`) count only when asked for;
/// tags that aren't SemVer are ignored. Versions are compared by SemVer precedence, so build
/// metadata (`+build.2`) never makes one newer; among equals the first tag listed wins.
pub fn latest<'a>(tags: impl IntoIterator<Item = &'a str>, include_prerelease: bool) -> Option<Version> {
    tags.into_iter()
        .filter_map(parse_tag)
        .filter(|v| include_prerelease || v.pre.is_empty())
        .reduce(|best, v| if v.cmp_precedence(&best).is_gt() { v } else { best })
}

/// Where an app stands, from what is installed and what the newest release is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateState {
    /// No release found and nothing installed: nothing to offer.
    Unavailable,
    NotInstalled {
        latest: Version,
    },
    /// Installed and current — also when the installed copy is newer than any release
    /// (a local build); the launcher never offers a downgrade on its own.
    Installed {
        installed: Version,
    },
    UpdateAvailable {
        installed: Version,
        latest: Version,
    },
}

/// Compared by SemVer precedence: `1.0.0+build.2` is not an update to `1.0.0`.
pub fn update_state(installed: Option<&Version>, latest: Option<&Version>) -> UpdateState {
    match (installed, latest) {
        (None, None) => UpdateState::Unavailable,
        (None, Some(l)) => UpdateState::NotInstalled { latest: l.clone() },
        (Some(i), Some(l)) if l.cmp_precedence(i).is_gt() => {
            UpdateState::UpdateAvailable { installed: i.clone(), latest: l.clone() }
        }
        (Some(i), _) => UpdateState::Installed { installed: i.clone() },
    }
}
