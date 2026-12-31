//! Lodestone Launcher's accounts, Microsoft sign-in, instances, data storage, and
//! the installing and launching of Minecraft.
//!
//! This crate has no GPUI dependency so it can be unit-tested on its own. The app
//! crate supplies the platform pieces: the keychain-backed [`SecretStore`], the
//! browser and the executor.
//!
//! Secrets (refresh and access tokens) are wrapped in [`Secret`], which never prints
//! its value. They are kept in the [`SecretStore`] or in memory only, and never
//! written to the JSON files in the data directory.

pub mod account_friends;
pub mod account_pairing;
pub mod account_service;
pub mod accounts;
pub mod auth;
pub mod configurator;
pub mod content;
pub mod cores;
pub mod data_move;
pub mod datapacks;
pub mod disk;
pub mod downloads;
pub mod export;
pub mod friend_list;
pub mod fsx;
pub mod game;
pub mod hero_cache;
pub mod http;
pub mod images;
pub mod import;
pub mod instances;
pub mod logging;
pub mod markdown;
pub mod mc_text;
pub mod modpack;
pub mod offline;
pub mod paths;
pub mod process_stats;
pub mod screenshots;
pub mod secret;
pub mod settings;
pub mod shared_options;
pub mod skin;
pub mod skin_model;
pub mod storage;
pub mod trace;
pub mod ui_skin;
pub mod update;
pub mod wording;
pub mod world_backups;
pub mod worlds;

pub use secret::{MemorySecretStore, Secret, SecretStore};

/// The User-Agent sent with every request. It identifies the app and its version
/// only, and carries no personal data.
pub const USER_AGENT: &str = concat!(
    "LodestoneLauncher/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/Lodestone-Team/lodestone)"
);

/// Offline accounts are a development aid. They are always available in debug builds
/// and with `LODESTONE_LAUNCHER_OFFLINE=1`; other builds offer them once Settings >
/// Developer > Accounts > "Offline accounts" is on
/// ([`settings::DeveloperSettings::offline_accounts`]).
pub fn offline_mode_enabled() -> bool {
    offline_mode_enabled_with(
        cfg!(debug_assertions),
        std::env::var_os("LODESTONE_LAUNCHER_OFFLINE").as_deref(),
    )
}

/// Random bytes from the operating system's generator.
pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    use rand::TryRngCore as _;
    let mut bytes = [0; N];
    rand::rngs::OsRng
        .try_fill_bytes(&mut bytes)
        .expect("the operating system's random number generator failed");
    bytes
}

fn offline_mode_enabled_with(debug_build: bool, env: Option<&std::ffi::OsStr>) -> bool {
    debug_build || env.is_some_and(|value| value == "1")
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    #[test]
    fn user_agent_names_the_app_and_version_only() {
        assert_eq!(
            USER_AGENT,
            format!(
                "LodestoneLauncher/{} (+https://github.com/Lodestone-Team/lodestone)",
                env!("CARGO_PKG_VERSION")
            )
        );
    }

    #[test]
    fn offline_mode_needs_a_debug_build_or_the_env_var() {
        assert!(offline_mode_enabled_with(true, None));
        assert!(offline_mode_enabled_with(false, Some(OsStr::new("1"))));
        assert!(!offline_mode_enabled_with(false, None));
        assert!(!offline_mode_enabled_with(false, Some(OsStr::new("0"))));
        assert!(!offline_mode_enabled_with(false, Some(OsStr::new("true"))));
    }
}
