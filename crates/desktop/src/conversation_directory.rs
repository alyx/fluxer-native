// SPDX-License-Identifier: AGPL-3.0-or-later
//! Searchable directories for joined communities and private conversations.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum DirectFilter {
    Recent,
    Unread,
    Older,
}

pub(super) struct ConversationDirectoryUi {
    direct_search: Entity<TextInput>,
    community_search: Entity<TextInput>,
    direct_filter: DirectFilter,
    direct_preview_request: Option<u64>,
    direct_previews: BTreeMap<Snowflake, fluxer_client::DirectPreview>,
}

impl ConversationDirectoryUi {
    pub fn new(cx: &mut Context<Fluxer>) -> Self {
        let direct_search = cx.new(|cx| TextInput::new("Name or group", cx));
        let community_search = cx.new(|cx| TextInput::new("Search joined communities", cx));
        cx.observe(&direct_search, |_, _, cx| cx.notify()).detach();
        cx.observe(&community_search, |_, _, cx| cx.notify())
            .detach();
        Self {
            direct_search,
            community_search,
            direct_filter: DirectFilter::Recent,
            direct_preview_request: None,
            direct_previews: BTreeMap::new(),
        }
    }
}

impl Fluxer {
    pub(super) fn direct_messages_directory(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let query = self
            .conversation_directory_ui
            .direct_search
            .read(cx)
            .content
            .trim()
            .to_lowercase();
        let filter = self.conversation_directory_ui.direct_filter;
        let mut channels: Vec<_> = self
            .state
            .channels
            .values()
            .filter(|channel| channel.guild_id.is_none() && channel.kind.is_private())
            .filter(|channel| {
                self.display_channel_name(channel)
                    .to_lowercase()
                    .contains(&query)
            })
            .filter(|channel| filter != DirectFilter::Unread || self.state.is_unread(channel.id))
            .map(|channel| (channel.last_message_id, channel.id))
            .collect();
        channels.sort_unstable();
        if filter != DirectFilter::Older {
            channels.reverse();
        }
        let rows = if channels.is_empty() {
            div()
                .py_3()
                .text_color(rgb(MUTED))
                .child("No conversations to show.")
                .into_any_element()
        } else {
            uniform_list(
                "direct-directory-list",
                channels.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    let visible = &channels[range];
                    this.load_direct_previews(visible);
                    visible
                        .iter()
                        .filter_map(|&(_, id)| {
                            this.state
                                .channels
                                .get(&id)
                                .map(|channel| this.direct_message_row(channel, cx))
                        })
                        .collect()
                }),
            )
            .flex_1()
            .min_h_0()
            .into_any_element()
        };
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(directory_header("Direct messages"))
            .child(
                div()
                    .px_5()
                    .pt_3()
                    .max_w(px(800.))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_size(px(14.)).child("Find a conversation"))
                    .child(self.conversation_directory_ui.direct_search.clone())
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .border_b_1()
                            .border_color(rgb(BORDER))
                            .children(
                                [
                                    (DirectFilter::Recent, "Recent"),
                                    (DirectFilter::Unread, "Unread"),
                                    (DirectFilter::Older, "Older"),
                                ]
                                .into_iter()
                                .map(|(value, label)| {
                                    controls::quiet_button(
                                        SharedString::from(format!("direct-filter-{label}")),
                                        label,
                                    )
                                    .border_b_1()
                                    .border_color(rgb(if value == filter { ACCENT } else { BG }))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.conversation_directory_ui.direct_filter = value;
                                            cx.notify();
                                        },
                                    ))
                                }),
                            ),
                    )
                    .child(rows)
                    .when(!self.demo, |view| {
                        view.child(
                            controls::quiet_button("new-group-directory", "New group message")
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.start_new_group_message(cx)),
                                ),
                        )
                    }),
            )
            .into_any_element()
    }

    fn load_direct_previews(&mut self, visible: &[(Option<Snowflake>, Snowflake)]) {
        if self.demo
            || self
                .conversation_directory_ui
                .direct_preview_request
                .is_some()
        {
            return;
        }
        let Some(controller) = &self.controller else {
            return;
        };
        let channels: Vec<_> = visible
            .iter()
            .filter_map(|&(last, channel)| {
                let last = last?;
                let cached = self
                    .state
                    .messages
                    .get(&channel)
                    .is_some_and(|messages| messages.contains_key(&last))
                    || self
                        .conversation_directory_ui
                        .direct_previews
                        .get(&channel)
                        .is_some_and(|preview| preview.last_message_id == last);
                (!cached).then_some((channel, last))
            })
            .take(16)
            .collect();
        if channels.is_empty() {
            return;
        }
        let request_id = fluxer_client::next_pending_message_id();
        if controller
            .send(Command::LoadDirectPreviews {
                request_id,
                channels,
            })
            .is_ok()
        {
            self.conversation_directory_ui.direct_preview_request = Some(request_id);
        }
    }

    pub(super) fn direct_previews_ready(
        &mut self,
        request_id: u64,
        previews: Vec<fluxer_client::DirectPreview>,
    ) {
        let ui = &mut self.conversation_directory_ui;
        if ui.direct_preview_request == Some(request_id) {
            ui.direct_preview_request = None;
            for preview in previews {
                ui.direct_previews.insert(preview.channel_id, preview);
            }
            ui.direct_previews
                .retain(|channel, _| self.state.channels.contains_key(channel));
        }
    }

    pub(super) fn invalidate_direct_preview(&mut self, channel: Snowflake) {
        self.conversation_directory_ui
            .direct_previews
            .remove(&channel);
    }

    fn direct_message_row(
        &self,
        channel: &fluxer_core::Channel,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = channel.id;
        let name = self.display_channel_name(channel);
        let cached = self
            .conversation_directory_ui
            .direct_previews
            .get(&id)
            .filter(|preview| Some(preview.last_message_id) == channel.last_message_id);
        let latest = self
            .state
            .messages
            .get(&id)
            .and_then(|messages| messages.values().next_back())
            .filter(|message| {
                channel
                    .last_message_id
                    .is_none_or(|last| message.id == last)
            })
            .map(AsRef::as_ref)
            .or_else(|| cached.and_then(|preview| preview.message.as_ref()));
        let preview = if let Some(message) = latest {
            let text = self.streamer_preview(message);
            if self
                .state
                .current_user
                .as_ref()
                .is_some_and(|user| user.id == message.author.id)
                && channel.kind != ChannelType::PersonalNotes
            {
                format!("You: {text}")
            } else if channel.kind == ChannelType::GroupDm {
                format!(
                    "{}: {text}",
                    self.streaming().name(message.author.display_name())
                )
            } else {
                text
            }
        } else if channel.last_message_id.is_none() {
            "No messages yet".into()
        } else if cached.is_some() || self.demo {
            "Preview unavailable".into()
        } else {
            "Loading preview…".into()
        };
        let compact = self.compact_message_display(id);
        let unread = self.state.is_unread(id);
        let row = div()
            .id(("direct-directory", id.0))
            .w_full()
            .h(px(if compact { 40. } else { 56. }))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(rgb(BORDER))
            .cursor_pointer()
            .hover(|row| row.bg(rgb(HOVER)))
            .focus(|row| row.bg(rgb(SELECTED)).border_color(rgb(ACCENT)))
            .when(!compact && !self.streaming().hide_names, |row| {
                row.child(
                    div()
                        .size(px(32.))
                        .flex_shrink_0()
                        .child(self.direct_message_avatar(channel, &name)),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .line_height(px(18.))
                    .child(div().text_ellipsis().child(name))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(MUTED))
                            .text_ellipsis()
                            .child(preview),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .size(px(6.))
                    .rounded_full()
                    .when(unread, |dot| dot.bg(rgb(ACCENT))),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.selected_guild = None;
                this.select(id, cx);
                this.focus.focus(window);
            }));
        context_actions::trigger(row, context_actions::Target::Channel(id), cx)
    }

    fn direct_message_avatar(&self, channel: &fluxer_core::Channel, name: &str) -> AnyElement {
        let other = if channel.kind == ChannelType::PersonalNotes {
            self.state.current_user.as_ref()
        } else if channel.kind == ChannelType::Dm {
            channel.recipients.iter().find(|recipient| {
                self.state
                    .current_user
                    .as_ref()
                    .is_none_or(|user| user.id != recipient.id)
            })
        } else {
            None
        };
        if let Some(user) = other {
            let user = self.state.users.get(&user.id).unwrap_or(user);
            avatar_images::user_avatar(user, self.media_endpoint.as_deref(), 32.)
        } else if channel.kind == ChannelType::GroupDm
            && let Some(icon) =
                avatar_images::group_icon(channel, self.media_endpoint.as_deref(), 32.)
        {
            icon
        } else {
            voice_avatar(name, channel.id, false, 32.)
        }
    }

    pub(super) fn communities_directory(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let query = self
            .conversation_directory_ui
            .community_search
            .read(cx)
            .content
            .trim()
            .to_lowercase();
        let mut guilds: Vec<_> = self
            .state
            .guilds
            .values()
            .filter(|guild| guild.name.to_lowercase().contains(&query))
            .collect();
        guilds.sort_by_key(|guild| {
            let pinned = self
                .conversation_scope
                .preference_key(guild.id)
                .is_some_and(|key| self.interface.community_pinned(&key));
            let recent = self
                .state
                .channels
                .values()
                .filter(|channel| channel.guild_id == Some(guild.id))
                .filter_map(|channel| channel.last_message_id)
                .max();
            (
                std::cmp::Reverse(pinned),
                std::cmp::Reverse(recent),
                guild.name.to_lowercase(),
            )
        });
        let mut rows = div()
            .id("community-directory-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col();
        if guilds.is_empty() {
            rows = rows.child(
                div()
                    .py_3()
                    .text_color(rgb(MUTED))
                    .child("No joined communities to show."),
            );
        }
        let mut previous_group = None;
        for guild in guilds {
            let id = guild.id;
            let can_pin = self.conversation_scope.preference_key(id).is_some();
            let pinned = self
                .conversation_scope
                .preference_key(id)
                .is_some_and(|key| self.interface.community_pinned(&key));
            if previous_group != Some(pinned) {
                rows = rows.child(
                    div()
                        .pt_3()
                        .pb_1()
                        .text_size(px(12.))
                        .text_color(rgb(MUTED))
                        .child(if pinned { "Pinned" } else { "Recently active" }),
                );
                previous_group = Some(pinned);
            }
            let first_channel = self
                .state
                .channels
                .values()
                .filter(|channel| {
                    channel.guild_id == Some(id)
                        && channel.kind.is_message_channel()
                        && !channel.kind.is_thread()
                        && !channel.kind.is_voice()
                })
                .filter(|channel| {
                    self.state.current_user.as_ref().is_some_and(|user| {
                        self.state
                            .permissions_for(channel.id, user.id)
                            .contains(fluxer_core::Permissions::VIEW_CHANNEL)
                    })
                })
                .min_by_key(|channel| (channel.position, channel.id))
                .map(|channel| channel.id);
            let unread = self
                .state
                .channels
                .values()
                .filter(|channel| channel.guild_id == Some(id) && self.state.is_unread(channel.id))
                .count();
            let detail = if unread == 0 {
                String::new()
            } else if unread == 1 {
                "1 unread channel".to_owned()
            } else {
                format!("{unread} unread channels")
            };
            let row = div()
                .id(("community-directory", id.0))
                .flex_1()
                .min_w_0()
                .min_h(px(38.))
                .flex()
                .items_center()
                .gap_2()
                .border_b_1()
                .border_color(rgb(BORDER))
                .cursor_pointer()
                .hover(|row| row.bg(rgb(HOVER)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_ellipsis()
                        .child(guild.name.clone()),
                )
                .child(div().flex_1().text_color(rgb(MUTED)).child(detail))
                .focus(|row| row.bg(rgb(SELECTED)).border_color(rgb(ACCENT)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_directory_community(id, first_channel, cx);
                    if first_channel.is_some() {
                        this.focus.focus(window);
                    }
                }));
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .child(context_actions::trigger(
                        row,
                        context_actions::Target::Community(id),
                        cx,
                    ))
                    .when(can_pin, |view| {
                        view.child(
                            controls::quiet_button(
                                ("community-pin", id.0),
                                if pinned { "Unpin" } else { "Pin" },
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| this.set_directory_pin(id, !pinned, cx),
                            )),
                        )
                    }),
            );
        }
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(directory_header("Your communities"))
            .child(
                div()
                    .px_5()
                    .pt_3()
                    .max_w(px(800.))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .flex_shrink_0()
                            .gap_2()
                            .when(!self.demo, |actions| actions.child(self.invite_button(cx)))
                            .child(button("create-community", "Create community").on_click(
                                cx.listener(|this, _, window, cx| {
                                    if this.community_ui.pending {
                                        return;
                                    }
                                    this.community_ui.window = Some(window.window_handle());
                                    this.community_ui.previous_focus = window.focused(cx);
                                    this.community_ui.open_create(cx);
                                    this.community_ui.name.focus_handle(cx).focus(window);
                                    cx.notify();
                                }),
                            ))
                            .when(!self.demo && self.discovery_ui.available, |actions| {
                                actions.child(
                                    button("explore-community-directory", "Explore communities")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.pane = Pane::Discovery;
                                            this.search_discovery(0, cx);
                                        })),
                                )
                            }),
                    )
                    .child(div().text_size(px(14.)).child("Find a joined community"))
                    .child(self.conversation_directory_ui.community_search.clone())
                    .when_some(self.interface.error.clone(), |view, error| {
                        view.child(div().text_color(rgb(0xf2b8b5)).child(error))
                    })
                    .child(rows),
            )
            .into_any_element()
    }

    fn open_directory_community(
        &mut self,
        id: Snowflake,
        first_channel: Option<Snowflake>,
        cx: &mut Context<Self>,
    ) {
        self.selected_guild = Some(id);
        self.command(Command::SelectGuild { guild_id: id }, cx);
        if let Some(channel) = first_channel {
            self.select(channel, cx);
        }
        cx.notify();
    }

    fn set_directory_pin(&mut self, id: Snowflake, pinned: bool, cx: &mut Context<Self>) {
        if let Some(key) = self.conversation_scope.preference_key(id) {
            self.interface.set_community_pinned(key, pinned);
            cx.notify();
        }
    }
}

fn directory_header(title: &'static str) -> Div {
    div()
        .h(px(44.))
        .px_5()
        .flex()
        .items_center()
        .border_b_1()
        .border_color(rgb(BORDER))
        .text_size(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
}
