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
//! - **Joining each other's servers**: once both launchers are open, they pair by
//!   themselves ([`launcher_core::account_pairing`]), and the friend is on the friend
//!   list too: the page shows them as one ([`Servers::people`]). Ending the friendship takes them off it again, if this put them
//!   there.
//! - **Names** are Mojang's, looked up by UUID and kept for a day.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use futures::{FutureExt as _, StreamExt as _};
use gpui::{
    AppContext as _, AsyncApp, Context, Entity, SharedString, Subscription, Task, WeakEntity,
};
use launcher_core::{
    Secret,
    account_friends::{self as api, Change, FriendLists, Live, LiveEvent},
    account_pairing::PairMessage,
    account_service::{self, AccountError, PlayerCertificate},
    friend_list::{Friend, FriendStatus, StatePlayer, now},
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

/// How long the launcher with the higher UUID leaves making the link to the other one. It
/// makes one itself when that didn't happen: the other's computer may be paired already,
/// with another computer of this person's.
const OTHER_OFFERS_FIRST: Duration = Duration::from_secs(60);
/// How often a link is offered to one friend: at most this many times while the launcher
/// is open, this far apart.
const MAX_OFFERS: u32 = 3;
const OFFER_AGAIN_AFTER: Duration = Duration::from_secs(45);
/// A person's computers this launcher pairs with.
const MAX_COMPUTERS: usize = 5;

/// One account's pairings on this computer.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Pairs {
    /// Friends' person keys on the friend list, one for each of their computers, and
    /// whether pairing put it there (it was a friend already otherwise).
    #[serde(default)]
    friends: BTreeMap<Uuid, BTreeMap<String, bool>>,
    /// The codes of the open links made for friends.
    #[serde(default)]
    links: BTreeMap<Uuid, String>,
    /// Friends who got another computer, until the person has seen it: the only sign of
    /// a key that isn't the friend's, for friends who have no safety code to compare.
    #[serde(default)]
    new_computers: BTreeSet<Uuid>,
}

impl Pairs {
    /// Notes that one of `friend`'s computers is on the friend list, `new` when it
    /// wasn't before. One known before keeps who put it there.
    fn paired(&mut self, friend: Uuid, key: String, new: bool) {
        let keys = self.friends.entry(friend).or_default();
        if new && !keys.is_empty() && !keys.contains_key(&key) {
            self.new_computers.insert(friend);
        }
        let made = keys.entry(key).or_insert(new);
        *made |= new;
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Saved {
    /// The accounts it's turned on for.
    #[serde(default)]
    on: BTreeSet<Uuid>,
    #[serde(default)]
    names: BTreeMap<Uuid, KnownName>,
    /// The person key the pairings are of: a new one starts over.
    #[serde(default)]
    person: String,
    #[serde(default)]
    pairs: BTreeMap<Uuid, Pairs>,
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
    /// Turn off was clicked: ask what to do with the friends.
    pub turning_off: bool,
    token: Option<Secret>,
    /// Signing in and listening. Dropping it closes the connection.
    connection: Option<Task<()>>,
    names_task: Option<Task<()>>,
    /// Names Mojang had no answer for in this run.
    nameless: HashSet<Uuid>,
    /// The friend list was looked at, so what's paired is known.
    pairs_known: bool,
    /// Links offered in this run: how often, and when last.
    offers: HashMap<Uuid, (u32, Instant)>,
    /// When friends whose launcher should offer were first seen unpaired.
    waiting_since: HashMap<Uuid, Instant>,
    pair_timer: Option<Task<()>>,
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
            turning_off: false,
            token: None,
            connection: None,
            names_task: None,
            nameless: HashSet::new(),
            pairs_known: false,
            offers: HashMap::new(),
            waiting_since: HashMap::new(),
            pair_timer: None,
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
        self.turning_off = false;
        self.pairs_known = false;
        self.offers.clear();
        self.waiting_since.clear();
        self.pair_timer = None;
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

    /// "Add" beside the field: asks the player named in it, or opens the friend link
    /// pasted into it.
    pub fn add_online_friend(&mut self, cx: &mut Context<Self>) {
        let name = self.online.input.read(cx).text().trim().to_string();
        // no player's name has a slash
        if name.contains('/') {
            self.online.error = None;
            self.online
                .input
                .update(cx, |input, cx| input.set_text("", cx));
            return self.open_add_friend(Some(name), cx);
        }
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

    /// Accept, Decline, Block and the like, from the page: what goes wrong shows there.
    pub fn change_online_friend(&mut self, change: Change, player: Uuid, cx: &mut Context<Self>) {
        self.online.error = None;
        let account = self.online.account;
        let changing = self.change_online(change, player, cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = changing.await {
                this.update(cx, |this, cx| {
                    if this.online.account == account {
                        this.online.error = Some(error);
                        cx.notify();
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// Makes `change` about a player at the service.
    pub(super) fn change_online(
        &mut self,
        change: Change,
        player: Uuid,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), SharedString>> {
        let Some(token) = self.online.token.clone() else {
            return Task::ready(Err(t(M::Reconnecting).into()));
        };
        if self.preview || !self.online.busy.insert(player) {
            return Task::ready(Ok(()));
        }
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
                    return Ok(());
                }
                this.online.busy.remove(&player);
                cx.notify();
                match result {
                    Ok(lists) => {
                        this.online_lists_after_change(lists, cx);
                        Ok(())
                    }
                    Err(err) => {
                        let invited = this.friends_to_invite();
                        let invited = invited.iter().find(|(_, p)| p.uuid == *player.as_bytes());
                        Err(match (&err, invited) {
                            (AccountError::Refused { code, .. }, Some((name, _)))
                                if code == "no_account" =>
                            {
                                tr!(M::InviteNoAccount, name = name).into()
                            }
                            _ => message(&err, &this.online.shown_name(&player)),
                        })
                    }
                }
            })
            .unwrap_or(Ok(()))
        })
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
        self.unpair_former_friends(cx);
        self.request_friend_heads(cx);
        self.request_online_names(cx);
        cx.notify();
    }

    fn online_event(&mut self, event: LiveEvent, cx: &mut Context<Self>) {
        match event {
            LiveEvent::Lists(lists) => {
                self.online.phase = Phase::Live;
                self.set_online_lists(lists, cx);
                self.look_at_pairs(cx);
            }
            LiveEvent::Presence { uuid, online } => {
                self.online.lists.set_online(uuid, online);
                self.pair_online(cx);
                // what they share changes with it
                if self.visible && self.friend_list.opened {
                    self.start_friend_refresh(cx);
                }
            }
            LiveEvent::Message { from, message } => match PairMessage::parse(&message) {
                Some(message) => self.pair_message(from, message, cx),
                None => log::info!("a friend's launcher said something this one doesn't know"),
            },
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
            this.update(cx, |this, cx| {
                this.online.names_task = None;
                this.online.save();
                this.note_accounts(cx);
            })
            .ok();
        }));
    }

    // -----------------------------------------------------------------------
    // Pairing (launcher_core::account_pairing)

    /// Looks at the friend list once a connection, making nothing, then pairs.
    fn look_at_pairs(&mut self, cx: &mut Context<Self>) {
        if self.online.pairs_known {
            return self.pair_online(cx);
        }
        let account = self.online.account;
        let looking = self.friend_peek(cx);
        cx.spawn(async move |this, cx| {
            let looked = looking.await;
            this.update(cx, |this, cx| {
                if this.online.account != account {
                    return;
                }
                match looked {
                    Ok(snapshot) => {
                        let person = snapshot.map(|s| s.key).unwrap_or_default();
                        this.online.pairs_are_of(&person);
                        this.online.pairs_known = true;
                        this.note_accounts(cx);
                        this.pair_online(cx);
                    }
                    Err(err) => log::warn!("not pairing with friends: {err}"),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Whether this computer still has to pair with `friend`. One taken off the friend
    /// list by hand stays off it.
    fn unpaired(&self, friend: &Uuid) -> bool {
        let keys = self.online.pairs().and_then(|p| p.friends.get(friend));
        keys.is_none_or(|keys| {
            keys.keys().all(|key| {
                self.friend_list
                    .friend(key)
                    .is_some_and(|f| f.status == FriendStatus::Pending)
            })
        })
    }

    /// Offers a link to each friend online that this computer isn't paired with.
    fn pair_online(&mut self, cx: &mut Context<Self>) {
        let Some(account) = self.online.account.filter(|_| self.online.pairs_known) else {
            return;
        };
        let now = Instant::now();
        let mut offer = Vec::new();
        let mut later = false;
        for friend in self.online.lists.friends.iter().filter(|f| f.online) {
            let uuid = friend.uuid;
            if !self.unpaired(&uuid) {
                continue;
            }
            let since = *self.online.waiting_since.entry(uuid).or_insert(now);
            let theirs_first = account > uuid && now - since < OTHER_OFFERS_FIRST;
            let (count, last) = match self.online.offers.get(&uuid) {
                Some((count, last)) => (*count, Some(*last)),
                None => (0, None),
            };
            if count >= MAX_OFFERS {
                continue;
            }
            later = true;
            if !theirs_first && last.is_none_or(|last| now - last >= OFFER_AGAIN_AFTER) {
                offer.push(uuid);
            }
        }
        for friend in offer {
            self.offer_pairing(friend, cx);
        }
        self.online.pair_timer = later.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(OFFER_AGAIN_AFTER).await;
                this.update(cx, |this, cx| this.pair_online(cx)).ok();
            })
        });
    }

    fn offer_pairing(&mut self, friend: Uuid, cx: &mut Context<Self>) {
        let offers = self.online.offers.entry(friend);
        let offered = offers.or_insert((0, Instant::now()));
        *offered = (offered.0 + 1, Instant::now());
        let code = self
            .online
            .pairs()
            .and_then(|p| p.links.get(&friend).cloned());
        let players = self.my_players(cx);
        let making = self.friend_op(
            cx,
            true,
            Box::new(move |friends| {
                async move {
                    friends.set_players(players)?;
                    friends.pairing_link(code.as_deref()).await
                }
                .boxed()
            }),
        );
        self.after_pairing_step(friend, making, cx, move |this, (code, link), _| {
            this.online.pairs_mut()?.links.insert(friend, code);
            Some(PairMessage::Link(link))
        });
    }

    /// A friend's launcher takes a step of the pairing.
    fn pair_message(&mut self, from: Uuid, message: PairMessage, cx: &mut Context<Self>) {
        // the service only passes on friends' messages; a friend just removed is no one
        if !self.online.lists.friends.iter().any(|f| f.uuid == from) || self.preview {
            return;
        }
        match message {
            PairMessage::Link(link) => {
                let keys = self.online.pairs().and_then(|p| p.friends.get(&from));
                if keys.is_some_and(|keys| keys.len() >= MAX_COMPUTERS) {
                    return;
                }
                let players = self.my_players(cx);
                let answering = self.friend_op(
                    cx,
                    true,
                    Box::new(move |friends| {
                        async move {
                            friends.set_players(players)?;
                            let answered = friends.answer_pairing(&link).await?;
                            Ok((answered, friends.me().to_hex()))
                        }
                        .boxed()
                    }),
                );
                self.after_pairing_step(from, answering, cx, move |this, (answered, me), _| {
                    this.online.paired(from, answered.friend, answered.new)?;
                    Some(PairMessage::Answered(me))
                });
            }
            PairMessage::Answered(key) => {
                let code = self
                    .online
                    .pairs()
                    .and_then(|p| p.links.get(&from).cloned());
                let accepted = key.clone();
                let confirming = self.friend_op(
                    cx,
                    false,
                    Box::new(move |friends| {
                        async move {
                            let new = friends.confirm_pairing(code.as_deref(), &accepted).await?;
                            Ok((new, friends.me().to_hex()))
                        }
                        .boxed()
                    }),
                );
                self.after_pairing_step(from, confirming, cx, move |this, (new, me), _| {
                    this.online.paired(from, key, new)?;
                    if new {
                        // used up
                        this.online.pairs_mut()?.links.remove(&from);
                    }
                    Some(PairMessage::Confirmed(me))
                });
            }
            // their first state is there now: it makes them a friend here too
            PairMessage::Confirmed(_) => self.friend_refresh(cx).detach(),
        }
    }

    /// Waits for a step, notes what it did (`then`), and tells the friend's launcher.
    /// After a step that failed, the link is offered again with the next try.
    fn after_pairing_step<T: 'static>(
        &mut self,
        friend: Uuid,
        step: Task<Result<T, String>>,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, T, &mut Context<Self>) -> Option<PairMessage> + 'static,
    ) {
        let account = self.online.account;
        let http = self.accounts.read(cx).http();
        cx.spawn(async move |this, cx| {
            let result = step.await;
            let say = this.update(cx, |this, cx| {
                if this.online.account != account {
                    return None;
                }
                let done = match result {
                    Ok(done) => done,
                    Err(err) => {
                        log::warn!("pairing with a friend: {err}");
                        if let Some(pairs) = this.online.pairs_mut() {
                            pairs.links.remove(&friend);
                        }
                        this.online.save();
                        return None;
                    }
                };
                let person = this.friend_list.snapshot.key.clone();
                this.online.pairs_are_of(&person);
                let message = then(this, done, cx)?;
                this.online.save();
                this.note_accounts(cx);
                cx.notify();
                Some((message, this.online.token.clone()?))
            });
            let Ok(Some((message, token))) = say else {
                return;
            };
            let told = cx
                .background_spawn(async move {
                    api::tell(&*http, &service(), &token, friend, &message.to_text()).await
                })
                .await;
            if let Err(err) = told {
                log::warn!("telling a friend's launcher to pair: {err}");
            }
        })
        .detach();
    }

    /// Writes on the friend list which account each friend that pairing put there was
    /// added by, for Lodestone Host to show. Not on one who was there already: an
    /// account friend can name any key, so that would let them pose as someone else.
    fn note_accounts(&mut self, cx: &mut Context<Self>) {
        let Some(pairs) = self.online.pairs() else {
            return;
        };
        let mut accounts = Vec::new();
        for (uuid, keys) in &pairs.friends {
            let Some(name) = self.online.name(uuid) else {
                continue;
            };
            let account = StatePlayer {
                name: name.to_string(),
                uuid: *uuid.as_bytes(),
                offline: false,
            };
            for key in keys.iter().filter(|(_, made)| **made).map(|(key, _)| key) {
                let friend = self.friend_list.friend(key);
                if friend.is_some_and(|f| f.account.as_ref() != Some(&account)) {
                    accounts.push((key.clone(), account.clone()));
                }
            }
        }
        if accounts.is_empty() {
            return;
        }
        let noting = self.friend_op(
            cx,
            false,
            Box::new(move |friends| async move { friends.set_accounts(&accounts) }.boxed()),
        );
        cx.spawn(async move |_, _| {
            if let Err(err) = noting.await {
                log::warn!("noting friends' accounts: {err}");
            }
        })
        .detach();
    }

    /// Friends on the friend list who aren't account friends (or asked) yet, with the
    /// Minecraft account their launcher says they play as. Nobody checked that claim, so
    /// a request to it is only sent when the person asks for it.
    pub(super) fn friends_to_invite(&self) -> Vec<(String, StatePlayer)> {
        let known: HashSet<Uuid> = self.online.lists.players().collect();
        let mut seen = HashSet::new();
        let friends = self.friend_list.snapshot.book.friends.iter();
        let mut invite: Vec<_> = friends
            .filter(|f| f.status == FriendStatus::Active && !f.hidden)
            .filter_map(|f| Some((f.display_name().to_string(), f.minecraft()?.clone())))
            .filter(|(_, player)| {
                let uuid = Uuid::from_bytes(player.uuid);
                !known.contains(&uuid) && self.online.account != Some(uuid) && seen.insert(uuid)
            })
            .collect();
        invite.sort_by_key(|(name, _)| name.to_lowercase());
        invite
    }

    /// Takes the people who aren't friends any more off the friend list, if pairing put
    /// them there.
    fn unpair_former_friends(&mut self, cx: &mut Context<Self>) {
        let friends: HashSet<Uuid> = self.online.lists.friends.iter().map(|f| f.uuid).collect();
        // added again, they're offered a link like anyone new
        self.online.offers.retain(|uuid, _| friends.contains(uuid));
        self.online
            .waiting_since
            .retain(|uuid, _| friends.contains(uuid));
        let Some(pairs) = self.online.pairs_mut() else {
            return;
        };
        let (kept, former): (BTreeMap<_, _>, BTreeMap<_, _>) = std::mem::take(&mut pairs.friends)
            .into_iter()
            .partition(|(uuid, _)| friends.contains(uuid));
        pairs.friends = kept;
        pairs.new_computers.retain(|uuid| friends.contains(uuid));
        let codes: Vec<String> = pairs
            .links
            .iter()
            .filter(|(uuid, _)| !friends.contains(uuid))
            .map(|(_, code)| code.clone())
            .collect();
        pairs.links.retain(|uuid, _| friends.contains(uuid));
        if former.is_empty() && codes.is_empty() {
            return;
        }
        self.online.save();
        for code in codes {
            self.friend_cancel_link(code, cx).detach();
        }
        for (key, made) in former.into_values().flatten() {
            if made {
                self.friend_remove(key, cx).detach();
            }
        }
    }

    /// "OK" on a friend's new computer.
    pub(super) fn seen_new_computer(&mut self, friend: Uuid, cx: &mut Context<Self>) {
        if let Some(pairs) = self.online.pairs_mut() {
            pairs.new_computers.remove(&friend);
        }
        if !self.preview {
            self.online.save();
        }
        cx.notify();
    }

    /// Alex, online in the screenshots, got another computer.
    #[cfg(feature = "screenshot")]
    pub fn preview_new_computer(&mut self, friend: Uuid) {
        self.online.paired(friend, "another".into(), true);
    }

    /// Made-up friends, for the offscreen screenshots: one of each kind. The one online
    /// has the friend list's `paired` as their computer.
    pub fn preview_online(&mut self, players: [(&str, u8); 5], paired: &str, turning_off: bool) {
        use launcher_core::account_friends::{FriendRequest, OnlineFriend};
        let [asking, online, offline, asked, blocked] = players.map(|(name, byte)| {
            let uuid = Uuid::from_bytes([byte; 16]);
            self.online.know(uuid, name.into());
            uuid
        });
        self.online.account = Some(Uuid::nil());
        self.online.paired(online, paired.to_string(), true);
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

    /// Someone signed in with Microsoft, who hasn't turned friends by name on.
    #[cfg(feature = "screenshot")]
    pub fn preview_microsoft(&mut self) {
        self.online.account = Some(Uuid::nil());
    }
}

/// Whether a friend by link says this is their Minecraft account.
fn plays_as(friend: &Friend, player: &Uuid) -> bool {
    friend
        .minecraft()
        .is_some_and(|p| p.uuid == *player.as_bytes())
}

/// Someone on the Friends page: an account friend with their computers on the friend
/// list, or a friend by link alone.
pub(super) struct Person<'a> {
    pub player: Option<Uuid>,
    /// Their launcher is open.
    pub online: bool,
    pub friends: Vec<&'a Friend>,
    pub name: SharedString,
}

impl Person<'_> {
    pub fn keys(&self) -> Vec<String> {
        self.friends.iter().map(|f| f.key.clone()).collect()
    }
}

impl Servers {
    /// Everyone on the Friends page, each once: those online or sharing first, then by
    /// name.
    pub(super) fn people(&self) -> Vec<Person<'_>> {
        let mut left = self.friend_list.sorted();
        let mut people = Vec::new();
        for friend in &self.online.lists.friends {
            let (theirs, others): (Vec<_>, Vec<_>) = left
                .into_iter()
                .partition(|f| self.online.is_computer_of(&friend.uuid, f));
            left = others;
            let nickname = theirs.iter().find_map(|f| f.nickname.clone());
            let name = match (nickname, self.online.name(&friend.uuid), theirs.first()) {
                (Some(nickname), ..) => nickname.into(),
                (None, None, Some(theirs)) => theirs.display_name().to_string().into(),
                _ => self.online.shown_name(&friend.uuid),
            };
            people.push(Person {
                player: Some(friend.uuid),
                online: friend.online && self.online.phase == Phase::Live,
                friends: theirs,
                name,
            });
        }
        people.extend(left.into_iter().map(|friend| Person {
            player: None,
            online: false,
            name: friend.display_name().to_string().into(),
            friends: vec![friend],
        }));
        people.sort_by_cached_key(|person| {
            let sharing = person
                .friends
                .iter()
                .any(|f| self.friend_list.online(f) == Some(true));
            (!(person.online || sharing), person.name.to_lowercase())
        });
        people
    }
}

impl OnlineFriends {
    fn pairs(&self) -> Option<&Pairs> {
        self.saved.pairs.get(&self.account?)
    }

    fn pairs_mut(&mut self) -> Option<&mut Pairs> {
        Some(self.saved.pairs.entry(self.account?).or_default())
    }

    fn paired(&mut self, friend: Uuid, key: String, new: bool) -> Option<()> {
        self.pairs_mut()?.paired(friend, key, new);
        Some(())
    }

    /// Whether to say that this friend got another computer.
    pub fn has_new_computer(&self, friend: &Uuid) -> bool {
        self.pairs()
            .is_some_and(|pairs| pairs.new_computers.contains(friend))
    }

    /// The pairings are of this person key; those of a retired one are void.
    fn pairs_are_of(&mut self, person: &str) {
        if self.saved.person != person {
            // the first key made is no change
            if !self.saved.person.is_empty() {
                self.saved.pairs.clear();
            }
            self.saved.person = person.to_string();
            self.save();
        }
    }

    /// Whether a friend link was made for pairing, so it isn't shown as one to send.
    pub fn is_pairing_link(&self, code: &str) -> bool {
        let pairs = self.saved.pairs.values();
        pairs.flat_map(|p| p.links.values()).any(|c| c == code)
    }

    /// The next player whose name to look up. Each is asked once a run.
    fn next_nameless(&self) -> Option<Uuid> {
        let now = now();
        self.lists.players().find(|uuid| {
            let known = self.saved.names.get(uuid);
            !self.nameless.contains(uuid)
                && known.is_none_or(|known| now.saturating_sub(known.at) >= NAME_FRESH_FOR)
        })
    }

    /// Whether an entry of the friend list is one of this account friend's computers.
    /// One that was there before pairing counts only if it says it plays as them too: an
    /// account friend can name any key, someone else's as well.
    fn is_computer_of(&self, player: &Uuid, friend: &Friend) -> bool {
        let pairs = self.pairs().and_then(|pairs| pairs.friends.get(player));
        pairs
            .and_then(|keys| keys.get(&friend.key))
            .is_some_and(|made| *made || plays_as(friend, player))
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
    #[test]
    fn says_when_a_friend_gets_another_computer() {
        let friend = Uuid::from_bytes([1; 16]);
        let mut pairs = Pairs::default();
        let mut says = |key: &str, new| {
            pairs.new_computers.clear();
            pairs.paired(friend, key.into(), new);
            pairs.new_computers.contains(&friend)
        };
        assert!(!says("first", true));
        assert!(!says("first", true), "paired again");
        assert!(!says("by link", false), "on the friend list before");
        assert!(says("second", true));
        assert!(!says("second", false));
    }

    /// An account friend can name anyone's key as their computer's, so an entry that was
    /// there before is theirs only if it says so too.
    #[test]
    fn a_friend_by_link_is_not_taken_over() {
        let (them, other) = (Uuid::from_bytes([1; 16]), Uuid::from_bytes([2; 16]));
        let mut friend = Friend::default();
        assert!(!plays_as(&friend, &them));
        friend.player = Some(StatePlayer {
            name: "Them".into(),
            uuid: *them.as_bytes(),
            offline: false,
        });
        assert!(plays_as(&friend, &them));
        assert!(!plays_as(&friend, &other));
    }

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

/// Two launchers at once, against a real service.
#[cfg(all(test, feature = "screenshot"))]
mod two_launchers {
    use super::*;

    struct Launcher {
        uuid: Uuid,
        servers: Entity<Servers>,
        _dir: tempfile::TempDir,
    }

    /// A launcher whose active account is signed in to the service already.
    fn launcher(person: &str, name: &str, cx: &mut gpui::TestAppContext) -> Launcher {
        use launcher_core::{MemorySecretStore, auth::MsaConfig, paths::DataDir};
        let (uuid, token) = person.split_once(':').unwrap();
        let uuid = Uuid::parse_str(uuid).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::at(dir.path());
        let store = MemorySecretStore::new();
        let session = account_service::AccountSession {
            account: uuid,
            token: Secret::new(token),
        };
        let device = api::DeviceKey::generate().unwrap();
        futures::executor::block_on(api::save_session(&data, &store, &session, &device)).unwrap();
        let saved = serde_json::json!({ "on": [uuid] });
        std::fs::write(dir.path().join(FILE_NAME), saved.to_string()).unwrap();
        let servers = cx.update(|cx| {
            let http = launcher_core::http::default_client().unwrap();
            let secrets = crate::accounts::Secrets::Memory(store);
            let accounts = cx.new(|cx| {
                let mut accounts = crate::accounts::Accounts::new(
                    data.clone(),
                    http,
                    MsaConfig::from_env(),
                    secrets,
                    false,
                    cx,
                );
                let mut account = launcher_core::accounts::Account::offline(name).unwrap();
                account.kind = launcher_core::accounts::AccountKind::Microsoft;
                account.uuid = uuid;
                accounts.insert_for_preview(account);
                accounts
            });
            let instances =
                cx.new(|cx| crate::instances::Instances::new(data, accounts.clone(), cx));
            cx.new(|cx| Servers::new(accounts, instances, cx))
        });
        servers.update(cx, |this, cx| this.sync_online(cx));
        Launcher {
            uuid,
            servers,
            _dir: dir,
        }
    }

    /// Runs both launchers until `done`, on the test's thread; the network is real.
    fn wait_for(
        what: &str,
        cx: &mut gpui::TestAppContext,
        mut done: impl FnMut(&mut gpui::TestAppContext) -> bool,
    ) {
        let began = Instant::now();
        loop {
            cx.run_until_parked();
            if done(cx) {
                println!("{what}: {:?}", began.elapsed());
                return;
            }
            assert!(began.elapsed() < Duration::from_secs(20), "never: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Run by services/connect/test/launcher.e2e.js, which starts the service and signs
    /// two people in. Skipped otherwise.
    #[test]
    fn two_launchers_become_friends_and_pair() {
        let Ok(people) = std::env::var("ONLINE_TEST_PEOPLE") else {
            return;
        };
        let mut cx = gpui::TestAppContext::single();
        let cx = &mut cx;
        cx.executor().allow_parking();
        let (ana, ben) = people.split_once(',').unwrap();
        let ana = launcher(ana, "Ana", cx);
        let ben = launcher(ben, "Ben", cx);
        let both = [&ana, &ben];
        let online = |l: &Launcher, cx: &mut gpui::TestAppContext| {
            l.servers.read_with(cx, |this, _| {
                (this.online.phase.clone(), this.online.lists.clone())
            })
        };
        let listed = |l: &Launcher, cx: &mut gpui::TestAppContext| -> Vec<FriendStatus> {
            l.servers.read_with(cx, |this, _| {
                let friends = &this.friend_list.snapshot.book.friends;
                friends.iter().map(|f| f.status).collect()
            })
        };
        wait_for("both are connected", cx, |cx| {
            both.iter().all(|l| online(l, cx).0 == Phase::Live)
        });

        ana.servers.update(cx, |this, cx| {
            this.change_online_friend(Change::Request, ben.uuid, cx)
        });
        wait_for("Ben sees the request", cx, |cx| {
            online(&ben, cx)
                .1
                .received
                .iter()
                .any(|r| r.uuid == ana.uuid)
        });
        ben.servers.update(cx, |this, cx| {
            this.change_online_friend(Change::Accept, ana.uuid, cx)
        });
        wait_for("both see the other online", cx, |cx| {
            both.iter().all(|l| {
                let friends = online(l, cx).1.friends;
                friends.len() == 1 && friends[0].online
            })
        });
        wait_for("both are paired", cx, |cx| {
            both.iter().all(|l| listed(l, cx) == [FriendStatus::Active])
        });

        // the page shows each once, with their computer
        let shown = |l: &Launcher, cx: &mut gpui::TestAppContext| -> Vec<(bool, usize)> {
            l.servers.read_with(cx, |this, _| {
                let people = this.people();
                people
                    .iter()
                    .map(|p| (p.player.is_some(), p.friends.len()))
                    .collect()
            })
        };
        for l in both {
            assert_eq!(shown(l, cx), [(true, 1)]);
        }

        // what Lodestone Host shows them by
        let account = |l: &Launcher, cx: &mut gpui::TestAppContext| {
            l.servers.read_with(cx, |this, _| {
                let friend = this.friend_list.snapshot.book.friends.first();
                friend.and_then(|f| Some(f.account.as_ref()?.uuid))
            })
        };
        for l in both {
            l.servers.update(cx, |this, cx| {
                this.online.know(ana.uuid, "Ana".into());
                this.online.know(ben.uuid, "Ben".into());
                this.note_accounts(cx);
            });
        }
        wait_for("both know which account the friend is", cx, |cx| {
            account(&ana, cx) == Some(*ben.uuid.as_bytes())
                && account(&ben, cx) == Some(*ana.uuid.as_bytes())
        });

        ben.servers.update(cx, |this, cx| {
            this.change_online_friend(Change::Remove, ana.uuid, cx)
        });
        wait_for("both friend lists are empty again", cx, |cx| {
            both.iter()
                .all(|l| online(l, cx).1.friends.is_empty() && listed(l, cx).is_empty())
        });

        // Friends by link, as before accounts: made here the way people do.
        fn op<T: Send + 'static>(
            l: &Launcher,
            cx: &mut gpui::TestAppContext,
            op: crate::servers::friend_list::FriendOp<T>,
        ) -> T {
            let task = l
                .servers
                .update(cx, |this, cx| this.friend_op(cx, true, op));
            let mut task = task.boxed_local();
            let mut done = None;
            wait_for("a friend list step", cx, |_| {
                done = task.as_mut().now_or_never();
                done.is_some()
            });
            done.unwrap().unwrap()
        }
        for l in both {
            let players = l.servers.update(cx, |this, cx| this.my_players(cx));
            op(
                l,
                cx,
                Box::new(move |f| async move { f.set_players(players) }.boxed()),
            );
        }
        let (code, link) = op(
            &ana,
            cx,
            Box::new(|f| async move { f.pairing_link(None).await }.boxed()),
        );
        let key = op(
            &ben,
            cx,
            Box::new(move |f| {
                async move { f.answer_link(&link).await.map(|_| f.me().to_hex()) }.boxed()
            }),
        );
        op(
            &ana,
            cx,
            Box::new(move |f| async move { f.accept_reply(&code, &key).await }.boxed()),
        );
        for l in [&ben, &ana] {
            l.servers
                .update(cx, |this, cx| this.friend_refresh(cx))
                .detach();
            wait_for("friends by link, to be asked here", cx, |cx| {
                listed(l, cx) == [FriendStatus::Active]
                    && l.servers
                        .read_with(cx, |this, _| this.friends_to_invite().len() == 1)
            });
        }

        // Asked and accepted, they're the same one friend on each list...
        ana.servers.update(cx, |this, cx| {
            let (_, player) = this.friends_to_invite().remove(0);
            assert_eq!(player.uuid, *ben.uuid.as_bytes());
            this.change_online_friend(Change::Request, ben.uuid, cx)
        });
        wait_for("Ben sees the second request", cx, |cx| {
            !online(&ben, cx).1.received.is_empty()
        });
        ben.servers.update(cx, |this, cx| {
            this.change_online_friend(Change::Accept, ana.uuid, cx)
        });
        wait_for("both know they were paired already", cx, |cx| {
            both.iter().all(|l| {
                l.servers.read_with(cx, |this, _| {
                    let pairs = this.online.pairs().unwrap();
                    let made = pairs.friends.values().flat_map(|keys| keys.values());
                    made.eq([&false])
                })
            })
        });
        for l in both {
            assert_eq!(listed(l, cx), [FriendStatus::Active]);
            assert_eq!(shown(l, cx), [(true, 1)]);
            assert_eq!(account(l, cx), None);
            l.servers
                .read_with(cx, |this, _| assert!(this.friends_to_invite().is_empty()));
        }
        // ...and stay friends by link when the friendship here ends
        ben.servers.update(cx, |this, cx| {
            this.change_online_friend(Change::Remove, ana.uuid, cx)
        });
        wait_for("they aren't friends here any more", cx, |cx| {
            both.iter().all(|l| online(l, cx).1.friends.is_empty())
        });
        for l in both {
            assert_eq!(listed(l, cx), [FriendStatus::Active]);
            assert_eq!(shown(l, cx), [(false, 1)]);
        }

        // "Remove friend" on one who's a friend both ways ends both
        ana.servers.update(cx, |this, cx| {
            this.change_online_friend(Change::Request, ben.uuid, cx)
        });
        wait_for("Ben sees the third request", cx, |cx| {
            !online(&ben, cx).1.received.is_empty()
        });
        ben.servers.update(cx, |this, cx| {
            this.change_online_friend(Change::Accept, ana.uuid, cx)
        });
        wait_for("Ana's friend is one person again", cx, |cx| {
            shown(&ana, cx) == [(true, 1)]
        });
        ana.servers.update(cx, |this, cx| {
            let people = this.people();
            let (name, player, keys) = (people[0].name.clone(), people[0].player, people[0].keys());
            drop(people);
            this.open_friend_remove(name, player, keys, cx);
            this.confirm_friend_remove(cx);
        });
        wait_for("Ana's page is empty", cx, |cx| {
            shown(&ana, cx).is_empty() && online(&ana, cx).1.friends.is_empty()
        });
    }
}
