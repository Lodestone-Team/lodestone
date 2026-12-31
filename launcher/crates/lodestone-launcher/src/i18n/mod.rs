//! Translations of the launcher's interface.
//!
//! Every message is defined once, in English, as a variant of an area's enum in
//! [`en`]: [`ShellMsg::SettingsTitle`] and the like. Each locale (`fr`, `zh_hans`,
//! `zh_hant`) has a table per area: a `match` over that enum, so a message without a
//! translation does not compile. A unit test checks that every translation has the
//! same `{placeholders}` as the English.
//!
//! Lookups are a `match` on a `Copy` enum and return `&'static str`; nothing is
//! parsed or allocated, except by [`tr!`] and [`trn!`], which fill in placeholders.
//!
//! - [`t`]: a message as it is, `t(CommonMsg::Cancel)`.
//! - [`tr!`]: a message with `{name}` placeholders, `tr!(ShellMsg::Hello, name = user)`.
//! - [`trn!`]: a message with a count, picking the plural form the locale needs:
//!   `trn!(ShellPlural::Instances, count)`. `{count}` is filled in with the count,
//!   grouped as the locale writes numbers.
//! - [`Text`]: a label kept in a component (a text field's placeholder) that follows
//!   the language when it changes.
//! - [`format`]: numbers, sizes, dates and how long ago something was.
//!
//! The current locale is a global, so code on any thread formats in it. Changing
//! the language ([`apply`]) and redrawing the windows updates every view at once.
//!
//! The locale, [`Text`], [`format`], [`CommonMsg`] and [`FormatMsg`] live in
//! `lodestone_ui::i18n`, shared with Lodestone Host; this module adds the launcher's
//! own areas and re-exports the rest, so `crate::i18n` has everything.

pub mod en;
mod fr;
mod zh_hans;
mod zh_hant;

#[cfg(test)]
mod tests;

use std::fmt::Display;

#[cfg(test)]
use lodestone_ui::i18n::placeholders;
pub use lodestone_ui::i18n::{
    CommonMsg, CommonPlural, FactMsg, FormatMsg, FormatPlural, Language, Locale, Message,
    SharingMsg, SharingPlural, Text, ValueMsg, ValuePlural, apply, cjk_fallbacks, force, format,
    interpolate, locale, locale_fonts, resolve,
};

pub use en::{
    content::{ContentMsg, ContentPlural},
    friend_list::{FriendListMsg, FriendListPlural},
    instance_settings::{InstanceSettingsMsg, InstanceSettingsPlural},
    instances::{InstancesMsg, InstancesPlural},
    online_friends::{OnlineFriendsMsg, OnlineFriendsPlural},
    servers::{ServersMsg, ServersPlural},
    shared_options::{SharedOptionsMsg, SharedOptionsPlural},
    shell::{ShellMsg, ShellPlural},
    worlds::{WorldsMsg, WorldsPlural},
};

/// The text of a message in the current locale.
pub fn t(message: impl Into<Msg>) -> &'static str {
    message.into().text(locale())
}

/// The text of a plural message for `count`, in the current locale, with `{count}`
/// and the other placeholders filled in. Use it through [`trn!`].
pub fn plural(message: impl Into<Plural>, count: u64, args: &[(&str, &dyn Display)]) -> String {
    lodestone_ui::i18n::plural_of(message.into().forms(locale()), count, args)
}

/// A message with `{name}` placeholders filled in, in the current locale:
/// `tr!(ShellMsg::SignedInAs, name = account.username)`. Values are anything that
/// implements `Display`.
macro_rules! tr {
    ($message:expr $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::i18n::interpolate(
            $crate::i18n::t($message),
            &[$((stringify!($name), &$value as &dyn ::std::fmt::Display)),*],
        )
    };
}

/// A plural message for a count, with `{count}` and other placeholders filled in:
/// `trn!(ContentPlural::Mods, mods.len())`, `trn!(ContentPlural::ModsIn, n, name = x)`.
macro_rules! trn {
    ($message:expr, $count:expr $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::i18n::plural(
            $message,
            ($count) as u64,
            &[$((stringify!($name), &$value as &dyn ::std::fmt::Display)),*],
        )
    };
}

pub(crate) use {tr, trn};

pub(crate) use lodestone_ui::messages;

/// Joins the areas into [`Msg`] and [`Plural`], and looks each up in its locale's
/// table.
macro_rules! areas {
    ($( $area:ident => $msg:ident, $plural:ident; )*) => {
        /// Any message of any area, the shared ones (`lodestone_ui`'s) included.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Msg {
            Ui(lodestone_ui::i18n::Msg),
            $( $msg(en::$area::$msg), )*
        }

        /// Any plural message of any area.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Plural {
            Ui(lodestone_ui::i18n::Plural),
            $( $plural(en::$area::$plural), )*
        }

        impl Message for Msg {
            fn current(self) -> &'static str {
                self.text(locale())
            }
        }

        impl From<Msg> for Text {
            fn from(message: Msg) -> Self {
                Text::msg(message)
            }
        }

        impl From<CommonMsg> for Msg {
            fn from(message: CommonMsg) -> Self {
                Msg::Ui(message.into())
            }
        }

        impl From<FormatMsg> for Msg {
            fn from(message: FormatMsg) -> Self {
                Msg::Ui(message.into())
            }
        }

        impl From<SharingMsg> for Msg {
            fn from(message: SharingMsg) -> Self {
                Msg::Ui(message.into())
            }
        }

        impl From<FactMsg> for Msg {
            fn from(message: FactMsg) -> Self {
                Msg::Ui(message.into())
            }
        }

        impl From<ValueMsg> for Msg {
            fn from(message: ValueMsg) -> Self {
                Msg::Ui(message.into())
            }
        }

        impl From<ValuePlural> for Plural {
            fn from(message: ValuePlural) -> Self {
                Plural::Ui(message.into())
            }
        }

        impl From<CommonPlural> for Plural {
            fn from(message: CommonPlural) -> Self {
                Plural::Ui(message.into())
            }
        }

        impl From<FormatPlural> for Plural {
            fn from(message: FormatPlural) -> Self {
                Plural::Ui(message.into())
            }
        }

        impl From<SharingPlural> for Plural {
            fn from(message: SharingPlural) -> Self {
                Plural::Ui(message.into())
            }
        }

        $(
            impl From<en::$area::$msg> for Msg {
                fn from(message: en::$area::$msg) -> Self {
                    Msg::$msg(message)
                }
            }

            impl From<en::$area::$msg> for Text {
                fn from(message: en::$area::$msg) -> Self {
                    Text::msg(Msg::$msg(message))
                }
            }

            impl From<en::$area::$plural> for Plural {
                fn from(message: en::$area::$plural) -> Self {
                    Plural::$plural(message)
                }
            }
        )*

        impl Msg {
            /// The text in `locale`.
            pub fn text(self, locale: Locale) -> &'static str {
                match self {
                    Msg::Ui(message) => message.text(locale),
                    $( Msg::$msg(message) => match locale {
                        Locale::En => message.english(),
                        Locale::Fr => fr::$area::text(message),
                        Locale::ZhHans => zh_hans::$area::text(message),
                        Locale::ZhHant => zh_hant::$area::text(message),
                    }, )*
                }
            }

            /// "area::Variant", for the tests' messages.
            #[cfg(test)]
            fn name(self) -> String {
                match self {
                    Msg::Ui(message) => message.name(),
                    $( Msg::$msg(message) => format!("{}::{}", stringify!($msg), message.key()), )*
                }
            }

            /// Every message, for the tests and the settings search's English.
            fn all() -> Vec<Msg> {
                let mut all: Vec<Msg> =
                    lodestone_ui::i18n::Msg::all().into_iter().map(Msg::Ui).collect();
                $( all.extend(en::$area::$msg::ALL.iter().map(|m| Msg::$msg(*m))); )*
                all
            }
        }

        impl Plural {
            /// The singular and plural in `locale`.
            pub fn forms(self, locale: Locale) -> [&'static str; 2] {
                match self {
                    Plural::Ui(message) => message.forms(locale),
                    $( Plural::$plural(message) => match locale {
                        Locale::En => message.english(),
                        Locale::Fr => fr::$area::plural(message),
                        Locale::ZhHans => zh_hans::$area::plural(message),
                        Locale::ZhHant => zh_hant::$area::plural(message),
                    }, )*
                }
            }

            #[cfg(test)]
            fn name(self) -> String {
                match self {
                    Plural::Ui(message) => message.name(),
                    $( Plural::$plural(message) => format!("{}::{}", stringify!($plural), message.key()), )*
                }
            }

            #[cfg(test)]
            fn all() -> Vec<Plural> {
                let mut all: Vec<Plural> =
                    lodestone_ui::i18n::Plural::all().into_iter().map(Plural::Ui).collect();
                $( all.extend(en::$area::$plural::ALL.iter().map(|m| Plural::$plural(*m))); )*
                all
            }
        }
    };
}

areas! {
    shell => ShellMsg, ShellPlural;
    instances => InstancesMsg, InstancesPlural;
    instance_settings => InstanceSettingsMsg, InstanceSettingsPlural;
    content => ContentMsg, ContentPlural;
    worlds => WorldsMsg, WorldsPlural;
    servers => ServersMsg, ServersPlural;
    friend_list => FriendListMsg, FriendListPlural;
    online_friends => OnlineFriendsMsg, OnlineFriendsPlural;
    shared_options => SharedOptionsMsg, SharedOptionsPlural;
}

/// The English of `text`, a message as shown in the current locale, so a Settings
/// search finds "Mémoire" by "memory" (`settings::set_english_lookup`).
pub fn english_of(text: &str) -> Option<&'static str> {
    use lodestone_ui::components::settings::{EnglishIndex, english_in};
    static INDEX: EnglishIndex = std::sync::Mutex::new(None);
    english_in(
        &INDEX,
        |locale| {
            Msg::all()
                .into_iter()
                .map(|m| (m.text(locale), m.text(Locale::En)))
                .collect()
        },
        text,
    )
}
