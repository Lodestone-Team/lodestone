//! The messages, in English, by area. Each file defines its area's enums with
//! [`messages!`](crate::i18n::messages); the locales translate every variant.
//!
//! Write messages as the interface shows them, with `{name}` for what is filled in.
//! Product names (Lodestone, Minecraft, Modrinth, Fabric, Forge, NeoForge, Quilt,
//! Microsoft, Mojang) are never translated.

/// The Content tab: mods, resource packs and shader packs, and Modrinth's pages.
pub mod content;
/// The friend list on the Servers page: friend links, friends and their servers.
pub mod friend_list;
/// An instance's Settings tab, the new-instance dialog and their fields.
pub mod instance_settings;
/// Instances: playing, the console, imports and modpacks.
pub mod instances;
/// Friends added by Minecraft name, on the Friends page.
pub mod online_friends;
/// The Servers page, a server's page and the dialogs about hosts.
pub mod servers;
/// Minecraft's own option and key names, in Settings > Shared game settings.
pub mod shared_options;
/// The window's frame: top bar, sidebar, Play tab, the launcher's Settings, accounts
/// and the shared components.
pub mod shell;
/// The Worlds tab: worlds, backups and screenshots.
pub mod worlds;
