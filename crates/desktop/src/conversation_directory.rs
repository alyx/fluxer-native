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
            .collect();
        channels.sort_by_key(|channel| (channel.last_message_id, channel.id));
        if filter != DirectFilter::Older {
            channels.reverse();
        }
        let mut rows = div()
            .id("direct-directory-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col();
        if channels.is_empty() {
            rows = rows.child(
                div()
                    .py_3()
                    .text_color(rgb(MUTED))
                    .child("No conversations to show."),
            );
        }
        for channel in channels {
            let id = channel.id;
            let name = self.display_channel_name(channel);
            let preview = self
                .state
                .messages
                .get(&id)
                .and_then(|messages| messages.values().next_back())
                .map(|message| {
                    let doc = self.streamer_document(
                        message,
                        crate::message_markup::MessageContext::InlinePreview,
                    );
                    let text = doc.copy_range(0..doc.text.len(), &BTreeSet::new());
                    if text.trim().is_empty() {
                        "Attachment".to_owned()
                    } else {
                        text
                    }
                })
                .unwrap_or_else(|| {
                    if self.state.is_unread(id) {
                        "Unread".into()
                    } else {
                        String::new()
                    }
                });
            let row = div()
                .id(("direct-directory", id.0))
                .w_full()
                .min_h(px(38.))
                .flex()
                .items_center()
                .gap_2()
                .border_b_1()
                .border_color(rgb(BORDER))
                .cursor_pointer()
                .hover(|row| row.bg(rgb(HOVER)))
                .child(div().flex_1().min_w_0().text_ellipsis().child(name))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_ellipsis()
                        .text_color(rgb(MUTED))
                        .child(preview),
                )
                .focus(|row| row.bg(rgb(SELECTED)).border_color(rgb(ACCENT)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.selected_guild = None;
                    this.select(id, cx);
                    this.focus.focus(window);
                }));
            rows = rows.child(context_actions::trigger(
                row,
                context_actions::Target::Channel(id),
                cx,
            ));
        }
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
                    .child(div().text_size(px(14.)).child("Find a joined community"))
                    .child(self.conversation_directory_ui.community_search.clone())
                    .when_some(self.interface.error.clone(), |view, error| {
                        view.child(div().text_color(rgb(0xf2b8b5)).child(error))
                    })
                    .child(rows)
                    .when(!self.demo && self.discovery_ui.available, |view| {
                        view.child(
                            controls::quiet_button(
                                "explore-community-directory",
                                "Explore communities",
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.pane = Pane::Discovery;
                                this.search_discovery(0, cx);
                            })),
                        )
                    }),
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
