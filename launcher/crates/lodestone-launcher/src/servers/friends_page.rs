//! The Friends page: a section to add someone, and one list of everyone, whether they
//! became friends by Minecraft name ([`super::online_friends`]) or by link
//! ([`super::friend_list`]). What's rarely needed is behind the gear
//! ([`settings_dialog`]) and in each friend's menu.

use std::sync::Arc;

use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, IntoElement, RenderImage, SharedString, Window,
    div, prelude::*,
};
use launcher_core::{
    account_friends::Change,
    friend_list::{FriendStatus as Status, lan, now, ops::LinkReply},
    ui_skin::SurfaceId,
};
use lodestone_ui::values::truncate::sanitize;
use uuid::Uuid;

use super::{
    Servers,
    extras::note,
    friend_list::{Head, expiry_label, hex, short},
    friend_list_view::{code_box, face, on_enter, same_name, warning, working},
    online_friends::{Person, Phase},
};
use crate::{
    components::{
        Button, ButtonSize, ButtonVariant, Dialog, Dropdown, Fact, FactLine, Icon, IconButton,
        ItemIcon, Kind, ListRow, NameGroup, NameItem, NameList, Num, ObjectChip, Toggle,
        a11y::{Accessible, Role},
        settings::{SettingRow, popover_panel},
    },
    i18n::{
        CommonMsg, FactMsg, FriendListMsg as L, FriendListPlural as LP, OnlineFriendsMsg as M, t,
        tr, trn,
    },
    skin::Skinned,
    theme::{colors, px, radius, weights},
};

/// A row of the page's card.
fn row() -> gpui::Div {
    div().flex().flex_row().items_center().gap_3().px_4().py_3()
}

/// One of the page's two sections: adding someone, and the list. Lines part its rows.
fn card(rows: impl IntoIterator<Item = AnyElement>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(radius::XL)
        .border_1()
        .border_color(crate::theme::ink::border())
        .bg(colors::GRAY_850)
        .surface(SurfaceId::Card)
        .children(rows.into_iter().enumerate().map(|(i, row)| {
            div()
                .when(i > 0, |this| {
                    this.border_t_1().border_color(crate::theme::ink::border())
                })
                .child(row)
        }))
}

/// A click that does `action`, for the dialogs, which are drawn outside the page.
fn on_page(
    servers: &Entity<Servers>,
    action: impl Fn(&mut Servers, &mut Context<Servers>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let servers = servers.clone();
    move |_, _, cx| servers.update(cx, &action)
}

/// A friend's face, or a stand-in as big, with a dot on its corner when they're online.
fn avatar(image: Option<Arc<RenderImage>>, online: bool) -> gpui::Div {
    div()
        .relative()
        .flex_none()
        .size(px(32.))
        .map(|this| match face(image, 32.) {
            Some(face) => this.child(face),
            None => this.child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(32.))
                    .rounded(radius::DEFAULT)
                    .bg(colors::GRAY_800)
                    .child(Icon::User.render(px(14.), colors::GRAY_500)),
            ),
        })
        .when(online, |this| {
            this.child(
                div()
                    .absolute()
                    .right(px(-4.))
                    .bottom(px(-4.))
                    .size(px(12.))
                    .rounded_full()
                    .border_2()
                    .border_color(colors::GRAY_850)
                    .bg(colors::GREEN_200),
            )
        })
}

/// A name, and under it what there is to know about them now.
fn who(name: SharedString, also: Option<SharedString>, status: SharedString) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .flex()
                .flex_row()
                .items_baseline()
                .gap_2()
                .child(
                    div()
                        .truncate()
                        .font_weight(weights::MEDIUMBOLD.into())
                        .text_color(crate::theme::ink::text())
                        .child(name),
                )
                .children(also.map(|also| note(also).truncate())),
        )
        .child(note(status))
}

impl Servers {
    pub(super) fn render_friends_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let list = &self.friend_list;
        let online = &self.online;
        let error = online.error.as_ref().map(|error| {
            row()
                .id("online-friends-error")
                .accessible(Role::Label, "online-friends-error", error.clone())
                .child(Icon::TriangleExclamation.render(px(14.), colors::YELLOW))
                .child(note(error.clone()).flex_1().min_w_0())
                .into_any_element()
        });
        let add = [self.add_row(cx).into_any_element()];
        let mut rows = self.friend_problems(cx);
        rows.extend(self.shared_lan_worlds());

        // what waits for an answer from this person
        for request in &online.lists.received {
            rows.push(self.request_row(request.uuid, cx));
        }
        for reply in list.waiting_replies() {
            rows.push(self.reply_row(reply, cx));
        }
        let people = self.people();
        for person in &people {
            rows.push(self.person_row(person, cx));
        }
        // what waits for one from someone else
        for request in &online.lists.sent {
            rows.push(self.sent_row(request.uuid, cx));
        }
        for link in &list.snapshot.book.links {
            if !online.is_pairing_link(&link.code) {
                rows.push(self.link_row(&link.code, link.expires, cx));
            }
        }
        if people.is_empty()
            && online.lists.received.is_empty()
            && online.lists.sent.is_empty()
            && list.open_error.is_none()
            && online.phase != Phase::Connecting
        {
            rows.push(
                row()
                    .id("friend-list-empty")
                    .justify_center()
                    .py_8()
                    .child(note(t(L::NoFriendsYet)))
                    .into_any_element(),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(card(add.into_iter().chain(error)).id("friend-add"))
            .when(!rows.is_empty(), |this| {
                this.child(card(rows).id("friend-list"))
            })
            // the page uses the Connect service setting: say when it isn't the default,
            // so testers don't forget
            .children(crate::shell::connect_service::custom_note().map(|relay| {
                note(relay)
                    .id("friend-list-dev-relay")
                    .px_4()
                    .text_color(colors::YELLOW)
            }))
            .into_any_element()
    }

    /// The section over the list: adding someone, or what has to happen before.
    fn add_row(&self, cx: &mut Context<Self>) -> gpui::Div {
        let online = &self.online;
        let add_link = |label: L| {
            Button::new("friend-list-add", t(label))
                .icon(Icon::Link)
                .on_click(cx.listener(|this, _, _, cx| this.open_add_friend(None, cx)))
        };
        let by_link = add_link(L::FriendLink).variant(ButtonVariant::Ghost);
        let bar = row();
        match &online.phase {
            Phase::Off if online.account.is_none() => bar
                .child(note(t(M::NeedsMicrosoft)).flex_1().min_w_0())
                .child(add_link(L::AddFriend).icon(Icon::Plus)),
            Phase::Off => bar
                .child(note(t(M::OffBody)).flex_1().min_w_0())
                .child(by_link)
                .child(
                    Button::new("online-friends-turn-on", t(M::TurnOn))
                        .variant(ButtonVariant::Primary)
                        .on_click(cx.listener(|this, _, _, cx| this.turn_on_online(cx))),
                ),
            Phase::Connecting | Phase::Reconnecting => bar
                .child(
                    working(t(if online.phase == Phase::Connecting {
                        M::Connecting
                    } else {
                        M::Reconnecting
                    }))
                    .flex_1(),
                )
                .child(by_link),
            Phase::Failed(error) => bar
                .child(
                    note(error.clone())
                        .flex_1()
                        .min_w_0()
                        .text_color(colors::RED_200),
                )
                .child(by_link)
                .child(
                    Button::new("online-friends-retry", t(CommonMsg::TryAgain))
                        .on_click(cx.listener(|this, _, _, cx| this.turn_on_online(cx))),
                ),
            Phase::Live => bar
                .child(
                    on_enter(
                        &cx.entity(),
                        online.input.clone().into_any_element(),
                        |this, cx| this.add_online_friend(cx),
                    )
                    .flex_1()
                    .min_w_0(),
                )
                .child(
                    Button::new("online-friends-add", t(CommonMsg::Add))
                        .loading(online.adding)
                        .disabled(online.adding)
                        .on_click(cx.listener(|this, _, _, cx| this.add_online_friend(cx))),
                )
                .child(by_link),
        }
    }

    /// Beside the page's title: asking about friends again, and the settings.
    pub(super) fn friends_page_buttons(&self, cx: &mut Context<Self>) -> gpui::Div {
        // friends by name say when they come online; the others have to be asked
        let list = &self.friend_list;
        let ask = list.opened
            && (self.online.phase != Phase::Live
                || !list.snapshot.book.links.is_empty()
                || self.people().iter().any(|p| p.player.is_none()));
        let refresh = ask.then(|| {
            IconButton::new("friend-list-refresh", Icon::ArrowsRotate)
                .label(t(CommonMsg::Refresh))
                .disabled(list.refreshing)
                .on_click(cx.listener(|this, _, _, cx| this.start_friend_refresh(cx)))
        });
        let settings = IconButton::new("friend-list-settings", Icon::Gear)
            .label(t(M::SettingsTitle))
            .on_click(cx.listener(|this, _, _, cx| this.open_friend_settings(cx)));
        div()
            .flex()
            .flex_row()
            .gap_2()
            .children(refresh)
            .child(settings)
    }

    /// The friend list didn't open, or some friends couldn't be checked.
    fn friend_problems(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let list = &self.friend_list;
        let mut rows = Vec::new();
        if let Some(error) = &list.open_error {
            rows.push(
                row()
                    .child(
                        note(format!("{}: {error}", t(L::OpenFailed)))
                            .flex_1()
                            .min_w_0()
                            .text_color(colors::RED_200),
                    )
                    .child(
                        Button::new("friend-list-retry", t(CommonMsg::TryAgain))
                            .size(ButtonSize::Slim)
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.reopen_friend_list(cx);
                            })),
                    )
                    .into_any_element(),
            );
        }
        // each friend that couldn't be checked, with why; problems not about one friend
        // under them
        let (named, general): (Vec<_>, Vec<_>) =
            list.problems.iter().partition(|(name, _)| name.is_some());
        if !named.is_empty() {
            let mut group = NameGroup::new(t(L::RefreshProblem));
            for (name, why) in named {
                group = group.item(
                    NameItem::new(sanitize(name.as_deref().unwrap_or_default(), 64))
                        .icon(ItemIcon::Failed)
                        .reason(why.clone()),
                );
            }
            let names = NameList::new("friend-list-problems")
                .group(group)
                .collapsed_after(5);
            rows.push(row().child(names).into_any_element());
        }
        rows.extend(general.into_iter().map(|(_, why)| {
            row()
                .child(Icon::TriangleExclamation.render(px(14.), colors::YELLOW))
                .child(note(why.clone()).flex_1().min_w_0())
                .into_any_element()
        }));
        rows
    }

    /// This person's worlds friends can join now, or why they can't.
    fn shared_lan_worlds(&self) -> Vec<AnyElement> {
        let share = &self.lan_share;
        if !share.enabled {
            return Vec::new();
        }
        let joined = match &share.state {
            Some(lan::LanHostState::Sharing { connected }) if *connected > 0 => {
                Some(*connected as u64)
            }
            _ => None,
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        for (i, world) in share.open.iter().enumerate() {
            let name = if world.name.is_empty() {
                t(L::LanWorld).to_string()
            } else {
                sanitize(&world.name, 120)
            };
            rows.push(
                row()
                    .child(
                        FactLine::row(("friend-list-lan-world", i))
                            .fact(Fact::new(
                                t(L::LanSharing),
                                ObjectChip::new(name).kind(Kind::World),
                            ))
                            .facts(joined.filter(|_| i == 0).map(|joined| {
                                Fact::icon(Icon::UserGroup, t(FactMsg::Joined), Num::count(joined))
                            })),
                    )
                    .into_any_element(),
            );
        }
        if let Some(problem) = self.lan_problem() {
            rows.push(
                row()
                    .child(Icon::TriangleExclamation.render(px(14.), colors::YELLOW))
                    .child(note(problem).flex_1().min_w_0())
                    .into_any_element(),
            );
        }
        rows
    }

    /// Why this person's LAN worlds can't be shared.
    fn lan_problem(&self) -> Option<String> {
        let share = &self.lan_share;
        match (&share.problem, &share.state) {
            // nothing to share with anyone yet: said in the settings
            (Some(problem), _) if problem == super::friend_list::NO_LIST => None,
            (Some(problem), _) => Some(tr!(L::LanProblem, error = problem)),
            (None, Some(lan::LanHostState::Problem(error))) if !share.open.is_empty() => {
                Some(tr!(L::LanProblem, error = error))
            }
            _ => None,
        }
    }

    pub(super) fn player_face(&self, player: &Uuid) -> Option<Arc<RenderImage>> {
        match self.friend_list.heads.get(player.as_bytes()) {
            Some(Head::Ready(image)) => Some(image.clone()),
            _ => None,
        }
    }

    /// A button that makes `change` about a player.
    fn online_action(
        &self,
        player: Uuid,
        id: &str,
        label: M,
        change: Change,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(
            SharedString::from(format!("online-friend-{}-{id}", player.simple())),
            t(label),
        )
        .size(ButtonSize::Slim)
        .variant(ButtonVariant::Ghost)
        .disabled(self.online.busy.contains(&player))
        .on_click(cx.listener(move |this, _, _, cx| this.change_online_friend(change, player, cx)))
    }

    /// Someone who asked to be friends.
    fn request_row(&self, player: Uuid, cx: &mut Context<Self>) -> AnyElement {
        let id = SharedString::from(format!("online-friend-{}", player.simple()));
        let name = self.online.shown_name(&player);
        let status = t(M::WantsToBeFriends);
        let block = ListRow::new(SharedString::from(format!("{id}-block")), t(M::Block))
            .icon(Icon::Xmark)
            .danger(true)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_friend_menu(None, cx);
                this.change_online_friend(Change::Block, player, cx)
            }));
        row()
            .id(id.clone())
            .accessible(Role::ListItem, id.clone(), format!("{name}: {status}"))
            .child(avatar(self.player_face(&player), false))
            .child(who(name.clone(), None, status.into()))
            .child(self.online_action(player, "decline", M::Decline, Change::Remove, cx))
            .child(
                self.online_action(player, "accept", M::Accept, Change::Accept, cx)
                    .variant(ButtonVariant::Primary),
            )
            .child(self.row_menu(id, name, vec![block], cx))
            .into_any_element()
    }

    /// Someone this person asked.
    fn sent_row(&self, player: Uuid, cx: &mut Context<Self>) -> AnyElement {
        let id = SharedString::from(format!("online-friend-{}", player.simple()));
        let name = self.online.shown_name(&player);
        let status = t(M::Waiting);
        row()
            .id(id.clone())
            .accessible(Role::ListItem, id, format!("{name}: {status}"))
            .child(avatar(self.player_face(&player), false))
            .child(who(name, None, status.into()))
            .child(self.online_action(player, "cancel", M::CancelRequest, Change::Remove, cx))
            .into_any_element()
    }

    /// A friend link nobody was accepted from yet.
    fn link_row(&self, code: &str, expires: u64, cx: &mut Context<Self>) -> AnyElement {
        let id = SharedString::from(format!("friend-link-{}", code.to_lowercase()));
        let code = code.to_string();
        let status = tr!(L::LinkExpires, time = expiry_label(expires));
        row()
            .id(id.clone())
            .accessible(Role::ListItem, id.clone(), t(L::FriendLink))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(32.))
                    .child(Icon::Link.render(px(14.), colors::GRAY_500)),
            )
            .child(who(t(L::FriendLink).into(), None, status.into()))
            .child(
                Button::new(SharedString::from(format!("{id}-cancel")), t(L::CancelLink))
                    .size(ButtonSize::Slim)
                    .variant(ButtonVariant::Ghost)
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.cancel_friend_link(&code, cx)),
                    ),
            )
            .into_any_element()
    }

    /// An answer to one of this person's links: who, their code, warnings, Accept.
    fn reply_row(&self, reply: &LinkReply, cx: &mut Context<Self>) -> AnyElement {
        let id = SharedString::from(format!(
            "friend-reply-{}-{}",
            reply.code.to_lowercase(),
            short(&reply.key)
        ));
        let busy = self.friend_list.busy.contains(&reply.key);
        let (accept_code, accept_key) = (reply.code.clone(), reply.key.clone());
        let (ignore_code, ignore_key) = (reply.code.clone(), reply.key.clone());
        let name = SharedString::from(sanitize(&reply.name, 64));
        // the profile is their launcher's word, and said so
        let plays_as = reply
            .player
            .as_ref()
            .filter(|p| !p.offline)
            .map(|p| tr!(L::SaysPlaysAs, name = p.name).into());
        row()
            .flex_col()
            .items_stretch()
            .id(id.clone())
            .accessible(
                Role::ListItem,
                id.clone(),
                format!("{name}: {}", t(L::ReplyFrom)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(avatar(self.friend_list.head(reply.player.as_ref()), false))
                    .child(
                        who(name, plays_as, t(L::ReplyFrom).into()).child(
                            note(tr!(L::SafetyCodeIs, code = reply.safety_code))
                                .id(SharedString::from(format!("{id}-code"))),
                        ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("{id}-ignore")), t(L::Ignore))
                            .size(ButtonSize::Slim)
                            .variant(ButtonVariant::Ghost)
                            .disabled(busy)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.ignore_friend_reply(&ignore_code, &ignore_key, cx)
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("{id}-accept")), t(L::Accept))
                            .size(ButtonSize::Slim)
                            .variant(ButtonVariant::Primary)
                            .loading(busy)
                            .disabled(busy)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.accept_friend_reply(&accept_code, &accept_key, cx)
                            })),
                    ),
            )
            .when(reply.answers > 1, |this| {
                this.child(warning(
                    trn!(LP::AnsweredTimes, reply.answers),
                    colors::YELLOW,
                ))
            })
            .when(!reply.same_name_as.is_empty(), |this| {
                this.child(same_name(&reply.same_name_as))
            })
            .into_any_element()
    }

    /// What there is to know about a friend now, and whether they're there.
    fn person_status(&self, person: &Person) -> (bool, String) {
        let list = &self.friend_list;
        let mut lan_open = false;
        let mut computers: Vec<String> = Vec::new();
        for friend in &person.friends {
            for core in friend.joinable_cores(now()) {
                let slot = (friend.key.clone(), hex(&core.fingerprint));
                if list.presence.get(&slot) != Some(&true) {
                    continue;
                }
                // their launcher shares only while a world is open to LAN
                if friend.is_launcher(&core.fingerprint) {
                    lan_open = true;
                } else {
                    computers.push(sanitize(&core.name, 64));
                }
            }
        }
        let sharing = lan_open || !computers.is_empty();
        let mut parts: Vec<String> = Vec::new();
        if person.online || !computers.is_empty() {
            parts.push(t(M::Online).into());
        }
        parts.extend(computers);
        if lan_open {
            parts.push(t(L::LanOpenStatus).into());
        }
        if parts.is_empty() {
            let status = person.friends.first().map(|f| f.status);
            parts.push(
                t(match (person.player, status) {
                    (Some(_), _) => return (false, self.with_hidden(person, t(M::Offline))),
                    (None, Some(Status::Pending)) => L::WaitingToConfirm,
                    (None, Some(Status::Retired)) => L::Retired,
                    // whether a friend by link is there only shows while they share
                    (None, _) => L::NotSharingNow,
                })
                .into(),
            );
        }
        (
            person.online || sharing,
            self.with_hidden(person, &parts.join(" · ")),
        )
    }

    fn with_hidden(&self, person: &Person, status: &str) -> String {
        if person.friends.iter().any(|f| f.hidden) {
            format!("{status} · {}", t(L::Hidden))
        } else {
            status.to_string()
        }
    }

    /// A friend: how they are now, their servers, and a menu with what can be done.
    fn person_row(&self, person: &Person, cx: &mut Context<Self>) -> AnyElement {
        let list = &self.friend_list;
        let id = SharedString::from(match (person.player, person.friends.first()) {
            (Some(player), _) => format!("online-friend-{}", player.simple()),
            (None, friend) => format!(
                "friend-list-{}",
                short(friend.map(|f| f.key.as_str()).unwrap_or_default())
            ),
        });
        let (online, status) = self.person_status(person);
        let face = person
            .player
            .and_then(|player| self.player_face(&player))
            .or_else(|| {
                let mut friends = person.friends.iter();
                friends.find_map(|f| list.head(f.minecraft()))
            });
        // the name they go by, beside a nickname
        let also = person
            .friends
            .iter()
            .find(|f| f.nickname.is_some())
            .map(|f| match person.player {
                Some(player) => self.online.shown_name(&player),
                None => sanitize(&f.name, 64).into(),
            });
        let keys = person.keys();
        let has_servers = keys.iter().any(|key| !list.cores_to_load(key).is_empty());
        let expanded = has_servers && keys.iter().any(|key| list.expanded.contains(key));
        let toggle = keys.clone();
        // a name like another friend's (after a rename too): in case someone is
        // pretending
        let clash = person
            .friends
            .iter()
            .find_map(|f| list.snapshot.name_clashes.get(&f.key));
        let new_computer = person
            .player
            .filter(|player| self.online.has_new_computer(player));
        let menu = self.person_menu(&id, person, cx);
        row()
            .flex_col()
            .items_stretch()
            .gap_2()
            .id(id.clone())
            .accessible(
                Role::ListItem,
                id.clone(),
                format!("{}: {status}", person.name),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(avatar(face, online))
                    .child(who(person.name.clone(), also, status.into()))
                    .when(has_servers, |this| {
                        this.child(
                            Button::new(SharedString::from(format!("{id}-servers")), t(L::Servers))
                                .size(ButtonSize::Slim)
                                .variant(ButtonVariant::Ghost)
                                .icon_right(if expanded {
                                    Icon::ChevronDown
                                } else {
                                    Icon::ChevronRight
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_friend(&toggle, cx)
                                })),
                        )
                    })
                    .child(self.row_menu(id.clone(), person.name.clone(), menu, cx)),
            )
            .children(clash.map(|names| same_name(names).pl(px(44.))))
            .children(new_computer.map(|player| {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .pl(px(44.))
                    .child(
                        note(t(M::NewComputer))
                            .flex_1()
                            .min_w_0()
                            .text_color(colors::YELLOW),
                    )
                    .child(
                        Button::new(
                            SharedString::from(format!("{id}-new-computer")),
                            t(CommonMsg::Ok),
                        )
                        .size(ButtonSize::Slim)
                        .variant(ButtonVariant::Ghost)
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.seen_new_computer(player, cx)),
                        ),
                    )
            }))
            .when(expanded, |this| {
                this.child(self.friend_servers_panel(person, &id, cx))
            })
            .into_any_element()
    }

    /// A row's "…" button and, while it's open, its menu.
    fn row_menu(
        &self,
        row: SharedString,
        name: SharedString,
        items: Vec<ListRow>,
        cx: &mut Context<Self>,
    ) -> Dropdown {
        let open = self.friend_list.menu.as_ref() == Some(&row);
        let toggled = row.clone();
        let button = IconButton::new(SharedString::from(format!("{row}-menu")), Icon::Ellipsis)
            .label(format!("{}: {name}", t(CommonMsg::Menu)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_friend_menu(Some(toggled.clone()), cx)
            }));
        Dropdown::new(button).align_end().when(open, |this| {
            let close =
                cx.listener(|this: &mut Self, _: &(), _, cx| this.toggle_friend_menu(None, cx));
            let panel = popover_panel(SharedString::from(format!("{row}-menu-list")))
                .w(px(280.))
                .children(items);
            this.popover(
                SharedString::from(format!("{row}-menu-popover")),
                panel,
                move |window, cx| close(&(), window, cx),
            )
        })
    }

    fn person_menu(
        &self,
        id: &SharedString,
        person: &Person,
        cx: &mut Context<Self>,
    ) -> Vec<ListRow> {
        let item = |what: &str, label: SharedString, icon: Icon| {
            ListRow::new(SharedString::from(format!("{id}-{what}")), label).icon(icon)
        };
        let mut items = Vec::new();
        // a friend by link who could be one by name too
        let invited = person.friends.first().filter(|_| {
            person.player.is_none() && self.online.phase == Phase::Live && !person.name.is_empty()
        });
        if let Some(player) = invited.and_then(|f| f.minecraft())
            && self
                .friends_to_invite()
                .iter()
                .any(|(_, p)| p.uuid == player.uuid)
        {
            let uuid = Uuid::from_bytes(player.uuid);
            let label = tr!(M::RequestTo, name = player.name);
            items.push(
                item("invite", label.into(), Icon::Plus).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.toggle_friend_menu(None, cx);
                        this.change_online_friend(Change::Request, uuid, cx)
                    },
                )),
            );
        }
        // each computer added with a link has a code of its own
        let by_link: Vec<_> = person.friends.iter().filter(|f| f.by_link()).collect();
        for (i, friend) in by_link.iter().enumerate() {
            let label = if by_link.len() > 1 {
                format!("{} {}", t(L::CompareCodes), i + 1)
            } else {
                t(L::CompareCodes).to_string()
            };
            let key = friend.key.clone();
            items.push(
                item(&format!("verify-{i}"), label.into(), Icon::Key)
                    .when(friend.verified, |this| this.detail(t(L::Verified)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_friend_menu(None, cx);
                        this.open_friend_verify(&key, cx)
                    })),
            );
        }
        if !person.friends.is_empty() {
            let (rename, hide) = (person.keys(), person.keys());
            let hidden = person.friends.iter().any(|f| f.hidden);
            items.push(
                item("rename", t(CommonMsg::Rename).into(), Icon::Pen).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.toggle_friend_menu(None, cx);
                        this.open_friend_rename(rename.clone(), cx)
                    },
                )),
            );
            let (label, icon) = if hidden {
                (L::StopHiding, Icon::Eye)
            } else {
                (L::HideFromThem, Icon::EyeSlash)
            };
            items.push(item("hide", t(label).into(), icon).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.toggle_friend_menu(None, cx);
                    this.hide_from_friend(&hide, !hidden, cx)
                },
            )));
        }
        let (name, player, keys) = (person.name.clone(), person.player, person.keys());
        items.push(
            item("remove", t(L::RemoveFriend).into(), Icon::TrashCan)
                .danger(true)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_friend_menu(None, cx);
                    this.open_friend_remove(name.clone(), player, keys.clone(), cx)
                })),
        );
        if let Some(player) = person.player {
            items.push(
                item("block", t(M::Block).into(), Icon::Xmark)
                    .danger(true)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_friend_menu(None, cx);
                        this.change_online_friend(Change::Block, player, cx)
                    })),
            );
        }
        items
    }
}

/// What the gear on the Friends page opens.
pub(super) fn settings_dialog(
    servers: &Entity<Servers>,
    this: &Servers,
    dialog: Dialog,
    cx: &App,
) -> Dialog {
    let list = &this.friend_list;
    let book = &list.snapshot.book;
    let online = &this.online;
    let slim = |id: SharedString, label: &'static str| {
        Button::new(id, label)
            .size(ButtonSize::Slim)
            .variant(ButtonVariant::Ghost)
    };
    let mut rows: Vec<AnyElement> = Vec::new();

    // the Minecraft name until another is chosen
    let name = if book.name.is_empty() {
        this.my_profile(cx).map(|p| p.name).unwrap_or_default()
    } else {
        book.name.clone()
    };
    rows.push(
        SettingRow::new(t(L::NameTitle))
            .hint_opt((!name.is_empty()).then_some(name))
            .child(
                slim("friend-list-edit-name".into(), t(CommonMsg::Edit))
                    .on_click(on_page(servers, |this, cx| this.open_friend_name(cx))),
            )
            .into_any_element(),
    );

    let share = &this.lan_share;
    let share_hint = if !share.enabled {
        t(L::ShareLanBody).to_string()
    } else if share.problem.as_deref() == Some(super::friend_list::NO_LIST) {
        t(L::LanNoList).to_string()
    } else if let Some(problem) = this.lan_problem() {
        problem
    } else if share.open.is_empty() {
        t(L::LanNoneOpen).to_string()
    } else if share.open.iter().any(|w| w.online_mode == Some(true)) {
        t(L::LanOnlineMode).to_string()
    } else {
        t(L::ShareLanBody).to_string()
    };
    let toggle = servers.clone();
    rows.push(
        SettingRow::new(t(L::ShareLan))
            .hint(share_hint)
            .child(
                Toggle::new("friend-list-lan-toggle", share.enabled)
                    .label(t(L::ShareLan))
                    .on_change(move |value: &bool, _, cx| {
                        let value = *value;
                        toggle.update(cx, |this, cx| this.set_share_lan_worlds(value, cx))
                    }),
            )
            .into_any_element(),
    );

    // where friends see this person share from, each with Retire (a lost or stolen
    // computer)
    for core in &book.my_cores {
        let id = format!("friend-list-core-{}", short(&core.fingerprint));
        let fingerprint = core.fingerprint.clone();
        let (label, hint) = if core.source.as_deref() == Some(lan::LAN_SOURCE) {
            (t(L::LanFromHere).to_string(), None)
        } else {
            (sanitize(&core.name, 64), Some(t(L::SharingFrom)))
        };
        rows.push(
            SettingRow::new(label)
                .key(SharedString::from(id.clone()))
                .hint_opt(hint)
                .child(
                    slim(format!("{id}-retire").into(), t(L::RetireCore))
                        .on_click(on_page(servers, move |this, cx| {
                            this.open_friend_retire_core(&fingerprint, cx)
                        })),
                )
                .into_any_element(),
        );
    }

    for player in online.lists.blocked.iter().copied() {
        let id = format!("online-friend-{}", player.simple());
        rows.push(
            SettingRow::new(online.shown_name(&player))
                .key(SharedString::from(id.clone()))
                .hint(t(M::Blocked))
                .child(
                    slim(format!("{id}-unblock").into(), t(M::Unblock))
                        .disabled(online.busy.contains(&player))
                        .on_click(on_page(servers, move |this, cx| {
                            this.change_online_friend(Change::Unblock, player, cx)
                        })),
                )
                .into_any_element(),
        );
    }

    if online.phase != Phase::Off {
        let mut by_name = SettingRow::new(t(M::Title));
        if online.turning_off {
            by_name = by_name.hint(t(M::TurnOffBody)).below(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("online-friends-turn-off-keep", t(M::KeepFriends))
                            .size(ButtonSize::Slim)
                            .on_click(on_page(servers, |this, cx| this.turn_off_online(false, cx))),
                    )
                    .child(
                        Button::new("online-friends-turn-off-delete", t(M::DeleteFriends))
                            .size(ButtonSize::Slim)
                            .variant(ButtonVariant::Danger)
                            .on_click(on_page(servers, |this, cx| this.turn_off_online(true, cx))),
                    )
                    .child(
                        slim(
                            "online-friends-turn-off-cancel".into(),
                            t(CommonMsg::Cancel),
                        )
                        .on_click(on_page(servers, |this, cx| {
                            this.ask_turn_off_online(false, cx)
                        })),
                    ),
            );
        } else {
            by_name = by_name.hint(t(M::OnBody)).child(
                slim("online-friends-turn-off".into(), t(M::TurnOff))
                    .on_click(on_page(servers, |this, cx| {
                        this.ask_turn_off_online(true, cx)
                    })),
            );
        }
        rows.push(by_name.into_any_element());
    }
    // an identity to retire only once there is one
    if list.opened && !book.name.is_empty() {
        rows.push(
            SettingRow::new(t(L::Retire))
                .hint(t(L::RetireHint))
                .child(
                    Button::new("friend-list-retire", t(L::RetireCore))
                        .size(ButtonSize::Slim)
                        .variant(ButtonVariant::Danger)
                        .on_click(on_page(servers, |this, cx| this.open_friend_retire(cx))),
                )
                .into_any_element(),
        );
    }

    // codes are only for friends by link
    let by_link = book.friends.iter().any(|f| f.by_link())
        || book.links.iter().any(|l| !online.is_pairing_link(&l.code));
    dialog.child(
        div()
            .flex()
            .flex_col()
            .gap_4()
            .when(!list.snapshot.safety_code.is_empty() && by_link, |this| {
                this.child(div().flex().child(code_box(
                    "friend-list-safety-code",
                    t(L::YourSafetyCode),
                    &list.snapshot.safety_code,
                )))
            })
            .child(crate::components::settings::card(rows)),
    )
}
