//! How friends by Minecraft name look: a section on the Friends page (see
//! [`super::online_friends`]).

use gpui::{AnyElement, Context, IntoElement, SharedString, div, prelude::*};
use launcher_core::{account_friends::Change, ui_skin::SurfaceId};
use uuid::Uuid;

use super::{
    Servers,
    extras::note,
    friend_list_view::{face, on_enter, row, working},
    online_friends::Phase,
};
use crate::{
    components::{
        Button, ButtonSize, ButtonVariant, Icon,
        a11y::{Accessible, Role},
    },
    i18n::{CommonMsg, OnlineFriendsMsg as M, OnlineFriendsPlural as P, t, tr, trn},
    skin::Skinned,
    theme::{self, colors, fonts, px, radius, text, weights},
};

impl Servers {
    pub(super) fn render_online_friends(&self, cx: &mut Context<Self>) -> AnyElement {
        let online = &self.online;
        let on = online.phase != Phase::Off;
        let count = online.lists.friends.iter().filter(|f| f.online).count();
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .px_4()
            .py_3()
            .child(Icon::UserGroup.render(px(16.), colors::GRAY_400))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .id("online-friends-title")
                            .role(Role::Heading)
                            .aria_level(2)
                            .aria_label(t(M::Title))
                            .font_family(fonts::heading())
                            .text_size(theme::text_size(text::H3))
                            .font_weight(weights::BOLD.into())
                            .text_color(crate::theme::ink::text())
                            .child(t(M::Title)),
                    )
                    .child(if online.phase == Phase::Live && count > 0 {
                        note(trn!(P::OnlineNow, count as u64))
                    } else {
                        note(t(M::Hint))
                    }),
            )
            .when(on && !online.turning_off, |this| {
                this.child(
                    Button::new("online-friends-turn-off", t(M::TurnOff))
                        .size(ButtonSize::Slim)
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|this, _, _, cx| this.ask_turn_off_online(true, cx))),
                )
            });

        let mut body: Vec<AnyElement> = Vec::new();
        if online.turning_off {
            body.push(self.online_turn_off_row(cx));
        }
        match &online.phase {
            Phase::Off if online.account.is_none() => body.push(
                row()
                    .child(note(t(M::NeedsMicrosoft)).flex_1().min_w_0())
                    .into_any_element(),
            ),
            Phase::Off => body.push(
                row()
                    .child(note(t(M::OffBody)).flex_1().min_w_0())
                    .child(
                        Button::new("online-friends-turn-on", t(M::TurnOn))
                            .size(ButtonSize::Slim)
                            .variant(ButtonVariant::Primary)
                            .on_click(cx.listener(|this, _, _, cx| this.turn_on_online(cx))),
                    )
                    .into_any_element(),
            ),
            Phase::Connecting => {
                body.push(row().child(working(t(M::Connecting))).into_any_element());
            }
            Phase::Reconnecting => {
                body.push(row().child(working(t(M::Reconnecting))).into_any_element());
            }
            Phase::Failed(error) => body.push(
                row()
                    .child(
                        note(error.clone())
                            .flex_1()
                            .min_w_0()
                            .text_color(colors::RED_200),
                    )
                    .child(
                        Button::new("online-friends-retry", t(CommonMsg::TryAgain))
                            .size(ButtonSize::Slim)
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this, _, _, cx| this.turn_on_online(cx))),
                    )
                    .into_any_element(),
            ),
            Phase::Live => {}
        }
        if let Some(error) = &online.error {
            body.push(
                row()
                    .id("online-friends-error")
                    .accessible(Role::Label, "online-friends-error", error.clone())
                    .child(Icon::TriangleExclamation.render(px(13.), colors::YELLOW))
                    .child(note(error.clone()).flex_1().min_w_0())
                    .into_any_element(),
            );
        }
        if online.phase == Phase::Live {
            body.push(
                row()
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
                        Button::new("online-friends-add", t(M::SendRequest))
                            .icon(Icon::Plus)
                            .loading(online.adding)
                            .disabled(online.adding)
                            .on_click(cx.listener(|this, _, _, cx| this.add_online_friend(cx))),
                    )
                    .into_any_element(),
            );
        }
        let lists = &online.lists;
        for request in &lists.received {
            let actions = vec![
                self.online_action(request.uuid, "accept", M::Accept, Change::Accept, cx),
                self.online_action(request.uuid, "decline", M::Decline, Change::Remove, cx),
                self.online_action(request.uuid, "block", M::Block, Change::Block, cx),
            ];
            body.push(self.online_row(request.uuid, colors::YELLOW, M::WantsToBeFriends, actions));
        }
        for friend in online.sorted_friends() {
            let (dot, status) = if friend.online && online.phase == Phase::Live {
                (colors::GREEN_200, M::Online)
            } else {
                (colors::GRAY_500, M::Offline)
            };
            let uuid = friend.uuid;
            let actions = if online.removing == Some(uuid) {
                vec![
                    self.online_action(uuid, "remove-yes", M::ReallyRemove, Change::Remove, cx),
                    self.online_action(uuid, "block", M::Block, Change::Block, cx),
                    Button::new("online-friends-remove-cancel", t(CommonMsg::Cancel))
                        .size(ButtonSize::Slim)
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|this, _, _, cx| this.ask_remove_online(None, cx))),
                ]
            } else {
                vec![
                    Button::new(
                        SharedString::from(format!("online-friend-{}-remove", uuid.simple())),
                        t(M::Remove),
                    )
                    .size(ButtonSize::Slim)
                    .variant(ButtonVariant::Ghost)
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.ask_remove_online(Some(uuid), cx)),
                    ),
                ]
            };
            body.push(self.online_row(uuid, dot, status, actions));
        }
        for request in &lists.sent {
            let cancel =
                self.online_action(request.uuid, "cancel", M::CancelRequest, Change::Remove, cx);
            body.push(self.online_row(request.uuid, colors::GRAY_500, M::Waiting, vec![cancel]));
        }
        if online.phase == Phase::Live
            && lists.friends.is_empty()
            && lists.received.is_empty()
            && lists.sent.is_empty()
        {
            body.push(
                row()
                    .id("online-friends-empty")
                    .py_3()
                    .child(note(t(M::Empty)).flex_1().min_w_0())
                    .into_any_element(),
            );
        }
        if online.phase == Phase::Live {
            for (name, player) in self.friends_to_invite() {
                let uuid = Uuid::from_bytes(player.uuid);
                let ask = self.online_action(uuid, "invite", M::SendRequest, Change::Request, cx);
                let status = tr!(M::OnFriendList, name = player.name);
                body.push(self.online_row_named(
                    uuid,
                    name.into(),
                    colors::GRAY_500,
                    status.into(),
                    vec![ask],
                ));
            }
        }
        for uuid in &lists.blocked {
            let unblock = self.online_action(*uuid, "unblock", M::Unblock, Change::Unblock, cx);
            body.push(self.online_row(*uuid, colors::GRAY_500, M::Blocked, vec![unblock]));
        }

        div()
            .id("online-friends")
            .flex()
            .flex_col()
            .w_full()
            .rounded(radius::XL)
            .border_1()
            .border_color(crate::theme::ink::border())
            .bg(colors::GRAY_850)
            .surface(SurfaceId::Card)
            .child(header)
            .children(body)
            .into_any_element()
    }

    fn online_turn_off_row(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .px_4()
            .py_2p5()
            .border_t_1()
            .border_color(crate::theme::ink::border())
            .child(note(t(M::TurnOffBody)))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("online-friends-turn-off-keep", t(M::KeepFriends))
                            .size(ButtonSize::Slim)
                            .on_click(
                                cx.listener(|this, _, _, cx| this.turn_off_online(false, cx)),
                            ),
                    )
                    .child(
                        Button::new("online-friends-turn-off-delete", t(M::DeleteFriends))
                            .size(ButtonSize::Slim)
                            .variant(ButtonVariant::Danger)
                            .on_click(cx.listener(|this, _, _, cx| this.turn_off_online(true, cx))),
                    )
                    .child(
                        Button::new("online-friends-turn-off-cancel", t(CommonMsg::Cancel))
                            .size(ButtonSize::Slim)
                            .variant(ButtonVariant::Ghost)
                            .on_click(
                                cx.listener(|this, _, _, cx| this.ask_turn_off_online(false, cx)),
                            ),
                    ),
            )
            .into_any_element()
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
        .variant(match id {
            "accept" => ButtonVariant::Primary,
            "remove-yes" => ButtonVariant::Danger,
            _ => ButtonVariant::Ghost,
        })
        .disabled(self.online.busy.contains(&player))
        .on_click(cx.listener(move |this, _, _, cx| this.change_online_friend(change, player, cx)))
    }

    fn online_row(
        &self,
        player: Uuid,
        dot: theme::Color,
        status: M,
        actions: Vec<Button>,
    ) -> AnyElement {
        let name = self.online.shown_name(&player);
        self.online_row_named(player, name, dot, t(status).into(), actions)
    }

    fn online_row_named(
        &self,
        player: Uuid,
        name: SharedString,
        dot: theme::Color,
        status: SharedString,
        actions: Vec<Button>,
    ) -> AnyElement {
        let id = SharedString::from(format!("online-friend-{}", player.simple()));
        let head = match self.friend_list.heads.get(player.as_bytes()) {
            Some(super::friend_list::Head::Ready(image)) => Some(image.clone()),
            _ => None,
        };
        row()
            .id(id.clone())
            .accessible(Role::ListItem, id, format!("{name}: {status}"))
            .child(div().flex_none().size(px(8.)).rounded_full().bg(dot))
            .children(face(head, 24.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(weights::BOLD.into())
                            .text_color(crate::theme::ink::text())
                            .child(name),
                    )
                    .child(note(status)),
            )
            .children(actions)
            .into_any_element()
    }
}
