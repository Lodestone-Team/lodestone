//! How the friend list looks: its section on the Servers page, and its dialogs (see
//! [`super::friend_list`]).

use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, Entity, IntoElement, KeyDownEvent, RenderImage, SharedString, div,
    img, prelude::*,
};
use launcher_core::cores::connect::{SharedServer, server_instance};

use lodestone_ui::values::truncate::sanitize;

use super::{
    Servers,
    extras::note,
    facts,
    friend_list::{AddFriend, CoreServers, FriendDialog, FriendPrompt, hex},
    friends::{JoinStage, Liveness},
    friends_page::settings_dialog,
    online_friends::Person,
};
use crate::{
    components::{
        Button, ButtonSize, ButtonVariant, Checkbox, Dialog, Fact, FactLine, FactList, FactValue,
        Icon, Kind, KindIcon, LoadingDots, ObjectCard, StatusBadge,
        a11y::{Accessible, Role},
        readable::key_value,
    },
    i18n::{CommonMsg, FriendListMsg as M, OnlineFriendsMsg as OnlineMsg, ServersMsg, t, tr},
    theme::{self, Tone, colors, fonts, leading, px, radius, text, weights},
};

fn paragraph(value: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(theme::text_size(text::MEDIUM))
        .line_height(theme::line_height(text::MEDIUM, leading::NORMAL))
        .text_color(crate::theme::ink::secondary())
        .child(value.into())
}

/// A safety code, in a monospaced box so its groups line up.
pub(super) fn code_box(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    code: &str,
) -> gpui::Stateful<gpui::Div> {
    let id: SharedString = id.into();
    let label: SharedString = label.into();
    div()
        .id(id.clone())
        .accessible(Role::Label, id, format!("{label}: {code}"))
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_1()
        .px_3()
        .py_2()
        .rounded(radius::LG)
        .border_1()
        .border_color(crate::theme::ink::border())
        .bg(colors::GRAY_900)
        .child(note(label))
        .child(
            div()
                .font_family(fonts::mono())
                .text_size(theme::text_size(text::H3))
                .font_weight(weights::BOLD.into())
                .text_color(crate::theme::ink::text())
                .child(code.to_string()),
        )
}

/// A warning box with an icon.
pub(super) fn warning(body: impl Into<SharedString>, color: theme::Color) -> gpui::Div {
    div()
        .flex()
        .flex_row()
        .items_start()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(radius::LG)
        .border_1()
        .border_color(color.opacity(40))
        .bg(color.opacity(8))
        .child(
            div()
                .pt_0p5()
                .child(Icon::TriangleExclamation.render(px(13.), color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(theme::text_size(text::SMALL))
                .line_height(theme::line_height(text::SMALL, leading::NORMAL))
                .text_color(crate::theme::ink::text())
                .child(body.into()),
        )
}

/// Friends with the same name as someone, in case one is pretending.
pub(super) fn same_name(names: &[String]) -> gpui::Div {
    let names: Vec<String> = names.iter().map(|name| sanitize(name, 64)).collect();
    note(tr!(M::SameName, names = names.join(", "))).text_color(colors::YELLOW)
}

pub(super) fn working(label: impl Into<SharedString>) -> gpui::Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(LoadingDots)
        .child(note(label))
}

/// A Minecraft face (a skin's head), `size` pixels square: `None` without one, so
/// the caller draws what it did before.
pub(super) fn face(image: Option<Arc<RenderImage>>, size: f32) -> Option<gpui::Img> {
    image.map(|image| {
        img(image)
            .flex_none()
            .size(px(size))
            .rounded(radius::DEFAULT)
    })
}

/// The card that names a friend under a dialog's title, with their face when their
/// Minecraft profile is known.
fn friend_card(name: &str, face: Option<gpui::Img>) -> ObjectCard {
    let card = ObjectCard::new(sanitize(name, 64)).kind(Kind::Friend);
    match face {
        Some(face) => card.thumbnail(face),
        None => card,
    }
}

/// The card that names one of this person's computers (a host).
fn host_card(name: &str) -> ObjectCard {
    ObjectCard::new(sanitize(name, 64)).kind(Kind::Computer)
}

impl Servers {
    /// The servers a friend shares now, under their row. Computers that don't answer
    /// aren't listed; with more than one that does, each has its name.
    pub(super) fn friend_servers_panel(
        &self,
        person: &Person,
        id: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let list = &self.friend_list;
        let joining = matches!(
            self.friends.join.current().map(|p| &p.stage),
            Some(JoinStage::Connecting { .. } | JoinStage::Preparing { .. })
        );
        let now = launcher_core::friend_list::now();
        let mut cores = Vec::new();
        for friend in &person.friends {
            for core in friend.joinable_cores(now) {
                let slot = (friend.key.clone(), hex(&core.fingerprint));
                let online = list.presence.get(&slot).copied();
                let launcher = friend.is_launcher(&core.fingerprint);
                // their launcher shares worlds open to LAN, only while one is
                if online != Some(false) && (!launcher || online == Some(true)) {
                    cores.push((core.name.clone(), launcher, slot));
                }
            }
        }
        let several = cores.len() > 1;
        let mut panel = div().flex().flex_col().gap_2().pl(px(44.));
        for (name, launcher, slot) in cores {
            let (key, fingerprint) = &slot;
            let core_id = format!("{id}-{}", &fingerprint[..8]);
            let lan_host = launcher.then(|| person.name.to_string());
            let name: String = if launcher {
                t(M::LanWorlds).into()
            } else {
                sanitize(&name, 64)
            };
            let line = |child: AnyElement| {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .child(child)
            };
            let mut rows: Vec<AnyElement> = Vec::new();
            if several {
                rows.push(line(note(name.clone()).into_any_element()).into_any_element());
            }
            match list.servers.get(&slot) {
                Some(CoreServers::Loading) => rows.push(
                    line(working(t(M::LoadingServers)).into_any_element()).into_any_element(),
                ),
                Some(CoreServers::Failed(error)) => {
                    let checking = list.checking.contains(&slot);
                    let (key, fingerprint) = slot.clone();
                    let error = note(tr!(M::ServersFailed, error = error))
                        .flex_1()
                        .min_w_0()
                        .text_color(colors::YELLOW);
                    rows.push(
                        line(error.into_any_element())
                            .child(
                                Button::new(
                                    SharedString::from(format!("{core_id}-check")),
                                    t(CommonMsg::TryAgain),
                                )
                                .size(ButtonSize::Slim)
                                .variant(ButtonVariant::Ghost)
                                .loading(checking)
                                .disabled(checking)
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.check_friend_core(&key, &fingerprint, cx)
                                    },
                                )),
                            )
                            .into_any_element(),
                    );
                }
                Some(CoreServers::Loaded(servers)) if servers.is_empty() => rows
                    .push(line(note(t(M::NoServersShared)).into_any_element()).into_any_element()),
                Some(CoreServers::Loaded(servers)) => {
                    for server in servers {
                        rows.push(self.friend_server_row(
                            key,
                            fingerprint,
                            &core_id,
                            server,
                            joining,
                            lan_host.as_deref(),
                            cx,
                        ));
                    }
                }
                None => {
                    let (key, fingerprint) = slot.clone();
                    let show = Button::new(
                        SharedString::from(format!("{core_id}-load")),
                        t(M::ShowServers),
                    )
                    .size(ButtonSize::Slim)
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.friend_servers(key.clone(), fingerprint.clone(), cx)
                            .detach()
                    }));
                    rows.push(line(show.into_any_element()).into_any_element());
                }
            }
            panel = panel.child(
                div()
                    .id(SharedString::from(core_id.clone()))
                    .accessible(Role::Group, core_id.clone(), name)
                    .flex()
                    .flex_col()
                    .rounded(radius::LG)
                    .bg(colors::GRAY_900)
                    .children(rows.into_iter().enumerate().map(|(i, row)| {
                        div()
                            .when(i > 0, |this| {
                                this.border_t_1().border_color(crate::theme::ink::border())
                            })
                            .child(row)
                    })),
            );
        }
        panel.into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn friend_server_row(
        &self,
        key: &str,
        fingerprint: &str,
        core_id: &str,
        server: &SharedServer,
        joining: bool,
        // the friend's name, for a world they opened to LAN
        lan_host: Option<&str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let as_server = server_instance(server);
        // the players while it runs, then the game and its loader (a LAN world may not
        // say its version)
        let mut line: Vec<Fact> = Vec::new();
        if lan_host.is_none() {
            line.extend(facts::server_players(&as_server));
        }
        line.extend(
            facts::versions(&as_server)
                .into_iter()
                .skip(usize::from(server.game_version.is_empty())),
        );
        // what a friend needs to know before Play: the account, the mods
        let mut lan_notes: Vec<&'static str> = Vec::new();
        if lan_host.is_some() {
            if server.online_mode == Some(true) {
                lan_notes.push(t(M::LanNeedsMicrosoft));
            }
            if !matches!(server.loader.as_str(), "vanilla" | "") {
                lan_notes.push(t(M::LanModded));
            }
        }
        let instance: String = server
            .instance_uuid
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(36)
            .collect();
        let id = format!("{core_id}-{instance}");
        // Play and join turns on by itself: the server is asked again every few seconds
        // while it starts
        let liveness = Liveness::of_shared(server);
        let blocked = liveness.blocks_play();
        let (play_key, play_fp, play_server) =
            (key.to_string(), fingerprint.to_string(), server.clone());
        // an instance page's link to this server: its link's core is the server's id
        let link_id =
            launcher_core::cores::friends::friend_list_id(fingerprint, &server.instance_uuid);
        let magic_port = self
            .friends
            .list
            .iter()
            .find(|entry| entry.saved.id == link_id)
            .and_then(|entry| entry.saved.game_port);
        let overlay = self
            .highlight
            .as_ref()
            .is_some_and(|h| h.core == link_id)
            .then(|| self.highlight_overlay())
            .flatten();
        div()
            .id(SharedString::from(id.clone()))
            .accessible(Role::ListItem, id.clone(), server.name.clone())
            .relative()
            .children(overlay)
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(weights::MEDIUMBOLD.into())
                                    .text_color(crate::theme::ink::text())
                                    .child(if server.name.is_empty() {
                                        t(M::LanWorld).to_string()
                                    } else {
                                        sanitize(&server.name, 120)
                                    }),
                            )
                            .map(|this| {
                                if lan_host.is_some() {
                                    this.child(KindIcon::new(Kind::World).small())
                                        .child(StatusBadge::new(t(M::OpenNow), Tone::Success))
                                } else {
                                    this.child(facts::state_badge(as_server.state))
                                }
                            }),
                    )
                    .when(!line.is_empty(), |this| {
                        this.child(
                            FactLine::row(SharedString::from(format!("{id}-facts"))).facts(line),
                        )
                    })
                    .children(lan_notes.into_iter().map(note))
                    // the tunnel's address on this computer, the same every time
                    .children(magic_port.map(|port| {
                        let address = launcher_core::cores::friends::game_address(port);
                        super::friends_view::magic_field(
                            format!("magic-localhost-{id}"),
                            address,
                            t(ServersMsg::WhileConnected),
                        )
                    })),
            )
            .child(
                Button::new(
                    SharedString::from(format!("{id}-play")),
                    t(ServersMsg::Play),
                )
                .size(ButtonSize::Slim)
                .variant(ButtonVariant::Primary)
                // a stopped or starting server can't be joined yet
                .disabled(joining || blocked)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.play_friend_server(&play_key, &play_fp, &play_server, cx)
                })),
            )
            .into_any_element()
    }
}

/// An input that does `submit` on Enter.
pub(super) fn on_enter(
    servers: &Entity<Servers>,
    input: AnyElement,
    submit: fn(&mut Servers, &mut Context<Servers>),
) -> gpui::Div {
    let enter = servers.clone();
    div()
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "enter" {
                enter.update(cx, submit);
                cx.stop_propagation();
            }
        })
        .child(input)
}

fn error_note(error: &Option<SharedString>) -> Option<gpui::Div> {
    error.clone().map(|error| {
        note(error)
            .font_weight(weights::BOLD.into())
            .text_color(colors::RED_200)
    })
}

/// The friend list's dialog.
pub fn friend_list_dialog(
    servers: &Entity<Servers>,
    prompt: &FriendPrompt,
    cx: &App,
) -> AnyElement {
    let this = servers.read(cx);
    let close = servers.clone();
    let cancel = servers.clone();
    let cancel_button = move |label: &'static str| {
        let cancel = cancel.clone();
        Button::new("friend-dialog-cancel", label)
            .variant(ButtonVariant::Secondary)
            .on_click(move |_, _, cx| cancel.update(cx, |this, cx| this.close_friend_dialog(cx)))
    };
    let dialog = |id: &'static str, title: String| {
        let close = close.clone();
        Dialog::new(id, title, prompt.focus.clone())
            .width(px(560.))
            .on_close(move |_, cx| close.update(cx, |this, cx| this.close_friend_dialog(cx)))
    };
    let name_of = |key: &str| {
        this.friend_list
            .friend(key)
            .map(|f| f.display_name().to_string())
            .unwrap_or_default()
    };
    match &prompt.dialog {
        FriendDialog::Name {
            input,
            error,
            saving,
        } => {
            let save = servers.clone();
            let use_minecraft = servers.clone();
            // back to the Minecraft name, once another was chosen
            let book = &this.friend_list.snapshot.book;
            let minecraft_name = this.my_profile(cx).filter(|p| {
                !book.name.is_empty() && !(book.name_from_profile && p.name == book.name)
            });
            dialog("friend-name", t(M::NameTitle).into())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(paragraph(t(M::NameBody)))
                        .child(on_enter(
                            servers,
                            input.clone().into_any_element(),
                            |this, cx| this.save_friend_name(cx),
                        ))
                        .children(error_note(error)),
                )
                .footer(
                    Button::new("friend-name-save", t(CommonMsg::Save))
                        .variant(ButtonVariant::Primary)
                        .loading(*saving)
                        .disabled(*saving)
                        .on_click(move |_, _, cx| {
                            save.update(cx, |this, cx| this.save_friend_name(cx))
                        }),
                )
                .when(minecraft_name.is_some(), |this| {
                    this.footer(
                        Button::new("friend-name-minecraft", t(M::UseMinecraftName))
                            .variant(ButtonVariant::Ghost)
                            .disabled(*saving)
                            .on_click(move |_, _, cx| {
                                use_minecraft.update(cx, |this, cx| this.use_minecraft_name(cx))
                            }),
                    )
                })
                .footer(cancel_button(t(CommonMsg::Cancel)))
                .into_any_element()
        }
        FriendDialog::Add(add) => add_dialog(
            servers,
            this,
            add,
            dialog("friend-add", t(M::AddTitle).into()),
            cancel_button,
        ),
        FriendDialog::Settings => settings_dialog(
            servers,
            this,
            dialog("friend-settings", t(OnlineMsg::SettingsTitle).into()),
            cx,
        )
        .scroll_body(this.friend_list.settings_scroll.clone())
        .footer(cancel_button(t(CommonMsg::Done)))
        .into_any_element(),
        FriendDialog::Verify { key } => {
            let friend = this.friend_list.friend(key);
            let name = name_of(key);
            let verified = friend.is_some_and(|f| f.verified);
            let their_code = friend.map(|f| f.safety_code()).unwrap_or_default();
            let toggle = servers.clone();
            let toggle_key = key.clone();
            let their_face = face(
                this.friend_list.head(friend.and_then(|f| f.minecraft())),
                32.,
            );
            dialog("friend-verify", t(M::VerifyTitle).into())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(friend_card(&name, their_face))
                        .child(paragraph(t(M::VerifyBody)))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap_3()
                                .child(code_box(
                                    "friend-verify-yours",
                                    t(M::YourCode),
                                    &this.friend_list.snapshot.safety_code,
                                ))
                                .child(code_box(
                                    "friend-verify-theirs",
                                    t(M::TheirCode),
                                    &their_code,
                                )),
                        )
                        .child(
                            Checkbox::new("friend-verify-match", verified, t(M::CodesMatch))
                                .on_change(move |value, _, cx| {
                                    let value = *value;
                                    toggle.update(cx, |this, cx| {
                                        this.set_friend_verified(&toggle_key, value, cx)
                                    })
                                }),
                        ),
                )
                .footer(cancel_button(t(CommonMsg::Done)))
                .into_any_element()
        }
        FriendDialog::Rename { keys, input } => {
            let key = keys.first().map(String::as_str).unwrap_or_default();
            let chosen = this
                .friend_list
                .friend(key)
                .map(|f| f.name.clone())
                .unwrap_or_default();
            let save = servers.clone();
            let clear = servers.clone();
            dialog("friend-rename", t(M::RenameTitle).into())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(friend_card(&name_of(key), None).compact(true))
                        .child(paragraph(t(M::RenameBody)))
                        .child(
                            FactList::new("friend-rename-chosen")
                                .row(t(M::TheirName), FactValue::object(sanitize(&chosen, 64))),
                        )
                        .child(on_enter(
                            servers,
                            input.clone().into_any_element(),
                            |this, cx| this.save_friend_nickname(false, cx),
                        )),
                )
                .footer(
                    Button::new("friend-rename-save", t(CommonMsg::Save))
                        .variant(ButtonVariant::Primary)
                        .on_click(move |_, _, cx| {
                            save.update(cx, |this, cx| this.save_friend_nickname(false, cx))
                        }),
                )
                .footer(
                    Button::new("friend-rename-clear", t(M::UseTheirName))
                        .variant(ButtonVariant::Ghost)
                        .on_click(move |_, _, cx| {
                            clear.update(cx, |this, cx| this.save_friend_nickname(true, cx))
                        }),
                )
                .footer(cancel_button(t(CommonMsg::Cancel)))
                .into_any_element()
        }
        FriendDialog::Remove {
            name,
            player,
            keys,
            removing,
            error,
        } => {
            let remove = servers.clone();
            let list = &this.friend_list;
            let head = match player {
                Some(player) => this.player_face(player),
                None => {
                    let friend = keys.first().and_then(|key| list.friend(key));
                    list.head(friend.and_then(|f| f.minecraft()))
                }
            };
            let their_face = face(head, 32.);
            dialog("friend-remove", t(M::RemoveTitle).into())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(friend_card(name, their_face))
                        .child(paragraph(t(M::RemoveBody)))
                        .children(error_note(error)),
                )
                .footer(
                    Button::new("friend-remove-confirm", t(M::RemoveFriend))
                        .variant(ButtonVariant::Danger)
                        .loading(*removing)
                        .disabled(*removing)
                        .on_click(move |_, _, cx| {
                            remove.update(cx, |this, cx| this.confirm_friend_remove(cx))
                        }),
                )
                .footer(cancel_button(t(CommonMsg::Cancel)))
                .into_any_element()
        }
        FriendDialog::Retire {
            understood,
            retiring,
            error,
        } => {
            let retire = servers.clone();
            let tick = servers.clone();
            dialog("friend-retire", t(M::RetireTitle).into())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(paragraph(t(M::RetireBody)))
                        .child(warning(t(M::RetireWarning), colors::RED_200))
                        .child(
                            Checkbox::new(
                                "friend-retire-understood",
                                *understood,
                                t(M::RetireUnderstood),
                            )
                            .disabled(*retiring)
                            .on_change(move |value, _, cx| {
                                let value = *value;
                                tick.update(cx, |this, cx| this.set_retire_understood(value, cx))
                            }),
                        )
                        .children(error_note(error)),
                )
                .footer(
                    Button::new("friend-retire-confirm", t(M::RetireConfirm))
                        .variant(ButtonVariant::Danger)
                        .loading(*retiring)
                        .disabled(!*understood || *retiring)
                        .on_click(move |_, _, cx| {
                            retire.update(cx, |this, cx| this.confirm_friend_retire(cx))
                        }),
                )
                .footer(cancel_button(t(CommonMsg::Cancel)))
                .into_any_element()
        }
        FriendDialog::RetireCore {
            name,
            retiring,
            error,
            ..
        } => {
            let retire = servers.clone();
            dialog("friend-retire-core", t(M::RetireCoreTitle).into())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(host_card(name))
                        .child(paragraph(t(M::RetireCoreBody)))
                        .child(warning(t(M::RetireCoreWarning), colors::YELLOW))
                        .children(error_note(error)),
                )
                .footer(
                    Button::new("friend-retire-core-confirm", t(M::RetireCoreConfirm))
                        .variant(ButtonVariant::Danger)
                        .loading(*retiring)
                        .disabled(*retiring)
                        .on_click(move |_, _, cx| {
                            retire.update(cx, |this, cx| this.confirm_friend_retire_core(cx))
                        }),
                )
                .footer(cancel_button(t(CommonMsg::Cancel)))
                .into_any_element()
        }
    }
}

/// The Add friend dialog: make a link, or open one (its card first, then Add).
fn add_dialog(
    servers: &Entity<Servers>,
    this: &Servers,
    add: &AddFriend,
    dialog: Dialog,
    cancel_button: impl Fn(&'static str) -> Button,
) -> AnyElement {
    if let Some(name) = &add.added {
        return dialog
            .child(
                div()
                    .id("friend-add-done")
                    .accessible(
                        Role::Status,
                        "friend-add-done",
                        key_value(name, t(M::Added)),
                    )
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(friend_card(name, None))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_start()
                            .gap_3()
                            .child(Icon::CircleCheck.render(px(16.), colors::GREEN_300))
                            .child(paragraph(t(M::Added)).flex_1()),
                    ),
            )
            .footer(cancel_button(t(CommonMsg::Done)))
            .into_any_element();
    }
    let has_name = add.name_input.is_none();
    let mut body = div().flex().flex_col().gap_4();
    if let Some(input) = &add.name_input {
        let save = servers.clone();
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(paragraph(t(M::NeedNameFirst)))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            on_enter(servers, input.clone().into_any_element(), |this, cx| {
                                this.save_friend_name(cx)
                            })
                            .flex_1(),
                        )
                        .child(
                            Button::new("friend-add-save-name", t(CommonMsg::Save))
                                .variant(ButtonVariant::Primary)
                                .loading(add.saving_name)
                                .disabled(add.saving_name)
                                .on_click(move |_, _, cx| {
                                    save.update(cx, |this, cx| this.save_friend_name(cx))
                                }),
                        ),
                ),
        );
    }

    // a looked-up card: who it's from, and Add
    if let Some((_, preview)) = &add.preview {
        let back = servers.clone();
        let confirm = servers.clone();
        let player = preview.player.as_ref().filter(|p| !p.offline);
        let their_face = face(this.friend_list.head(player), 32.);
        let friend = friend_card(&preview.name, their_face);
        let card = div()
            .id("friend-add-card")
            .accessible(
                Role::Group,
                "friend-add-card",
                key_value(t(M::PreviewFrom), &preview.name),
            )
            .flex()
            .flex_col()
            .gap_3()
            .child(note(t(M::PreviewFrom)))
            .child(friend)
            .when(preview.already_friends, |this| {
                this.child(div().child(StatusBadge::new(t(M::AlreadyFriends), Tone::Warning)))
            })
            // the profile is the sender's word: said so, beside the face it draws
            .when_some(player, |this, player| {
                this.child(note(tr!(M::SaysPlaysAs, name = player.name)))
            })
            .child(code_box(
                "friend-add-code",
                t(M::TheirCode),
                &preview.safety_code,
            ))
            .child(note(t(M::PreviewCompare)))
            .when(!preview.same_name_as.is_empty(), |this| {
                this.child(same_name(&preview.same_name_as))
            })
            .children(error_note(&add.error));
        return dialog
            .child(body.child(card))
            .footer(
                Button::new("friend-add-confirm", t(CommonMsg::Add))
                    .variant(ButtonVariant::Primary)
                    .loading(add.adding)
                    .disabled(add.adding || !has_name || preview.already_friends)
                    .on_click(move |_, _, cx| {
                        confirm.update(cx, |this, cx| this.add_friend_from_link(cx))
                    }),
            )
            .footer(
                Button::new("friend-add-back", t(CommonMsg::Back))
                    .variant(ButtonVariant::Secondary)
                    .disabled(add.adding)
                    .on_click(move |_, _, cx| {
                        back.update(cx, |this, cx| this.clear_friend_preview(cx))
                    }),
            )
            .into_any_element();
    }

    // send a link
    let make = servers.clone();
    let copy = servers.clone();
    let mut send = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .font_weight(weights::BOLD.into())
                .text_color(crate::theme::ink::text())
                .child(t(M::SendLinkTitle)),
        )
        .child(note(t(M::SendLinkBody)));
    match &this.friend_list.made {
        Some(made) => {
            send = send
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .id("friend-add-link")
                                .accessible(Role::Label, "friend-add-link", made.link.clone())
                                .flex_1()
                                .min_w_0()
                                .px_3()
                                .py_2()
                                .rounded(radius::LG)
                                .border_1()
                                .border_color(crate::theme::ink::border())
                                .bg(colors::GRAY_900)
                                .font_family(fonts::mono())
                                .text_size(theme::text_size(text::SMALL))
                                .text_color(crate::theme::ink::text())
                                .truncate()
                                .child(made.link.clone()),
                        )
                        .child(
                            Button::new(
                                "friend-add-copy",
                                t(if add.copied {
                                    CommonMsg::Copied
                                } else {
                                    CommonMsg::Copy
                                }),
                            )
                            .icon(if add.copied { Icon::Check } else { Icon::Copy })
                            .on_click(move |_, _, cx| {
                                copy.update(cx, |this, cx| this.copy_friend_link(cx))
                            }),
                        ),
                )
                .child(note(t(M::LinkWorksOnce)));
        }
        None => {
            send = send.child(
                div().flex().flex_row().child(
                    Button::new("friend-add-make-link", t(M::MakeLink))
                        .icon(Icon::Link)
                        .loading(add.making)
                        .disabled(add.making || !has_name)
                        .on_click(move |_, _, cx| {
                            make.update(cx, |this, cx| this.make_friend_link(cx))
                        }),
                ),
            );
        }
    }

    // open their link
    let look = servers.clone();
    let open = div()
        .flex()
        .flex_col()
        .gap_2()
        .pt_3()
        .border_t_1()
        .border_color(crate::theme::ink::border())
        .child(
            div()
                .font_weight(weights::BOLD.into())
                .text_color(crate::theme::ink::text())
                .child(t(M::OpenLinkTitle)),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    on_enter(servers, add.input.clone().into_any_element(), |this, cx| {
                        this.look_up_friend_link(cx)
                    })
                    .flex_1(),
                )
                .child(
                    Button::new("friend-add-look-up", t(M::LookUp))
                        .loading(add.looking)
                        .disabled(add.looking)
                        .on_click(move |_, _, cx| {
                            look.update(cx, |this, cx| this.look_up_friend_link(cx))
                        }),
                ),
        )
        .children(error_note(&add.error));
    dialog
        .child(body.child(send).child(open))
        .footer(cancel_button(t(CommonMsg::Close)))
        .into_any_element()
}
