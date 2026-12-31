//! Friends by Minecraft name, on the Friends page: a Lodestone account's friends
//! ([`launcher_core::account_friends`]), with live updates.
//!
//! - **Nothing happens until the person turns it on**: no sign-in, no connection. Which
//!   accounts have it on is in `<data>/online_friends.json`; the session is in the
//!   Keychain.
//! - **While it's on and the launcher is open**, one connection stays open, for the
//!   active Microsoft account. That's what "online" means to friends. The service sends
//!   the whole lists after each change, so the lists here are always the service's.
//! - **An ended session** (after 90 days) signs in again by itself, once; if that fails
//!   the section says why and offers to try again.
//! - **Names** are Mojang's, looked up by UUID and kept for a day.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    path::{Path, PathBuf},
};

use futures::StreamExt as _;
use gpui::{
    AppContext as _, AsyncApp, Context, Entity, SharedString, Subscription, Task, WeakEntity,
};
use launcher_core::{
    Secret,
    account_friends::{self as api, Change, FriendLists, Live, LiveEvent},
    account_service::{self, AccountError, PlayerCertificate},
    friend_list::now,
    storage,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Servers, friend_list::service};
use crate::{
    components::TextInput,
    i18n::{OnlineFriendsMsg as M, t, tr},
};

const FILE_NAME: &str = "online_friends.json";
/// How long a name is believed before Mojang is asked again.
const NAME_FRESH_FOR: u64 = 24 * 60 * 60;

#[derive(Clone, Default, Serialize, Deserialize)]
struct Saved {
    /// The accounts it's turned on for.
    #[serde(default)]
    on: BTreeSet<Uuid>,
    #[serde(default)]
    names: BTreeMap<Uuid, KnownName>,
}

#[derive(Clone, Serialize, Deserialize)]
struct KnownName {
    name: String,
    /// When Mojang said so (seconds since 1970).
    at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Off,
    /// Signing in, or waiting for the first lists.
    Connecting,
    Live,
    /// The connection dropped; the lists are as last heard.
    Reconnecting,
    Failed(SharedString),
}

pub struct OnlineFriends {
    file: PathBuf,
    saved: Saved,
    /// The active Microsoft account's UUID, which everything here is about.
    pub account: Option<Uuid>,
    pub phase: Phase,
    pub lists: FriendLists,
    pub input: Entity<TextInput>,
    /// A request is being sent to the player in the field.
    pub adding: bool,
    /// What went wrong with the last thing the person did.
    pub error: Option<SharedString>,
    /// Players something is being changed about.
    pub busy: HashSet<Uuid>,
    /// The friend whose Remove was clicked once.
    pub removing: Option<Uuid>,
    /// Turn off was clicked: ask what to do with the friends.
    pub turning_off: bool,
    token: Option<Secret>,
    /// Signing in and listening. Dropping it closes the connection.
    connection: Option<Task<()>>,
    names_task: Option<Task<()>>,
    /// Names Mojang had no answer for in this run.
    nameless: HashSet<Uuid>,
    _accounts: Option<Subscription>,
}

impl OnlineFriends {
    pub fn new(data_root: &Path, cx: &mut Context<Servers>) -> Self {
        let file = data_root.join(FILE_NAME);
        let saved = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|err| {
                log::warn!("couldn't read {}: {err}", file.display());
                Saved::default()
            }),
            Err(_) => Saved::default(),
        };
        let input = cx.new(|cx| {
            TextInput::new(cx)
                .with_placeholder(M::NamePlaceholder)
                .with_automation_id("online-friends-name")
        });
        Self {
            file,
            saved,
            account: None,
            phase: Phase::Off,
            lists: FriendLists::default(),
            input,
            adding: false,
            error: None,
            busy: HashSet::new(),
            removing: None,
            turning_off: false,
            token: None,
            connection: None,
            names_task: None,
            nameless: HashSet::new(),
            _accounts: None,
        }
    }

    pub fn watch_accounts(&mut self, subscription: Subscription) {
        self._accounts = Some(subscription);
    }

    fn save(&self) {
        let written = serde_json::to_vec_pretty(&self.saved)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| Ok(storage::write_atomic(&self.file, &bytes)?));
        if let Err(err) = written {
            log::warn!("couldn't save {}: {err:#}", self.file.display());
        }
    }

    /// The player's Minecraft name, if Mojang said.
    pub fn name(&self, uuid: &Uuid) -> Option<&str> {
        self.saved.names.get(uuid).map(|known| known.name.as_str())
    }

    /// The name to show for a player.
    pub fn shown_name(&self, uuid: &Uuid) -> SharedString {
        match self.name(uuid) {
            Some(name) => name.to_string().into(),
            None => t(M::UnknownPlayer).into(),
        }
    }

    /// Closes the connection and forgets what it told.
    fn stop(&mut self) {
        self.connection = None;
        self.token = None;
        self.phase = Phase::Off;
        self.lists = FriendLists::default();
        self.adding = false;
        self.error = None;
        self.busy.clear();
        self.removing = None;
        self.turning_off = false;
    }

    fn know(&mut self, uuid: Uuid, name: String) {
        self.saved.names.insert(uuid, KnownName { name, at: now() });
    }
}

/// What went wrong, for the person.
fn message(err: &AccountError, name: &str) -> SharedString {
    match err {
        AccountError::Refused { code, .. } if code == "no_account" => {
            tr!(M::NoAccount, name = name).into()
        }
        AccountError::Refused { code, .. } if code == "blocked" => {
            tr!(M::YouBlocked, name = name).into()
        }
        AccountError::Refused { code, .. } if code == "yourself" => t(M::Yourself).into(),
        AccountError::Refused { message, .. } => tr!(M::ActionFailed, error = message).into(),
        err => tr!(M::ActionFailed, error = err).into(),
    }
}

impl Servers {
    /// Follows the active account: connects if it's on for that one, and lets go of the
    /// connection of the one before.
    pub(super) fn sync_online(&mut self, cx: &mut Context<Self>) {
        if self.preview {
            return;
        }
        let account = self
            .accounts
            .read(cx)
            .active()
            .filter(|account| !account.is_offline())
            .map(|account| account.uuid);
        if self.online.account == account {
            return;
        }
        self.online.stop();
        self.online.account = account;
        if account.is_some_and(|account| self.online.saved.on.contains(&account)) {
            self.connect_online(cx);
        }
        cx.notify();
    }

    /// "Turn on", and "Try again".
    pub fn turn_on_online(&mut self, cx: &mut Context<Self>) {
        let Some(account) = self.online.account.filter(|_| !self.preview) else {
            return;
        };
        if self.online.saved.on.insert(account) {
            self.online.save();
        }
        self.connect_online(cx);
    }

    fn connect_online(&mut self, cx: &mut Context<Self>) {
        let Some(account) = self.online.account else {
            return;
        };
        self.online.phase = Phase::Connecting;
        self.online.connection = Some(cx.spawn(async move |this, cx| {
            if let Err(error) = stay_online(&this, account, cx).await {
                this.update(cx, |this, cx| {
                    this.online.token = None;
                    this.online.phase = Phase::Failed(tr!(M::Failed, error = error).into());
                    cx.notify();
                })
                .ok();
            }
        }));
        cx.notify();
    }

    /// The first click on Turn off, or Cancel after it.
    pub fn ask_turn_off_online(&mut self, ask: bool, cx: &mut Context<Self>) {
        self.online.turning_off = ask;
        cx.notify();
    }

    /// Turns it off on this computer, and with `delete` deletes the account from the
    /// service first. A plain turn-off works offline too; deleting must reach the
    /// service, so if it can't, everything stays as it was.
    pub fn turn_off_online(&mut self, delete: bool, cx: &mut Context<Self>) {
        let Some(account) = self.online.account.filter(|_| !self.preview) else {
            return;
        };
        self.online.error = None;
        let token = self.online.token.clone();
        let accounts = self.accounts.read(cx);
        let (http, secrets) = (accounts.http(), accounts.secrets().clone());
        let data = accounts.data_dir().clone();
        cx.spawn(async move |this, cx| {
            let store = secrets.store(cx);
            let token = match token {
                Some(token) => Some(token),
                None => api::read_session(&data, &*store, account)
                    .await
                    .ok()
                    .flatten(),
            };
            let result = match token {
                Some(token) => {
                    cx.background_spawn(async move {
                        if delete {
                            account_service::delete_account(&*http, &service(), &token).await
                        } else {
                            account_service::sign_out(&*http, &service(), &token).await
                        }
                    })
                    .await
                }
                None => Err(AccountError::Refused {
                    code: "signed_out".into(),
                    message: "Sign in again.".into(),
                }),
            };
            if delete && let Err(err) = &result {
                let error = message(err, "");
                this.update(cx, |this, cx| {
                    this.online.turning_off = false;
                    this.online.error = Some(error);
                    cx.notify();
                })
                .ok();
                return;
            }
            if let Err(err) = api::forget_session(&data, &*store, account).await {
                log::warn!("couldn't forget the Lodestone account's session: {err:#}");
            }
            this.update(cx, |this, cx| {
                this.online.saved.on.remove(&account);
                this.online.save();
                if this.online.account == Some(account) {
                    this.online.stop();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// "Send request" to the player named in the field.
    pub fn add_online_friend(&mut self, cx: &mut Context<Self>) {
        let name = self.online.input.read(cx).text().trim().to_string();
        let Some(token) = self.online.token.clone() else {
            return;
        };
        if name.is_empty() || self.online.adding || self.preview {
            return;
        }
        self.online.adding = true;
        self.online.error = None;
        cx.notify();
        let accounts = self.accounts.read(cx);
        let http = accounts.http();
        let endpoints = accounts.authenticator().config().endpoints.clone();
        let account = self.online.account;
        let typed = name.clone();
        let asking = cx.background_spawn(async move {
            let Some(player) = api::find_player(&*http, &endpoints, &name).await? else {
                return Ok(None);
            };
            let result =
                api::change(&*http, &service(), &token, Change::Request, player.uuid).await;
            Ok::<_, AccountError>(Some((player, result)))
        });
        cx.spawn(async move |this, cx| {
            let result = asking.await;
            this.update(cx, |this, cx| {
                if this.online.account != account {
                    return;
                }
                this.online.adding = false;
                let error = match result {
                    Ok(None) => Some(tr!(M::NoSuchPlayer, name = typed).into()),
                    Ok(Some((player, Err(err)))) => Some(message(&err, &player.name)),
                    Ok(Some((player, Ok(lists)))) => {
                        this.online.know(player.uuid, player.name);
                        this.online.save();
                        this.online
                            .input
                            .update(cx, |input, cx| input.set_text("", cx));
                        this.online_lists_after_change(lists, cx);
                        None
                    }
                    Err(err) => Some(message(&err, &typed)),
                };
                this.online.error = error;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Accept, Decline, Remove, Block and the like.
    pub fn change_online_friend(&mut self, change: Change, player: Uuid, cx: &mut Context<Self>) {
        self.online.removing = None;
        let Some(token) = self.online.token.clone() else {
            return;
        };
        if self.preview || !self.online.busy.insert(player) {
            return;
        }
        self.online.error = None;
        cx.notify();
        let http = self.accounts.read(cx).http();
        let account = self.online.account;
        let changing = cx.background_spawn(async move {
            api::change(&*http, &service(), &token, change, player).await
        });
        cx.spawn(async move |this, cx| {
            let result = changing.await;
            this.update(cx, |this, cx| {
                if this.online.account != account {
                    return;
                }
                this.online.busy.remove(&player);
                match result {
                    Ok(lists) => this.online_lists_after_change(lists, cx),
                    Err(err) => {
                        let name = this.online.shown_name(&player);
                        this.online.error = Some(message(&err, &name));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The first click on Remove, or Cancel after it.
    pub fn ask_remove_online(&mut self, player: Option<Uuid>, cx: &mut Context<Self>) {
        self.online.removing = player;
        cx.notify();
    }

    /// The lists a change answered with. While connected the connection brings them too,
    /// in order; an answer that was overtaken by a newer message mustn't undo it.
    fn online_lists_after_change(&mut self, lists: FriendLists, cx: &mut Context<Self>) {
        if self.online.phase != Phase::Live {
            self.set_online_lists(lists, cx);
        }
    }

    fn set_online_lists(&mut self, lists: FriendLists, cx: &mut Context<Self>) {
        self.online.lists = lists;
        self.request_friend_heads(cx);
        self.request_online_names(cx);
        cx.notify();
    }

    fn online_event(&mut self, event: LiveEvent, cx: &mut Context<Self>) {
        match event {
            LiveEvent::Lists(lists) => {
                self.online.phase = Phase::Live;
                self.set_online_lists(lists, cx);
            }
            LiveEvent::Presence { uuid, online } => self.online.lists.set_online(uuid, online),
            LiveEvent::Lost(why) => {
                log::info!("the friends connection was lost: {why}");
                self.online.phase = Phase::Reconnecting;
            }
            LiveEvent::SignedOut => self.online.phase = Phase::Connecting,
        }
        cx.notify();
    }

    /// Looks up, one at a time in the background, the names not known or a day old.
    fn request_online_names(&mut self, cx: &mut Context<Self>) {
        if self.preview || self.online.names_task.is_some() {
            return;
        }
        let accounts = self.accounts.read(cx);
        let http = accounts.http();
        let endpoints = accounts.authenticator().config().endpoints.clone();
        self.online.names_task = Some(cx.spawn(async move |this, cx| {
            // again after each name: the lists may have changed meanwhile
            while let Ok(Some(uuid)) = this.update(cx, |this, _| this.online.next_nameless()) {
                let (http, endpoints) = (http.clone(), endpoints.clone());
                let name = cx
                    .background_spawn(
                        async move { api::player_name(&*http, &endpoints, uuid).await },
                    )
                    .await;
                let updated = this.update(cx, |this, cx| {
                    match name {
                        Ok(Some(name)) => this.online.know(uuid, name),
                        Ok(None) => {}
                        Err(err) => log::warn!("looking up a friend's name: {err}"),
                    }
                    this.online.nameless.insert(uuid);
                    cx.notify();
                });
                if updated.is_err() {
                    return;
                }
            }
            this.update(cx, |this, _| {
                this.online.names_task = None;
                this.online.save();
            })
            .ok();
        }));
    }

    /// Made-up friends, for the offscreen screenshots: one of each kind.
    pub fn preview_online(&mut self, players: [(&str, u8); 5], turning_off: bool) {
        use launcher_core::account_friends::{FriendRequest, OnlineFriend};
        let [asking, online, offline, asked, blocked] = players.map(|(name, byte)| {
            let uuid = Uuid::from_bytes([byte; 16]);
            self.online.know(uuid, name.into());
            uuid
        });
        self.online.account = Some(Uuid::nil());
        self.online.phase = Phase::Live;
        self.online.turning_off = turning_off;
        self.online.lists = FriendLists {
            friends: vec![
                OnlineFriend {
                    uuid: offline,
                    online: false,
                },
                OnlineFriend {
                    uuid: online,
                    online: true,
                },
            ],
            received: vec![FriendRequest { uuid: asking }],
            sent: vec![FriendRequest { uuid: asked }],
            blocked: vec![blocked],
        };
    }
}

impl OnlineFriends {
    /// The next player whose name to look up. Each is asked once a run.
    fn next_nameless(&self) -> Option<Uuid> {
        let now = now();
        self.lists.players().find(|uuid| {
            let known = self.saved.names.get(uuid);
            !self.nameless.contains(uuid)
                && known.is_none_or(|known| now.saturating_sub(known.at) >= NAME_FRESH_FOR)
        })
    }

    /// The friends as the list shows them: online first, then by name.
    pub fn sorted_friends(&self) -> Vec<&launcher_core::account_friends::OnlineFriend> {
        let mut friends: Vec<_> = self.lists.friends.iter().collect();
        friends.sort_by_key(|f| {
            (
                !f.online,
                self.name(&f.uuid)
                    .map(str::to_lowercase)
                    .unwrap_or_default(),
                f.uuid,
            )
        });
        friends
    }
}

/// Signs `account` in if this computer has no session, then listens until the task is
/// dropped. An error is one the person should see.
async fn stay_online(
    this: &WeakEntity<Servers>,
    account: Uuid,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let closing = |_| String::new();
    let (http, secrets, data, endpoints) = this
        .read_with(cx, |this, cx| {
            let accounts = this.accounts.read(cx);
            (
                accounts.http(),
                accounts.secrets().clone(),
                accounts.data_dir().clone(),
                accounts.authenticator().config().endpoints.clone(),
            )
        })
        .map_err(closing)?;
    let store = secrets.store(cx);
    let mut saved = api::read_session(&data, &*store, account)
        .await
        .map_err(|err| err.to_string())?;
    loop {
        let fresh = saved.is_none();
        let token = match saved.take() {
            Some(token) => token,
            None => {
                let accounts = this
                    .read_with(cx, |this, _| this.accounts.clone())
                    .map_err(closing)?;
                let minecraft = accounts
                    .update(cx, |accounts, cx| accounts.launch_account(cx))
                    .await?;
                if minecraft.uuid != account {
                    // another account was made active: sync_online follows it
                    return Err(t(M::NeedsMicrosoft).into());
                }
                let device = api::device_key(&data, &*store, account)
                    .await
                    .map_err(|err| err.to_string())?;
                let (http, endpoints) = (http.clone(), endpoints.clone());
                let (session, device) = cx
                    .background_spawn(async move {
                        let certificate =
                            PlayerCertificate::fetch(&*http, &endpoints, &minecraft.access_token)
                                .await?;
                        let session = account_service::sign_in(
                            &*http,
                            &service(),
                            account,
                            &certificate,
                            &device,
                        )
                        .await?;
                        Ok::<_, AccountError>((session, device))
                    })
                    .await
                    .map_err(|err| err.to_string())?;
                api::save_session(&data, &*store, &session, &device)
                    .await
                    .map_err(|err| err.to_string())?;
                session.token
            }
        };
        let (_live, mut events) =
            Live::start(service(), token.clone()).map_err(|err| err.to_string())?;
        this.update(cx, |this, _| this.online.token = Some(token))
            .map_err(closing)?;
        let mut heard = false;
        while let Some(event) = events.next().await {
            heard |= matches!(event, LiveEvent::Lists(_));
            this.update(cx, |this, cx| this.online_event(event, cx))
                .map_err(closing)?;
        }
        // the session ended: sign in again, unless a new one was refused at once
        if fresh && !heard {
            return Err("the new session was refused".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_names_the_player() {
        let refused = |code: &str| AccountError::Refused {
            code: code.into(),
            message: "Why.".into(),
        };
        assert!(message(&refused("no_account"), "jeb_").contains("jeb_"));
        assert!(message(&refused("blocked"), "jeb_").contains("jeb_"));
        assert!(message(&refused("too_many_friends"), "jeb_").contains("Why."));
    }

    #[test]
    fn the_saved_file_may_be_from_another_version() {
        let saved: Saved = serde_json::from_str(r#"{"later": 1}"#).unwrap();
        assert!(saved.on.is_empty() && saved.names.is_empty());
    }
}
