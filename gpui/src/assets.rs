//! The app's SVG icons, compiled in.
//!
//! The webview build draws its rail and window controls as inline SVG. Copying
//! the same paths keeps the chrome recognisably the same app rather than a
//! lookalike, and `include_bytes!` means the binary has no asset directory to
//! lose at install time.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

/// The icons, by the path `svg()` asks for.
const ICONS: &[(&str, &[u8])] = &[
    (
        "icons/files.svg",
        include_bytes!("../assets/icons/files.svg") as &[u8],
    ),
    (
        "icons/outline.svg",
        include_bytes!("../assets/icons/outline.svg") as &[u8],
    ),
    (
        "icons/search.svg",
        include_bytes!("../assets/icons/search.svg") as &[u8],
    ),
    (
        "icons/minimise.svg",
        include_bytes!("../assets/icons/minimise.svg") as &[u8],
    ),
    (
        "icons/maximise.svg",
        include_bytes!("../assets/icons/maximise.svg") as &[u8],
    ),
    (
        "icons/close.svg",
        include_bytes!("../assets/icons/close.svg") as &[u8],
    ),
    (
        "icons/refresh.svg",
        include_bytes!("../assets/icons/refresh.svg") as &[u8],
    ),
];

/// The asset source handed to `Application::with_assets`.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(*name))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_embedded_and_loadable() {
        for (path, bytes) in ICONS {
            assert!(!bytes.is_empty(), "{path} is empty");
            let loaded = Assets.load(path).expect("load").expect("present");
            assert_eq!(&loaded[..], *bytes);
        }
    }

    #[test]
    fn an_unknown_path_is_absent_rather_than_an_error() {
        // gpui asks for fonts and other assets too; a missing one must not be
        // an error, or the app panics on a path we do not ship.
        assert!(Assets.load("icons/nope.svg").expect("load").is_none());
    }

    #[test]
    fn listing_a_prefix_returns_the_rail_icons() {
        let listed = Assets.list("icons/").expect("list");
        assert_eq!(listed.len(), ICONS.len());
    }
}
