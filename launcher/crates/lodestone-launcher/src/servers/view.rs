//! How the Lodestone Host page looks: the cores on this computer, each core as a card
//! with its servers, and the dialogs over the window (Add server, the mod update
//! prompt).

use crate::components::RichText;
use crate::skin::Skinned;
use crate::theme::px;
use gpui::{
    AnimationExt as _, AnyElement, App, Context, Entity, IntoElement, Render, SharedString,
    Subscription, Window, div, prelude::*,
};
use launcher_core::cores::image_sync::WithheldReason;
use launcher_core::cores::{
    CoreError, CoreProduct, LaunchedBy, ServerInstance, ServerState,
    client::display_address,
    image_sync::{display_text, plan::Summary},
    local_claim::ClaimError,
    magic_localhost::MagicAddress,
    trust::Advisory,
};
use launcher_core::ui_skin::SurfaceId;
use launcher_core::wording;

use super::{
    AdvisoryAnswer, AdvisoryPrompt, CertPrompt, CoreEntry, CoreStatus, NoticeKind, Servers,
    TrustPrompt, UpdatePrompt, core_error, facts, local::FoundCore, power_state, status_label,
    trust_explanation, withheld_reason,
};
use crate::{
    components::{
        Button, ButtonSize, ButtonVariant, CountBadge, Dialog, DialogSlot, Dropdown, Fact,
        FactLine, FactList, FactValue, Icon, IconButton, ItemIcon, KeyboardFocus, Kind, ListRow,
        LoadingDots, MonoValue, NameGroup, NameItem, NameList, NameStyle, Num, ObjectChip,
        PathText, StatusBadge, Toggle, ValueField, VersionTag,
        a11y::{Accessible, Role},
        power_name, power_toggle,
        readable::object_name,
        settings::popover_panel,
        text_tooltip,
    },
    i18n::{CommonMsg, FactMsg, ServersMsg as M, ServersPlural as P, ShellMsg, format, t, tr, trn},
    theme::{self, Tone, colors, fonts, leading, radius, text, weights},
};
use lodestone_ui::values::truncate::sanitize;

fn state_color(state: ServerState) -> theme::Color {
    match state {
        ServerState::Running => colors::GREEN_200,
        ServerState::Starting | ServerState::Stopping => colors::YELLOW,
        ServerState::Error => colors::RED_200,
        ServerState::Stopped | ServerState::Unknown | ServerState::Hidden => colors::GRAY_500,
    }
}

fn small(value: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(theme::text_size(text::SMALL))
        .line_height(theme::line_height(text::SMALL, leading::NORMAL))
        .child(value.into())
}

/// The game and loader as plain text, for what is spoken and the control API:
/// "Minecraft 1.20.1 and Fabric 0.16.14", or "Minecraft 1.20.1" for Vanilla.
pub(super) fn server_detail(server: &ServerInstance) -> String {
    let parts: Vec<String> = facts::versions(server)
        .iter()
        .map(|fact| fact.plain().to_string())
        .collect();
    format::list(&parts)
}

/// The advisory's other files, as counted facts: config files, script files (which
/// can run code), other files.
fn other_files(advisory: &Advisory) -> Vec<Fact> {
    [
        (advisory.configs, M::ConfigFilesKey),
        (advisory.scripts, M::ScriptFilesKey),
        (advisory.other, M::OtherFilesKey),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, key)| Fact::new(t(key), Num::count(count as u64)))
    .collect()
}

/// A fingerprint in two lines of 16 bytes, in the mono font.
fn fingerprint_block(caption: &'static str, fingerprint: &str, color: theme::Color) -> gpui::Div {
    let parts: Vec<&str> = fingerprint.split(':').collect();
    let lines: Vec<String> = parts.chunks(16).map(|chunk| chunk.join(":")).collect();
    div()
        .flex()
        .flex_col()
        .gap_1()
        .px_3()
        .py_2()
        .rounded(radius::LG)
        .border_1()
        .border_color(color.opacity(30))
        .bg(colors::GRAY_900)
        .child(
            div()
                .text_size(theme::text_size(text::CAPTION))
                .font_weight(weights::BOLD.into())
                .text_color(crate::theme::ink::muted())
                .child(caption),
        )
        .children(lines.into_iter().map(move |line| {
            div()
                .font_family(fonts::mono())
                .text_size(theme::text_size(text::SMALL))
                .text_color(color)
                .child(line)
        }))
}

/// The card's body when the certificate needs the user: not trusted by macOS, or changed
/// since the user trusted it.
fn certificate_warning(
    index: usize,
    err: &CoreError,
    cx: &mut Context<Servers>,
) -> impl IntoElement + use<> {
    let (changed, message, button) = match err {
        CoreError::CertificateChanged { .. } => (
            true,
            t(M::CertChangedWarning).to_string(),
            t(M::ReviewNewCertificate),
        ),
        _ => (
            false,
            tr!(
                M::CertUntrustedWarning,
                computer = t(CommonMsg::ThisComputer)
            ),
            t(M::ReviewCertificate),
        ),
    };
    let fingerprint = match err {
        CoreError::Untrusted { fingerprint, .. } => fingerprint.is_some(),
        _ => true,
    };
    let color = if changed {
        colors::RED_200
    } else {
        colors::YELLOW
    };
    div()
        .flex()
        .flex_row()
        .items_start()
        .gap_3()
        .px_4()
        .py_3()
        .border_t_1()
        .border_color(crate::theme::ink::border())
        .when(changed, |this| this.bg(colors::RED_300.opacity(8)))
        .child(Icon::TriangleExclamation.render(px(14.), color))
        .child(small(message).flex_1().min_w_0().text_color(color))
        .when(fingerprint, |this| {
            this.child(
                Button::new(SharedString::from(format!("review-cert-{index}")), button)
                    .size(ButtonSize::Slim)
                    .variant(if changed {
                        ButtonVariant::Danger
                    } else {
                        ButtonVariant::Secondary
                    })
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.review_certificate(index, cx)),
                    ),
            )
        })
}

impl Servers {
    /// Whether the row of server `server` on core `core` is the one the instance
    /// page's link pointed at.
    pub(super) fn highlighted(&self, core: &str, server: &str) -> bool {
        self.highlight
            .as_ref()
            .is_some_and(|h| h.core == core && h.server == server)
    }

    /// Drawn first inside a highlighted row (which must be `relative`): a tint that
    /// fades out, and, the first time it is laid out, a scroll that brings the row to
    /// the middle of the page.
    pub(super) fn highlight_overlay(&self) -> Option<AnyElement> {
        let highlight = self.highlight.as_ref()?;
        let (pending, scroll) = (highlight.scroll.clone(), self.page_scroll.clone());
        let tint = theme::accent::light();
        let fade = gpui::Animation::new(std::time::Duration::from_millis(2400))
            .with_easing(gpui::ease_in_out);
        let still = crate::components::prefers_reduced_motion();
        Some(
            div()
                .absolute()
                .inset_0()
                .bg(tint.opacity(18))
                .border_1()
                .border_color(tint.opacity(60))
                .child(
                    gpui::canvas(
                        move |row, window, _| {
                            if !pending.get() {
                                return;
                            }
                            let view = scroll.bounds();
                            if view.size.height <= gpui::px(0.) {
                                // the page isn't laid out yet: try on the next frame
                                window.refresh();
                                return;
                            }
                            pending.set(false);
                            let offset = scroll.offset();
                            let max = scroll.max_offset();
                            let shift = row.center().y - view.center().y;
                            let y = (offset.y - shift).clamp(-max.y, gpui::px(0.));
                            scroll.set_offset(gpui::point(offset.x, y));
                            window.refresh();
                        },
                        |_, _, _, _| {},
                    )
                    .size_full(),
                )
                .with_animation(
                    ("server-highlight", highlight.generation as usize),
                    fade,
                    move |this, delta| {
                        // full for the first half, then fading out
                        let left = if still {
                            1.0
                        } else {
                            (2.0 - 2.0 * delta).min(1.0)
                        };
                        this.opacity(left)
                    },
                )
                .into_any_element(),
        )
    }

    fn server_row(
        &self,
        core: &CoreEntry,
        server: &ServerInstance,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let core_uuid = core.saved.uuid.clone();
        let row_id = format!("{}-{}", core_uuid, server.uuid);
        let linked = self.linked_instance(&core_uuid, &server.uuid).is_some();
        // the same server, saved from its invite link, shows here and not again
        let shared = self.friend_on_core_row(&core_uuid, &server.uuid);
        // an instance made (or last played) for it from its invite link plays it here
        let friend_play = shared
            .filter(|friend| {
                !linked
                    && (self
                        .linked_instance(&friend.saved.id, &server.uuid)
                        .is_some()
                        || friend.saved.instance_id.is_some())
            })
            .map(|friend| friend.saved.id.clone());
        let shared = shared.is_some();
        let busy = self.busy.get(&(core_uuid.clone(), server.uuid.clone()));
        let running = server.state == ServerState::Running;
        let stopped = matches!(server.state, ServerState::Stopped | ServerState::Error);
        let signed_in = core.signed_in();

        let mut actions: Vec<AnyElement> = Vec::new();
        // the dashboard's power icon, before the name; the core refuses what this
        // device's key may not do
        let power = power_toggle(power_state(server.state))
            .filter(|_| signed_in)
            .map(|power| {
                let (c, s) = (core_uuid.clone(), server.clone());
                IconButton::new(
                    SharedString::from(format!("power-{row_id}-{power:?}")),
                    Icon::PowerOff,
                )
                .label(power_name(power))
                .color(state_color(server.state))
                .disabled(busy.is_some())
                .on_click(cx.listener(move |this, _, _, cx| this.power(&c, s.clone(), power, cx)))
            });
        if let Some(busy) = busy {
            actions.push(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .text_color(crate::theme::ink::secondary())
                    .child(LoadingDots)
                    .child(small(busy.label()))
                    .children(busy.progress().map(|progress| {
                        FactLine::row(SharedString::from(format!("busy-{row_id}"))).fact(progress)
                    }))
                    .into_any_element(),
            );
            // asking the server may wait minutes while it prepares its files, and its
            // files come as fast as it sends them
            if busy.cancel().is_some() {
                let (c, s) = (core_uuid.clone(), server.uuid.clone());
                actions.push(
                    Button::new(
                        SharedString::from(format!("cancel-asking-{row_id}")),
                        t(CommonMsg::Cancel),
                    )
                    .size(ButtonSize::Slim)
                    .on_click(cx.listener(move |this, _, _, cx| this.cancel_row(&c, &s, cx)))
                    .into_any_element(),
                );
            }
        }
        if busy.is_none() {
            if let Some(friend) = friend_play.clone() {
                let joinable =
                    server.address_shown() && (running || server.state == ServerState::Hidden);
                actions.push(
                    Button::new(SharedString::from(format!("play-{row_id}")), t(M::Play))
                        .size(ButtonSize::Slim)
                        .variant(ButtonVariant::Primary)
                        .disabled(!joinable)
                        .on_click(cx.listener(move |this, _, _, cx| this.play_friend(&friend, cx)))
                        .into_any_element(),
                );
            } else if !linked {
                let (c, s) = (core_uuid.clone(), server.clone());
                actions.push(
                    Button::new(
                        SharedString::from(format!("create-{row_id}")),
                        t(M::CreateInstance),
                    )
                    .size(ButtonSize::Slim)
                    .icon(Icon::SquarePlus)
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.create_instance(&c, s.clone(), cx)),
                    )
                    .into_any_element(),
                );
            } else if signed_in && stopped {
                let (c, s) = (core_uuid.clone(), server.clone());
                actions.push(
                    Button::new(
                        SharedString::from(format!("start-join-{row_id}")),
                        t(M::StartAndJoin),
                    )
                    .size(ButtonSize::Slim)
                    .variant(ButtonVariant::Primary)
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.start(&c, s.clone(), true, cx)),
                    )
                    .into_any_element(),
                );
            } else {
                // without the status, the server may be running
                let joinable =
                    server.address_shown() && (running || server.state == ServerState::Hidden);
                if !server.address_shown() {
                    actions.push(
                        small(t(M::AddressHidden))
                            .text_color(crate::theme::ink::muted())
                            .into_any_element(),
                    );
                }
                let (c, s) = (core_uuid.clone(), server.clone());
                actions.push(
                    Button::new(SharedString::from(format!("play-{row_id}")), t(M::Play))
                        .size(ButtonSize::Slim)
                        .variant(ButtonVariant::Primary)
                        .disabled(!joinable)
                        .on_click(cx.listener(move |this, _, _, cx| this.play(&c, s.clone(), cx)))
                        .into_any_element(),
                );
            }
        }

        let status = status_label(server);
        let element_id = SharedString::from(format!("server-{row_id}"));
        // any Minecraft client joins it at this address on this computer
        let magic = self.magic_address(core, server).map(|magic| {
            let address = magic.address();
            let (when, taken) = match magic {
                MagicAddress::ThisComputer { .. } => (t(M::WhileServerRuns).to_string(), None),
                // something else had the saved port: this address is for this session
                // only, which the row says while the person copies it
                MagicAddress::Forwarded { taken, .. } => (
                    t(M::WhileServerRunsAndOpen).to_string(),
                    taken.map(|saved| tr!(M::MagicPortTakenRow, port = saved.to_string())),
                ),
            };
            (when, address, taken)
        });
        // the row shows the state with its power icon (or dot); screen readers hear it
        let mut parts = vec![status, server_detail(server)];
        if shared {
            parts.push(t(M::SharedTag).to_string());
        }
        if let Some((when, address, taken)) = &magic {
            parts.push(format!("{} {address}", t(M::MagicLocalhost)));
            parts.push(when.clone());
            parts.extend(taken.clone());
        }
        let description: SharedString = format::list(&parts).into();
        let share_link = self.share_link(&core_uuid, &server.uuid).is_some();
        let name = RichText::minecraft(server.name.clone());
        // the name opens the server's page, which needs a signed-in core
        let title = if signed_in {
            let (c, s) = (core_uuid.clone(), server.clone());
            let id = SharedString::from(format!("open-{row_id}"));
            div()
                .id(id.clone())
                .accessible(Role::Link, id, server.name.clone())
                .keyboard_focus()
                .min_w_0()
                .truncate()
                .rounded(radius::DEFAULT)
                .font_weight(weights::BOLD.into())
                .text_color(crate::theme::ink::text())
                .cursor_pointer()
                .hover(|style| style.underline().text_color(crate::theme::accent::light()))
                .on_press(cx.listener(move |this, _, _, cx| this.open_detail(&c, s.clone(), cx)))
                .child(name)
                .into_any_element()
        } else {
            div()
                .min_w_0()
                .truncate()
                .font_weight(weights::BOLD.into())
                .text_color(crate::theme::ink::text())
                .child(name)
                .into_any_element()
        };
        let overlay = self
            .highlighted(&core_uuid, &server.uuid)
            .then(|| self.highlight_overlay())
            .flatten();
        div()
            .id(element_id.clone())
            .accessible(Role::ListItem, element_id, server.name.clone())
            .aria_description(description)
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .px_4()
            .py_2p5()
            .border_t_1()
            .border_color(crate::theme::ink::border())
            .children(overlay)
            .map(|this| match power {
                Some(power) => this.child(power),
                None if server.state != ServerState::Hidden => this.child(
                    div()
                        .flex_none()
                        .size(px(8.))
                        .rounded_full()
                        .bg(state_color(server.state)),
                ),
                None => this,
            })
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
                            .child(title)
                            .when(shared, |this| {
                                this.child(self.shared_tag(
                                    &row_id,
                                    share_link.then(|| (core_uuid.clone(), server.clone())),
                                    cx,
                                ))
                            }),
                    )
                    .child({
                        // the game shows; the loader is in the line's tooltip
                        let mut versions = facts::versions(server).into_iter();
                        FactLine::row(SharedString::from(format!("server-facts-{row_id}")))
                            .facts(versions.next())
                            .map(|line| versions.fold(line, FactLine::tooltip_fact))
                    })
                    .children(magic.map(|(when, address, taken)| {
                        div()
                            .flex()
                            .flex_col()
                            .child(super::friends_view::magic_field_with_tooltip(
                                format!("magic-localhost-{row_id}"),
                                address,
                                when,
                            ))
                            .children(taken.map(|taken| small(taken).text_color(colors::YELLOW)))
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .children(actions),
            )
            .into_any_element()
    }

    /// "Shared" next to a server's name: it is shared with friends through an invite
    /// link. With the link (`copy`: its core and server, when the core told the link),
    /// a small button in the tag copies it.
    fn shared_tag(
        &self,
        row_id: &str,
        copy: Option<(String, ServerInstance)>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(SharedString::from(format!("shared-{row_id}")))
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .gap_1()
            .pl_1p5()
            .when(copy.is_none(), |this| this.pr_1p5())
            .rounded(radius::DEFAULT)
            .bg(colors::GREEN_300.opacity(12))
            .text_color(colors::GREEN_300)
            .text_size(theme::text_size(text::CAPTION))
            .font_weight(weights::BOLD.into())
            .child(t(M::SharedTag))
            .when_some(copy, |this, (core_uuid, server)| {
                let id = SharedString::from(format!("copy-link-{row_id}"));
                this.child(
                    div()
                        .id(id.clone())
                        .accessible(Role::Button, id, t(M::CopyInviteLink))
                        .keyboard_focus()
                        .flex()
                        .items_center()
                        .justify_center()
                        .px_1()
                        .py(px(3.))
                        .rounded(radius::DEFAULT)
                        .cursor_pointer()
                        .hover(|style| style.bg(colors::GREEN_300.opacity(20)))
                        .tooltip(text_tooltip(t(M::CopyInviteLink)))
                        .on_press(cx.listener(move |this, _, _, cx| {
                            this.copy_share_link(&core_uuid, &server, cx)
                        }))
                        .child(Icon::Copy.render(px(10.), colors::GREEN_300)),
                )
            })
    }

    /// Core `index`'s card, with its servers. In "On this computer" (`place`) it wears
    /// Lodestone Host's green, and takes the place of the scan's row for its core:
    /// "Connect as owner", why claiming failed, and the servers shared from it.
    fn core_card(
        &self,
        index: usize,
        core: &CoreEntry,
        place: Place<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let signed_in = core.signed_in();
        let trusted = core.saved.is_trusted();
        let local = matches!(place, Place::Local { .. });
        let found = match place {
            Place::Local { found } => found,
            Place::Other => None,
        };
        // not the owner here yet (signed out, or signed in some other way)
        let connect = found.map(|(found_index, found)| {
            let uuid = found.info.uuid.clone();
            (
                found_index,
                uuid.clone(),
                !self.is_connected(&uuid, &found.url),
            )
        });
        let claim_error = connect
            .as_ref()
            .and_then(|(found_index, uuid, _)| self.claim_error_row(*found_index, uuid, cx));
        let shared = found.and_then(|(found_index, found)| {
            let rows: Vec<AnyElement> = self
                .friends_shared_from(&found.info.uuid)
                .into_iter()
                .map(|entry| self.friend_row(entry, true, cx))
                .collect();
            (!rows.is_empty()).then(|| shared_from_here(found_index, px(0.), rows))
        });
        let connect_button = connect
            .filter(|(_, _, needed)| *needed)
            .map(|(found_index, uuid, _)| self.connect_button(found_index, uuid, cx));
        let account = match (&core.saved.username, signed_in) {
            (Some(username), true) => Fact::icon(
                Icon::User,
                t(M::SignedInAs),
                FactValue::text(lodestone_ui::values::truncate::sanitize(username, 64)),
            ),
            (None, true) => Fact::bare(t(M::SignedIn)),
            _ => Fact::bare(t(M::NotSignedIn)),
        }
        .priority(1);
        let address = display_address(&core.url);
        let body: AnyElement = match &core.status {
            CoreStatus::Loading => div()
                .px_4()
                .py_3()
                .border_t_1()
                .border_color(crate::theme::ink::border())
                .child(LoadingDots)
                .into_any_element(),
            CoreStatus::Failed(err) if err.is_certificate() => {
                certificate_warning(index, err, cx).into_any_element()
            }
            CoreStatus::Failed(err) => div()
                .flex()
                .flex_row()
                .items_start()
                .gap_2()
                .px_4()
                .py_3()
                .border_t_1()
                .border_color(crate::theme::ink::border())
                .text_color(if err.is_offline() {
                    colors::YELLOW
                } else {
                    colors::RED_200
                })
                .child(Icon::TriangleExclamation.render(px(14.), colors::YELLOW))
                .child(small(match err {
                    CoreError::Unreachable(_) => t(M::Offline).to_string(),
                    err => core_error(err),
                }))
                .into_any_element(),
            CoreStatus::Online(list) if list.instances.is_empty() => div()
                .px_4()
                .py_3()
                .border_t_1()
                .border_color(crate::theme::ink::border())
                .text_color(crate::theme::ink::muted())
                .child(small(t(if !signed_in && !list.listing_enabled {
                    M::NotListedPublicly
                } else if !signed_in {
                    M::NoPublicServers
                } else {
                    M::NoVisibleServers
                })))
                .into_any_element(),
            CoreStatus::Online(list) => div()
                .flex()
                .flex_col()
                .children(
                    list.instances
                        .iter()
                        .map(|server| self.server_row(core, server, cx)),
                )
                .into_any_element(),
        };
        let card_id = SharedString::from(format!("core-{}", core.saved.uuid));
        let card_description: SharedString = format::list(&[
            core.saved.product.label().to_string(),
            address_fact(address.clone()).label().to_string(),
            account.label().to_string(),
        ])
        .into();
        let sign_in_button = (!signed_in && connect_button.is_none()).then(|| {
            Button::new(
                SharedString::from(format!("sign-in-{index}")),
                t(CommonMsg::SignIn),
            )
            .size(ButtonSize::Slim)
            .icon(Icon::User)
            .on_click(cx.listener(move |this, _, _, cx| this.open_add(Some(index), cx)))
        });
        card_frame(card_id.clone(), local)
            .accessible(Role::Group, card_id, core.saved.name.clone())
            .aria_description(card_description)
            .child(
                card_header(local)
                    .child(core_icon(local, core.saved.product, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .when(local, |this| this.child(this_computer_label()))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_family(fonts::heading())
                                            .text_size(theme::text_size(text::H3))
                                            .font_weight(weights::BOLD.into())
                                            .text_color(crate::theme::ink::text())
                                            .child(RichText::new(core.saved.name.clone())),
                                    ),
                            )
                            .child(host_facts(
                                SharedString::from(format!("core-facts-{index}")),
                                address,
                                Some(account),
                                started_by(core.saved.launched_by),
                            )),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("trusted-{index}")))
                            .flex_none()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                small(t(M::TrustedForMods))
                                    .text_color(crate::theme::ink::secondary()),
                            )
                            .child(
                                Toggle::new(SharedString::from(format!("trust-{index}")), trusted)
                                    .label(t(M::TrustedForMods))
                                    .on_change(cx.listener(move |this, value: &bool, _, cx| {
                                        this.set_trusted(index, *value, cx)
                                    })),
                            ),
                    )
                    .children(connect_button)
                    .children(sign_in_button)
                    .child(self.core_menu(index, core, cx)),
            )
            .children(claim_error.map(|row| {
                row.px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(crate::theme::ink::border())
            }))
            .when(core.saved.launched_by == LaunchedBy::Direct, |this| {
                this.child(direct_note(index))
            })
            .child(body)
            .children(shared)
            .into_any_element()
    }

    /// "…" on a core's card, and its menu: Copy owner API key (when claiming the core
    /// here gave one), Sign out, Remove, and whether its certificate is pinned.
    fn core_menu(&self, index: usize, core: &CoreEntry, cx: &mut Context<Self>) -> gpui::Div {
        let uuid = core.saved.uuid.clone();
        let open = self.core_menu_open(&uuid);
        let has_key = self
            .local_credentials(&uuid)
            .is_some_and(|credentials| credentials.api_key.is_some());
        let signed_in = core.signed_in();
        let pinned = core.saved.certificate.is_some();
        let button = IconButton::new(
            SharedString::from(format!("core-menu-{index}")),
            Icon::Ellipsis,
        )
        .label(tr!(M::CoreMoreActions, name = core.saved.name.clone()))
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_core_menu(&uuid, cx)));
        div()
            .flex_none()
            .child(Dropdown::new(button).align_end().when(open, |this| {
                let mut panel =
                    popover_panel(SharedString::from(format!("core-menu-list-{index}")))
                        .w(px(220.));
                if has_key {
                    panel = panel.child(
                        ListRow::new(
                            SharedString::from(format!("owner-copy-key-{index}")),
                            t(M::CopyOwnerApiKey),
                        )
                        .icon(Icon::Copy)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.close_core_menu(cx);
                            this.copy_owner_key(index, cx);
                        })),
                    );
                }
                if signed_in {
                    panel = panel.child(
                        ListRow::new(
                            SharedString::from(format!("sign-out-{index}")),
                            t(CommonMsg::SignOut),
                        )
                        .icon(Icon::RightFromBracket)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.close_core_menu(cx);
                            this.sign_out(index, cx);
                        })),
                    );
                }
                panel = panel.child(
                    ListRow::new(
                        SharedString::from(format!("remove-core-{index}")),
                        t(CommonMsg::Remove),
                    )
                    .icon(Icon::TrashCan)
                    .danger(true)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.close_core_menu(cx);
                        this.remove(index, cx);
                    })),
                );
                // Not a button: says the launcher only accepts this core's own
                // certificate, the one the user trusted.
                if pinned {
                    panel = panel.child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .mt_1()
                            .px_2()
                            .pt_1p5()
                            .pb_1()
                            .border_t_1()
                            .border_color(crate::theme::ink::border())
                            .child(Icon::CircleCheck.render(px(12.), colors::GREEN_300))
                            .child(
                                small(t(M::CertificatePinned))
                                    .text_color(crate::theme::ink::muted()),
                            ),
                    );
                }
                let close = cx.listener(|this, _: &(), _, cx| this.close_core_menu(cx));
                this.popover(
                    SharedString::from(format!("core-menu-popover-{index}")),
                    panel,
                    move |window, cx| close(&(), window, cx),
                )
            }))
    }

    /// "Connect as owner" for the core the scan found as row `found_index`.
    fn connect_button(&self, found_index: usize, uuid: String, cx: &mut Context<Self>) -> Button {
        let claiming = self.local.claiming.as_deref() == Some(uuid.as_str());
        Button::new(
            SharedString::from(format!("connect-local-{found_index}")),
            t(M::ConnectAsOwner),
        )
        .size(ButtonSize::Slim)
        .variant(ButtonVariant::Primary)
        .loading(claiming)
        .disabled(self.local.claiming.is_some())
        .on_click(cx.listener(move |this, _, _, cx| this.connect_local(&uuid, None, cx)))
    }

    /// Why claiming core `uuid` (the scan's row `found_index`) failed, with "Choose
    /// folder…" when its data folder wasn't found.
    fn claim_error_row(
        &self,
        found_index: usize,
        uuid: &str,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let err = self
            .local
            .error
            .as_ref()
            .filter(|(failed, _)| failed == uuid || failed.is_empty())
            .map(|(_, err)| err.clone())?;
        let busy = self.local.claiming.is_some();
        let folder = matches!(err, ClaimError::FolderNotFound);
        let uuid = uuid.to_string();
        Some(
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap_2()
                .child(Icon::TriangleExclamation.render(px(14.), colors::YELLOW))
                .child(
                    small(super::local::claim_error(&err))
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .text_color(colors::RED_200),
                )
                .when(folder, |this| {
                    this.child(
                        div().flex_none().child(
                            Button::new(
                                SharedString::from(format!("choose-folder-{found_index}")),
                                t(M::ChooseDataFolder),
                            )
                            .size(ButtonSize::Slim)
                            .icon(Icon::HardDrive)
                            .disabled(busy)
                            .on_click(cx.listener(
                                move |this, _, _, cx| this.choose_local_folder(uuid.clone(), cx),
                            )),
                        ),
                    )
                }),
        )
    }

    /// A core the scan found here that has no card yet: what it is, and "Connect as
    /// owner".
    fn found_card(
        &self,
        found_index: usize,
        found: &FoundCore,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let uuid = found.info.uuid.clone();
        let shared: Vec<AnyElement> = self
            .friends_shared_from(&uuid)
            .into_iter()
            .map(|entry| self.friend_row(entry, true, cx))
            .collect();
        let error = self.claim_error_row(found_index, &uuid, cx);
        let connect = self.connect_button(found_index, uuid, cx);
        let id = SharedString::from(format!("local-core-{found_index}"));
        card_frame(id.clone(), true)
            .accessible(Role::Group, id, found.info.core_name.clone())
            .child(
                card_header(true)
                    .flex_col()
                    .items_stretch()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .child(core_icon(true, found.info.product, cx))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(this_computer_label())
                                    .child(
                                        div().flex().flex_row().items_center().gap_2().child(
                                            div()
                                                .truncate()
                                                .font_family(fonts::heading())
                                                .text_size(theme::text_size(text::H3))
                                                .font_weight(weights::BOLD.into())
                                                .text_color(crate::theme::ink::text())
                                                .child(RichText::new(found.info.core_name.clone())),
                                        ),
                                    )
                                    .child(host_facts(
                                        SharedString::from(format!(
                                            "local-core-facts-{found_index}"
                                        )),
                                        display_address(&found.url),
                                        None,
                                        Some(started_by(found.info.launched_by).unwrap_or_else(
                                            || {
                                                Fact::bare(t(match found.info.product {
                                                    CoreProduct::Host => M::ProductHostHint,
                                                    CoreProduct::Core => M::ProductCoreHint,
                                                }))
                                            },
                                        )),
                                    )),
                            )
                            .child(connect),
                    )
                    .children(error),
            )
            .children(
                (!shared.is_empty())
                    .then(|| shared_from_here(found_index, px(SHARED_INDENT), shared)),
            )
            .into_any_element()
    }

    /// "On this computer": the cores here, each as a card in Lodestone Host's green.
    /// Those connected show in full (their servers, and the servers shared from them;
    /// the owner key is in the card's "…" menu), the others with "Connect as owner". While nothing runs here,
    /// it says so, and offers Lodestone Host.
    fn render_local(&self, cards: Vec<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let local = &self.local;
        let empty = cards.is_empty();
        let offer = (empty && self.offers_host(cx)).then(|| self.render_host_offer(cx));
        let empty_text = if !empty {
            None
        } else if local.scanning || !local.scanned {
            Some(t(M::ScanningLocal))
        } else {
            Some(t(M::NoLocalCores))
        };
        div()
            .id("local-cores")
            .flex()
            .flex_col()
            .gap_2()
            .child(
                section_header("local-cores-title", t(M::OnThisComputer), None).child(
                    Button::new("rescan-local", t(M::Rescan))
                        .size(ButtonSize::Slim)
                        .variant(ButtonVariant::Ghost)
                        .loading(local.scanning)
                        .disabled(local.scanning)
                        .on_click(cx.listener(|this, _, _, cx| this.scan_local(true, cx))),
                ),
            )
            .children(cards)
            .when(empty, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .rounded(radius::XL)
                        .border_1()
                        .border_color(crate::theme::ink::border())
                        .bg(colors::GRAY_850)
                        .surface(SurfaceId::Card)
                        .children(empty_text.map(|text| {
                            div()
                                .px_4()
                                .py_3()
                                .text_color(crate::theme::ink::muted())
                                .child(small(text))
                        }))
                        .children(offer),
                )
            })
            .into_any_element()
    }

    /// "Other cores": those added by address, on other computers, with a neutral look.
    fn render_other(&self, cards: Vec<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let invites = self.render_invite_servers(cx);
        let empty = cards.is_empty() && invites.is_none();
        div()
            .id("other-cores")
            .flex()
            .flex_col()
            .gap_2()
            .child(
                section_header("other-cores-title", t(M::OtherCoresTitle), None)
                    // a server from someone's invite link, and a host by its address
                    .child(
                        Button::new("join-friend", t(M::JoinAFriend))
                            .size(ButtonSize::Slim)
                            .icon(Icon::Plus)
                            .on_click(cx.listener(|this, _, _, cx| this.open_join(None, cx))),
                    )
                    .child(
                        Button::new("add-server", t(M::AddServer))
                            .size(ButtonSize::Slim)
                            .icon(Icon::Plus)
                            .on_click(cx.listener(|this, _, _, cx| this.open_add(None, cx))),
                    ),
            )
            .when(empty, |this| {
                this.child(
                    div()
                        .id("other-cores-empty")
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1()
                        .py_6()
                        .px_6()
                        .rounded(radius::XL)
                        .border_2()
                        .border_dashed()
                        .border_color(colors::GRAY_FADED.opacity(10))
                        .child(
                            div()
                                .font_weight(weights::BOLD.into())
                                .text_color(crate::theme::ink::faint())
                                .child(t(M::NoOtherCores)),
                        )
                        .child(small(t(M::NoServersHint)).text_color(crate::theme::ink::muted())),
                )
            })
            .children(cards)
            .children(invites)
            .into_any_element()
    }
}

/// How far the servers shared from a core with no card yet are set in: their dots line
/// up with the core's name (16 + 32 + 12 px in, less the rows' own 16).
const SHARED_INDENT: f32 = 44.;

/// Where a core's card is on the page.
#[derive(Clone, Copy)]
enum Place<'a> {
    /// "On this computer". `found`: what the scan found here for it (its row and the
    /// core), unless it didn't answer.
    Local {
        found: Option<(usize, &'a FoundCore)>,
    },
    /// "Other cores".
    Other,
}

/// A section's title, its hint under it, and room on the right for buttons.
fn section_header(id: &'static str, title: &'static str, hint: Option<&'static str>) -> gpui::Div {
    div().flex().flex_row().items_center().gap_3().child(
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .id(id)
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label(title)
                    .font_family(fonts::heading())
                    .text_size(theme::text_size(text::H3))
                    .font_weight(weights::BOLD.into())
                    .text_color(crate::theme::ink::text())
                    .child(title),
            )
            .children(hint.map(|hint| small(hint).text_color(crate::theme::ink::muted()))),
    )
}

/// A core's card. On this computer (`local`) its edge is Lodestone Host's green.
fn card_frame(id: SharedString, local: bool) -> gpui::Stateful<gpui::Div> {
    let light = theme::palette::is_light();
    div()
        .id(id)
        .flex()
        .flex_col()
        .w_full()
        .rounded(radius::XL)
        .border_1()
        .border_color(if local {
            crate::components::host_green(35, light)
        } else {
            crate::theme::ink::border()
        })
        .bg(colors::GRAY_850)
        .surface(SurfaceId::Card)
}

/// The top of a core's card: its icon, name and buttons in a row. On this computer
/// (`local`) it has a faint wash of Lodestone Host's gradient.
fn card_header(local: bool) -> gpui::Div {
    let light = theme::palette::is_light();
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_4()
        .py_3()
        .when(local, |this| {
            this.rounded_t(radius::XL)
                .bg(crate::components::host_gradient(
                    if light { 8 } else { 5 },
                    light,
                ))
        })
}

/// The icon at the left of a core's card: Lodestone Host's mark for a Host on this
/// computer, a green cube for a Core here, and a plain server for the others.
fn core_icon(local: bool, product: CoreProduct, cx: &App) -> AnyElement {
    let light = theme::palette::is_light();
    let tile = div()
        .flex_none()
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center();
    match (local, product) {
        (true, CoreProduct::Host) => gpui::img(crate::images::mark(true, cx))
            .size(px(32.))
            .flex_none()
            .into_any_element(),
        (true, CoreProduct::Core) => tile
            .child(Icon::Cube.render(px(22.), crate::components::host_green(100, light)))
            .into_any_element(),
        (false, _) => tile
            .rounded(radius::LG)
            .bg(colors::GRAY_FADED.opacity(8))
            .child(Icon::Server.render(px(16.), colors::GRAY_400))
            .into_any_element(),
    }
}

/// "This Mac" (or PC, or computer), in green above the name of a core on this computer.
fn this_computer_label() -> gpui::Div {
    div()
        .text_size(theme::text_size(text::CAPTION))
        .line_height(theme::line_height(text::CAPTION, leading::NORMAL))
        .font_weight(weights::BOLD.into())
        .text_color(crate::components::host_green(
            100,
            theme::palette::is_light(),
        ))
        .child(t(CommonMsg::ThisComputerStart))
}

/// Under a core in "On this computer": the servers it shares that the user joined here
/// with their invite links (`rows`), set in by `indent`.
fn shared_from_here(
    index: usize,
    indent: gpui::Pixels,
    rows: Vec<AnyElement>,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(format!("local-shared-{index}")))
        .accessible(
            Role::Group,
            SharedString::from(format!("local-shared-{index}")),
            t(M::SharedWithFriends),
        )
        .flex()
        .flex_col()
        .ml(indent)
        .child(
            div()
                .flex()
                .flex_row()
                .items_baseline()
                .gap_2()
                .px_4()
                .py_2()
                .border_t_1()
                .border_color(crate::theme::ink::border())
                .child(
                    small(t(M::SharedWithFriends))
                        .flex_none()
                        .font_weight(weights::BOLD.into())
                        .text_color(crate::theme::ink::secondary()),
                )
                .child(
                    small(t(M::SharedWithFriendsHint))
                        .min_w_0()
                        .truncate()
                        .text_color(crate::theme::ink::muted()),
                ),
        )
        .children(rows)
}

/// Where lodestone_cli, which runs Lodestone Core and keeps it updated, is downloaded.
const LODESTONE_CLI_RELEASES: &str = "https://github.com/Lodestone-Team/lodestone_cli/releases";

/// "Started by …", or nothing when the core doesn't say.
/// What started a host here, as a fact: "Started by" Lodestone CLI, or "Started
/// directly".
fn started_by(launched_by: LaunchedBy) -> Option<Fact> {
    let who = match launched_by {
        LaunchedBy::Host => "Lodestone Host",
        LaunchedBy::LodestoneCli => "Lodestone CLI",
        LaunchedBy::Docker => "Docker",
        LaunchedBy::Direct => return Some(Fact::bare(t(M::StartedDirectly)).priority(2)),
        LaunchedBy::Unknown => return None,
    };
    Some(Fact::new(t(M::StartedBy), who).priority(2))
}

/// A host's address as an exact value, with "Address" in its icon's tooltip.
fn address_fact(address: String) -> Fact {
    Fact::icon(Icon::Globe, t(FactMsg::Address), FactValue::mono(address)).priority(0)
}

/// The line under a host's name: its address (with a button after it that copies
/// it), the account signed in, and what started it.
fn host_facts(
    id: SharedString,
    address: String,
    account: Option<Fact>,
    started: Option<Fact>,
) -> FactLine {
    let copy = address.clone();
    let value = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .child(MonoValue::new(address.clone()))
        .child(
            IconButton::new(SharedString::from(format!("{id}-copy")), Icon::Copy)
                .small()
                .label(t(M::CopyAddress))
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()))
                }),
        );
    FactLine::row(id)
        .fact(
            Fact::icon(
                Icon::Globe,
                t(FactMsg::Address),
                FactValue::element(value, address),
            )
            .priority(0),
        )
        .facts(account)
        .facts(started)
}

/// Under a core started directly: Lodestone Core is meant to be run with lodestone_cli,
/// which keeps it updated.
fn direct_note(index: usize) -> gpui::Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_4()
        .py_2()
        .border_t_1()
        .border_color(crate::theme::ink::border())
        .child(
            small(t(M::DirectNote))
                .flex_1()
                .min_w_0()
                .text_color(crate::theme::ink::secondary()),
        )
        .child(
            Button::new(
                SharedString::from(format!("get-lodestone-cli-{index}")),
                t(M::GetLodestoneCli),
            )
            .size(ButtonSize::Slim)
            .variant(ButtonVariant::Ghost)
            .icon(Icon::ArrowUpRightFromSquare)
            .on_click(|_, _, cx| cx.open_url(LODESTONE_CLI_RELEASES)),
        )
}

impl Render for Servers {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(detail) = self.detail().cloned() {
            return div().size_full().child(detail).into_any_element();
        }
        // the cards borrow `self` while their buttons need `cx`
        let mut local_cards: Vec<AnyElement> = Vec::new();
        // each core found here, as its card when it has one
        for (found_index, found) in self.local.found.iter().enumerate() {
            local_cards.push(match self.core_index(&found.info.uuid) {
                Some(index) => self.core_card(
                    index,
                    &self.cores[index],
                    Place::Local {
                        found: Some((found_index, found)),
                    },
                    cx,
                ),
                None => self.found_card(found_index, found, cx),
            });
        }
        // then those claimed here that didn't answer (stopped, say), or at this
        // computer's address on another port
        let mut other_cards: Vec<AnyElement> = Vec::new();
        for (index, core) in self.cores.iter().enumerate() {
            let found = self
                .local
                .found
                .iter()
                .any(|found| found.info.uuid == core.saved.uuid);
            if found {
                continue;
            }
            if self.is_local_card(index) {
                local_cards.push(self.core_card(index, core, Place::Local { found: None }, cx));
            } else {
                other_cards.push(self.core_card(index, core, Place::Other, cx));
            }
        }
        let title = if self.friends_page {
            t(M::FriendsPageTitle)
        } else {
            t(M::ServersTitle)
        };
        div()
            .id("servers-page")
            .flex()
            .flex_col()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.page_scroll)
            .px_8()
            .py_6()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_4()
                    .child(
                        div().flex().flex_col().flex_1().min_w_0().child(
                            div()
                                .id("servers-title")
                                .role(Role::Heading)
                                .aria_level(1)
                                .aria_label(title)
                                .font_family(fonts::heading())
                                .text_size(theme::text_size(text::H1))
                                .font_weight(weights::BOLD.into())
                                .text_color(crate::theme::ink::text())
                                .child(title),
                        ),
                    )
                    .when(self.friends_page, |this| {
                        this.child(self.friends_page_buttons(cx))
                    }),
            )
            .children(self.notice.as_ref().map(|notice| {
                let (title, message) = notice.text();
                let (color, icon) = match notice.kind {
                    NoticeKind::Warning => (colors::YELLOW, Some(Icon::TriangleExclamation)),
                    NoticeKind::Success => (colors::GREEN_300, Some(Icon::Check)),
                    NoticeKind::Info => (crate::theme::accent::light(), None),
                };
                let notice_label: SharedString =
                    format!("{}: {}", notice.plain_title(), notice.plain_message()).into();
                let head = notice.object.as_ref().map(|object| {
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            ObjectChip::new(object.name.clone())
                                .kind(object.kind)
                                .max_w(px(320.)),
                        )
                        .children(
                            notice
                                .status
                                .as_ref()
                                .map(|(label, tone)| StatusBadge::new(label(), *tone)),
                        )
                });
                let values = notice.values.iter().enumerate().map(|(i, value)| {
                    ValueField::new(
                        SharedString::from(format!("servers-notice-value-{i}")),
                        value.value.clone(),
                    )
                    .label((value.key)())
                    .kind(value.kind)
                });
                div()
                    .id("servers-notice")
                    .accessible(Role::Status, "servers-notice", notice_label)
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .rounded(radius::LG)
                    .border_1()
                    .border_color(color.opacity(30))
                    .bg(color.opacity(8))
                    .children(icon.map(|icon| div().pt_0p5().child(icon.render(px(14.), color))))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .children(head)
                            .child(
                                div()
                                    .font_weight(weights::BOLD.into())
                                    .text_color(crate::theme::ink::text())
                                    .child(title),
                            )
                            .when(!message.is_empty(), |this| {
                                this.child(
                                    small(message).text_color(crate::theme::ink::secondary()),
                                )
                            })
                            .children(values.map(|field| div().pt_1().child(field)))
                            .children(
                                notice
                                    .extra
                                    .as_ref()
                                    .map(|extra| div().pt_2().child(extra())),
                            ),
                    )
                    .child(
                        Button::new("dismiss-notice", t(M::Dismiss))
                            .size(ButtonSize::Slim)
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this, _, _, cx| this.dismiss_notice(cx))),
                    )
            }))
            .map(|page| {
                if self.friends_page {
                    page.child(self.render_friends_page(cx))
                } else {
                    page.child(self.render_local(local_cards, cx))
                        .child(self.render_other(other_cards, cx))
                        .child(self.render_lan(cx))
                }
            })
            .into_any_element()
    }
}

/// The Servers page's dialogs, drawn over the whole window by the shell.
pub struct ServersOverlay {
    servers: Entity<Servers>,
    _observe: Subscription,
}

impl ServersOverlay {
    pub fn new(servers: Entity<Servers>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&servers, |_, _, cx| cx.notify());
        Self {
            servers,
            _observe: observe,
        }
    }
}

impl Render for ServersOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let app: &App = cx;
        let entity = &self.servers;
        let servers = entity.read(app);
        let extras = &servers.extras;
        // One open dialog shows at a time, the first of: hosting, downloading a world, the
        // LAN picker, the certificate, trust, the advisory, "Add server", the update
        // prompt. Those closing fade out under it.
        let mut shown = false;
        let mut pick = |slot_open: bool| {
            let show = slot_open && !shown;
            shown |= show;
            show
        };
        let host = pick(extras.host.is_open());
        let download_world = pick(extras.download_world.is_open());
        let lan = pick(extras.lan_picker.is_open());
        let cert = pick(servers.cert_prompt.is_open());
        let trust = pick(servers.trust_prompt.is_open());
        let advisory = pick(servers.advisory.is_open());
        let add = pick(servers.dialog.is_open());
        let update = pick(servers.prompt.is_open());
        // the join dialog waits under the questions its Play asks
        let join = pick(servers.friends.join.is_open());
        let friend_list = pick(servers.friend_list.dialog.is_open());
        let window = &*window;
        let mut children = Vec::new();
        children.extend(slot_layers(
            &servers.friend_list.dialog,
            friend_list,
            window,
            |prompt| {
                Some(super::friend_list_view::friend_list_dialog(
                    entity, prompt, app,
                ))
            },
        ));
        children.extend(slot_layers(&servers.friends.join, join, window, |prompt| {
            Some(super::friends_view::join_dialog(entity, prompt, app))
        }));
        children.extend(slot_layers(&servers.prompt, update, window, |prompt| {
            Some(update_dialog(entity, prompt))
        }));
        children.extend(slot_layers(&servers.dialog, add, window, |(dialog, _)| {
            Some(dialog.clone().into_any_element())
        }));
        children.extend(slot_layers(&servers.advisory, advisory, window, |prompt| {
            advisory_dialog(entity, prompt).map(IntoElement::into_any_element)
        }));
        children.extend(slot_layers(
            &servers.trust_prompt,
            trust,
            window,
            |prompt| Some(trust_dialog(entity, prompt).into_any_element()),
        ));
        children.extend(slot_layers(&servers.cert_prompt, cert, window, |prompt| {
            Some(certificate_dialog(entity, prompt).into_any_element())
        }));
        children.extend(slot_layers(&extras.lan_picker, lan, window, |picker| {
            Some(super::lan::render_picker(entity, picker, app))
        }));
        children.extend(slot_layers(&extras.host, host, window, |(dialog, _)| {
            Some(dialog.clone().into_any_element())
        }));
        children.extend(slot_layers(
            &extras.download_world,
            download_world,
            window,
            |(dialog, _)| Some(dialog.clone().into_any_element()),
        ));
        div().absolute().inset_0().children(children)
    }
}

/// The dialogs of `slot`: all of them when its open one is the one shown, else only
/// those closing.
fn slot_layers<T>(
    slot: &DialogSlot<Servers, T>,
    show_open: bool,
    window: &Window,
    render: impl FnMut(&T) -> Option<AnyElement>,
) -> Vec<AnyElement> {
    if show_open {
        slot.render(window, render)
    } else {
        slot.render_closing(window, render)
    }
}

/// "<server> has different mods": update before joining, or play as it is. A view that
/// changes nothing on disk but lacks files: "<server> has files you won't get", with
/// Play (which records the view) and Cancel.
fn update_dialog(servers: &Entity<Servers>, prompt: &UpdatePrompt) -> AnyElement {
    if prompt.only_lacking {
        return lacking_dialog(servers, prompt);
    }
    let entity = servers.clone();
    let changes = &prompt.changes;
    // the files the update writes, grouped by what it does to them; the loader and
    // the download apart, as facts
    let mut list = NameList::new("update-server-changes").collapsed_after(5);
    for (names, heading, icon) in [
        (&changes.added, M::ChangeNew, ItemIcon::Added),
        (
            &changes.updated,
            M::ChangeChanged,
            ItemIcon::Kind(Kind::Mod),
        ),
        (&changes.removed, M::ChangeRemoved, ItemIcon::Skipped),
        (&changes.other, M::ChangeConfig, ItemIcon::Kind(Kind::File)),
    ] {
        if names.is_empty() {
            continue;
        }
        list = list.group(NameGroup::new(t(heading)).items(names.iter().map(|name| {
            NameItem::new(display_text(name).into_owned())
                .icon(icon)
                .style(NameStyle::Mono)
        })));
    }
    let mut facts = FactList::new("update-server-facts");
    let mut has_facts = false;
    if let Some(loader) = &prompt.loader {
        facts = facts.row(t(FactMsg::Loader), facts::phrase(loader));
        has_facts = true;
    }
    if prompt.download_bytes > 0 {
        facts = facts.row(t(FactMsg::Download), Num::bytes(prompt.download_bytes));
        has_facts = true;
    }
    let update = servers.clone();
    let play = servers.clone();
    let cancel = servers.clone();
    Dialog::new(
        "update-server-mods",
        t(M::DifferentMods),
        prompt.focus.clone(),
    )
    .on_close(move |_, cx| entity.update(cx, |this, cx| this.cancel_prompt(cx)))
    .child(
        div()
            .flex()
            .flex_col()
            .gap_3()
            .text_color(crate::theme::ink::secondary())
            .child(facts::server_versions_card(&prompt.server).id("update-server-card"))
            .child(t(M::DifferentModsBody))
            .child(list)
            .when(has_facts, |this| this.child(facts))
            .children(missing_block(&prompt.missing, &prompt.curseforge))
            .children(prompt.snapshot_failed.as_ref().map(|error| {
                small(tr!(ShellMsg::ModpackUpdateNoSnapshot, error = error))
                    .whitespace_normal()
                    .text_color(colors::YELLOW)
            })),
    )
    .footer(
        Button::new(
            "update-and-play",
            if prompt.snapshot_failed.is_some() {
                t(ShellMsg::UpdateWithoutSnapshot)
            } else {
                t(M::UpdateAndPlay)
            },
        )
        .variant(ButtonVariant::Primary)
        .on_click(move |_, _, cx| update.update(cx, |this, cx| this.answer_prompt(true, cx))),
    )
    .footer(
        Button::new("play-anyway", t(M::PlayAnyway))
            .on_click(move |_, _, cx| play.update(cx, |this, cx| this.answer_prompt(false, cx))),
    )
    .footer(
        Button::new("cancel-update", t(CommonMsg::Cancel))
            .variant(ButtonVariant::Ghost)
            .on_click(move |_, _, cx| cancel.update(cx, |this, cx| this.cancel_prompt(cx))),
    )
    .into_any_element()
}

/// Before playing on a server whose view only lacks files the player didn't lack before.
fn lacking_dialog(servers: &Entity<Servers>, prompt: &UpdatePrompt) -> AnyElement {
    let entity = servers.clone();
    let play = servers.clone();
    let cancel = servers.clone();
    Dialog::new("server-lacks-files", t(M::LacksFiles), prompt.focus.clone())
        .on_close(move |_, cx| entity.update(cx, |this, cx| this.cancel_prompt(cx)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .text_color(crate::theme::ink::secondary())
                .child(facts::server_versions_card(&prompt.server).id("lacking-server-card"))
                .child(t(M::LacksFilesBody))
                .children(missing_block(&prompt.missing, &prompt.curseforge)),
        )
        .footer(
            Button::new("play-lacking", t(M::Play))
                .variant(ButtonVariant::Primary)
                .on_click(move |_, _, cx| play.update(cx, |this, cx| this.answer_prompt(true, cx))),
        )
        .footer(
            Button::new("cancel-lacking", t(CommonMsg::Cancel))
                .variant(ButtonVariant::Ghost)
                .on_click(move |_, _, cx| cancel.update(cx, |this, cx| this.cancel_prompt(cx))),
        )
        .into_any_element()
}

/// Files a server's view can't give the player, each with why, and CurseForge files
/// the player downloads by hand: shown before anything is installed.
fn missing_block(missing: &[(String, WithheldReason)], curseforge: &[String]) -> Option<gpui::Div> {
    if missing.is_empty() && curseforge.is_empty() {
        return None;
    }
    let mut list = NameList::new("server-missing-files").collapsed_after(5);
    if !missing.is_empty() {
        list = list.group(NameGroup::new(t(M::MissingTitle)).items(missing.iter().map(
            |(path, reason)| {
                NameItem::new(display_text(path).into_owned())
                    .icon(ItemIcon::Failed)
                    .style(NameStyle::Mono)
                    .reason(withheld_reason(reason))
            },
        )));
    }
    if !curseforge.is_empty() {
        list = list.group(
            NameGroup::new(t(M::CurseForgeTitle)).items(curseforge.iter().map(|path| {
                NameItem::new(display_text(path).into_owned())
                    .icon(ItemIcon::Kind(Kind::Mod))
                    .style(NameStyle::Mono)
            })),
        );
    }
    Some(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .px_3()
            .py_2()
            .rounded(radius::LG)
            .border_1()
            .border_color(colors::YELLOW.opacity(40))
            .bg(colors::YELLOW.opacity(8))
            .child(list)
            .when(!missing.is_empty(), |this| {
                this.child(small(t(M::MissingNote)).text_color(crate::theme::ink::secondary()))
            })
            .when(!curseforge.is_empty(), |this| {
                this.child(small(t(M::CurseForgeNote)).text_color(crate::theme::ink::secondary()))
            }),
    )
}

/// What a server's image installs: its modpack and the download as facts, then the
/// mods it added and the files only it has as counted lists.
fn summary_block(summary: &Summary) -> gpui::Div {
    let mut facts = FactList::new("server-summary-facts");
    let mut has_facts = false;
    if let Some((pack, version)) = &summary.base {
        let pack = sanitize(pack, 120);
        facts = facts.row(
            t(FactMsg::Modpack),
            FactValue::element(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(object_name(pack.clone()))
                    .child(VersionTag::new(version.clone())),
                format!("{pack} {version}"),
            ),
        );
        has_facts = true;
    }
    if summary.download_bytes > 0 {
        facts = facts.row(t(FactMsg::Download), Num::bytes(summary.download_bytes));
        has_facts = true;
    }
    let mut list = NameList::new("server-summary-files").collapsed_after(5);
    let mut has_files = false;
    for (heading, items, kind) in [
        (M::SummaryAddedMods, &summary.added_mods, Kind::Mod),
        (M::SummaryServerOnly, &summary.server_only, Kind::File),
    ] {
        if items.is_empty() {
            continue;
        }
        has_files = true;
        list = list.group(NameGroup::new(t(heading)).items(items.iter().map(|item| {
            NameItem::new(file_label(item))
                .icon(ItemIcon::Kind(kind))
                .style(NameStyle::Mono)
        })));
    }
    div()
        .flex()
        .flex_col()
        .gap_2()
        .when(has_facts, |this| this.child(facts.framed(true)))
        .when(has_files, |this| this.child(list))
}

fn paragraph(value: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(theme::text_size(text::MEDIUM))
        .line_height(theme::line_height(text::MEDIUM, leading::NORMAL))
        .text_color(crate::theme::ink::secondary())
        .child(value.into())
}

/// The certificate prompt: trust a certificate macOS doesn't, or a changed one. The
/// host is in a card with its address, next to the fingerprints.
fn certificate_dialog(servers: &Entity<Servers>, prompt: &CertPrompt) -> Dialog {
    let changed = prompt.previous.is_some();
    let name = prompt.name.clone().unwrap_or_else(|| prompt.host.clone());
    let close = servers.clone();
    let trust = servers.clone();
    let cancel = servers.clone();
    let title = t(if changed {
        M::CertChangedTitle
    } else {
        M::CertTrustTitle
    });
    let intro = if changed {
        t(M::CertChangedIntro).to_string()
    } else {
        tr!(M::CertUntrustedIntro, os = wording::OS)
    };
    Dialog::new("core-certificate", title, prompt.focus.clone())
        .width(px(560.))
        .on_close(move |_, cx| close.update(cx, |this, cx| this.answer_certificate(false, cx)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(facts::host_card(&name, &prompt.address).id("core-certificate-host"))
                .child(paragraph(intro))
                .children(prompt.previous.as_ref().map(|previous| {
                    fingerprint_block(t(M::FingerprintTrustedBefore), previous, colors::GRAY_400)
                }))
                .child(fingerprint_block(
                    t(if changed {
                        M::FingerprintPresented
                    } else {
                        M::FingerprintCaption
                    }),
                    &prompt.presented,
                    if changed {
                        colors::RED_200
                    } else {
                        colors::GRAY_300
                    },
                ))
                .child(small(t(M::FingerprintHelp)).text_color(crate::theme::ink::muted()))
                .child(
                    small(t(if changed {
                        M::CertIfMatchChanged
                    } else {
                        M::CertIfMatch
                    }))
                    .text_color(crate::theme::ink::muted()),
                )
                .child(FactLine::row("core-certificate-scope").fact(Fact::new(
                    t(M::TrustedOnlyFor),
                    FactValue::mono(prompt.host.clone()),
                ))),
        )
        .footer(
            Button::new(
                "trust-certificate",
                t(if changed {
                    M::TrustNewCertificate
                } else {
                    M::TrustCertificate
                }),
            )
            .variant(if changed {
                ButtonVariant::Danger
            } else {
                ButtonVariant::Primary
            })
            .on_click(move |_, _, cx| {
                trust.update(cx, |this, cx| this.answer_certificate(true, cx))
            }),
        )
        .footer(
            Button::new("cancel-certificate", t(CommonMsg::Cancel))
                .variant(ButtonVariant::Secondary)
                .on_click(move |_, _, cx| {
                    cancel.update(cx, |this, cx| this.answer_certificate(false, cx))
                }),
        )
}

/// "Trust this host?", over the host's card.
fn trust_dialog(servers: &Entity<Servers>, prompt: &TrustPrompt) -> Dialog {
    let close = servers.clone();
    let not_now = servers.clone();
    let trust = servers.clone();
    Dialog::new("trust-core", t(M::TrustTitle), prompt.focus.clone())
        .on_close(move |_, cx| close.update(cx, |this, cx| this.answer_trust(false, cx)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(facts::host_card(&prompt.name, &prompt.address).id("trust-core-host"))
                .child(paragraph(trust_explanation()))
                .child(
                    small(if prompt.after_add {
                        tr!(M::TrustAfterAdd, setting = t(M::TrustedForMods))
                    } else {
                        t(M::TrustLater).to_string()
                    })
                    .text_color(crate::theme::ink::muted()),
                ),
        )
        .footer(
            Button::new("trust-core-yes", t(M::TrustThisCore))
                .variant(ButtonVariant::Secondary)
                .on_click(move |_, _, cx| trust.update(cx, |this, cx| this.answer_trust(true, cx))),
        )
        // the safe answer, so the one that stands out, though last like any Cancel
        .footer(
            Button::new("trust-not-now", t(CommonMsg::NotNow))
                .variant(ButtonVariant::Primary)
                .on_click(move |_, _, cx| {
                    not_now.update(cx, |this, cx| this.answer_trust(false, cx))
                }),
        )
}

/// A file's name, for the lists: `mods/sodium.jar` is `sodium.jar`.
fn file_label(path: &str) -> String {
    let path = display_text(path);
    path.strip_prefix("mods/").unwrap_or(&path).to_string()
}

/// The server and the host it is on, in a card under a dialog's title.
fn server_on_host(prompt: &AdvisoryPrompt) -> crate::components::ObjectCard {
    facts::server_card(&prompt.server_name).fact(facts::host_fact(&prompt.core_name))
}

/// What a new instance gets from a server's image, when its core is trusted for mods:
/// Install or Cancel.
fn install_dialog(servers: &Entity<Servers>, prompt: &AdvisoryPrompt, summary: &Summary) -> Dialog {
    let close = servers.clone();
    let cancel = servers.clone();
    let install = servers.clone();
    Dialog::new("server-install", t(M::InstallTitle), prompt.focus.clone())
        .width(px(600.))
        .on_close(move |_, cx| {
            close.update(cx, |this, cx| {
                this.answer_advisory(AdvisoryAnswer::Cancel, cx)
            })
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(server_on_host(prompt).id("server-install-server"))
                .child(paragraph(t(M::InstallIntro)))
                .child(
                    FactList::new("server-install-versions")
                        .row(t(FactMsg::Game), facts::game(&summary.minecraft))
                        .row(t(FactMsg::Loader), facts::phrase(&summary.loader)),
                )
                .child(summary_block(summary))
                .children(missing_block(&summary.missing, &summary.curseforge_listed)),
        )
        .footer(
            Button::new("server-install-yes", t(M::Install))
                .variant(ButtonVariant::Primary)
                .on_click(move |_, _, cx| {
                    install.update(cx, |this, cx| {
                        this.answer_advisory(AdvisoryAnswer::InstallOnce, cx)
                    })
                }),
        )
        .footer(
            Button::new("server-install-cancel", t(CommonMsg::Cancel))
                .variant(ButtonVariant::Ghost)
                .on_click(move |_, _, cx| {
                    cancel.update(cx, |this, cx| {
                        this.answer_advisory(AdvisoryAnswer::Cancel, cx)
                    })
                }),
        )
}

/// "This server's mods will run on your Mac", with what a server's image installs when
/// it is one; or, from a trusted core, only what a new instance gets.
fn advisory_dialog(servers: &Entity<Servers>, prompt: &AdvisoryPrompt) -> Option<Dialog> {
    let Some(advisory) = &prompt.advisory else {
        return prompt
            .summary
            .as_ref()
            .map(|summary| install_dialog(servers, prompt, summary));
    };
    let close = servers.clone();
    let cancel = servers.clone();
    let once = servers.clone();
    let trust = servers.clone();
    let uploaded = (!advisory.uploaded.is_empty()).then(|| {
        div()
            .px_3()
            .py_2()
            .rounded(radius::LG)
            .border_1()
            .border_color(colors::YELLOW.opacity(40))
            .bg(colors::YELLOW.opacity(8))
            .child(NameList::new("advisory-uploaded").collapsed_after(5).group(
                NameGroup::new(t(M::UploadedNotChecked)).items(advisory.uploaded.iter().map(
                    |path| {
                        NameItem::new(file_label(path))
                            .icon(ItemIcon::Kind(Kind::File))
                            .style(NameStyle::Mono)
                    },
                )),
            ))
    });
    // each file Modrinth knows: its project and version on the first line, the file
    // on the second
    let on_modrinth = (!advisory.on_modrinth.is_empty()).then(|| {
        const SHOWN: usize = 8;
        let count = advisory.on_modrinth.len();
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .px_3()
            .py_2()
            .rounded(radius::LG)
            .border_1()
            .border_color(crate::theme::ink::border())
            .bg(colors::GRAY_900)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        small(t(M::AlsoOnModrinth))
                            .font_weight(weights::BOLD.into())
                            .text_color(crate::theme::ink::secondary()),
                    )
                    .child(CountBadge::new(count as u64)),
            )
            .children(
                advisory
                    .on_modrinth
                    .iter()
                    .take(SHOWN)
                    .enumerate()
                    .map(|(i, found)| {
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(object_name(sanitize(&found.project, 120)))
                                    .child(VersionTag::new(found.version.clone())),
                            )
                            .child(
                                FactLine::row(("advisory-modrinth-file", i)).fact(
                                    Fact::new(
                                        t(FactMsg::File),
                                        PathText::file(file_label(&found.path)),
                                    )
                                    .shrink(),
                                ),
                            )
                    }),
            )
            .when(count > SHOWN, |this| {
                this.child(
                    small(trn!(P::AndMore, count - SHOWN)).text_color(crate::theme::ink::muted()),
                )
            })
    });
    let other_files = other_files(advisory);
    let dialog = Dialog::new(
        "mod-advisory",
        tr!(M::AdvisoryTitle, computer = t(CommonMsg::ThisComputer)),
        prompt.focus.clone(),
    )
    .width(px(600.))
    .on_close(move |_, cx| {
        close.update(cx, |this, cx| {
            this.answer_advisory(AdvisoryAnswer::Cancel, cx)
        })
    })
    .child(
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(server_on_host(prompt).id("mod-advisory-server"))
            .child(paragraph(t(if prompt.update {
                M::AdvisoryUpdate
            } else {
                M::AdvisoryNew
            })))
            .children(prompt.summary.as_ref().map(summary_block))
            .children(
                prompt.summary.as_ref().and_then(|summary| {
                    missing_block(&summary.missing, &summary.curseforge_listed)
                }),
            )
            .when(advisory.unchecked, |this| {
                this.child(small(t(M::ModrinthUnreachable)).text_color(colors::YELLOW))
            })
            .children(uploaded)
            .children(on_modrinth)
            .when(!other_files.is_empty(), |this| {
                this.child(FactLine::row("advisory-other-files").facts(other_files))
            })
            .when(advisory.scripts > 0, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            StatusBadge::new(t(M::CanRunCode), Tone::Warning)
                                .icon(Icon::TriangleExclamation),
                        )
                        .child(small(t(M::ScriptsNote)).text_color(crate::theme::ink::secondary())),
                )
            })
            .child(
                paragraph(t(M::OnlyIfYouTrust))
                    .font_weight(weights::BOLD.into())
                    .text_color(crate::theme::ink::text()),
            )
            .child(
                small(tr!(
                    M::AdvisoryTrustNote,
                    button = t(M::TrustAndInstall),
                    explanation = trust_explanation()
                ))
                .text_color(crate::theme::ink::muted()),
            ),
    )
    .footer(
        Button::new("advisory-once", t(M::InstallThisTime))
            .variant(ButtonVariant::Secondary)
            .on_click(move |_, _, cx| {
                once.update(cx, |this, cx| {
                    this.answer_advisory(AdvisoryAnswer::InstallOnce, cx)
                })
            }),
    )
    .footer(
        Button::new("advisory-trust", t(M::TrustAndInstall))
            .variant(ButtonVariant::Ghost)
            .on_click(move |_, _, cx| {
                trust.update(cx, |this, cx| {
                    this.answer_advisory(AdvisoryAnswer::TrustAndInstall, cx)
                })
            }),
    )
    // the safe answer, so the one that stands out, though last like any Cancel
    .footer(
        Button::new("advisory-cancel", t(CommonMsg::Cancel))
            .variant(ButtonVariant::Primary)
            .on_click(move |_, _, cx| {
                cancel.update(cx, |this, cx| {
                    this.answer_advisory(AdvisoryAnswer::Cancel, cx)
                })
            }),
    );
    Some(dialog)
}
