// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;
use fluxer_core::Guild;

struct CommunityDrag {
    id: Snowflake,
    generation: u64,
    name: SharedString,
}

struct CommunityDragPreview {
    name: SharedString,
    scroll: ScrollHandle,
    owner: WeakEntity<Fluxer>,
}

impl Render for CommunityDragPreview {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let bounds = self.scroll.bounds();
        let pointer = window.mouse_position();
        if bounds.contains(&pointer) {
            let edge = px(16.);
            let delta = if pointer.y < bounds.top() + edge {
                px(5.)
            } else if pointer.y > bounds.bottom() - edge {
                px(-5.)
            } else {
                px(0.)
            };
            let offset = self.scroll.offset();
            let next = (offset.y + delta).clamp(-self.scroll.max_offset().height, px(0.));
            if next != offset.y {
                let scroll = self.scroll.clone();
                let owner = self.owner.clone();
                window.on_next_frame(move |_, cx| {
                    if cx.has_active_drag() {
                        scroll.set_offset(point(offset.x, next));
                        let _ = owner.update(cx, |_, cx| cx.notify());
                    }
                });
            }
        }
        div()
            .max_w(px(198.))
            .rounded_md()
            .border_1()
            .border_color(theme_color(ACCENT))
            .bg(theme_color(SELECTED))
            .px_2()
            .py_1()
            .text_size(px(15.))
            .text_color(theme_color(TEXT))
            .text_ellipsis()
            .child(self.name.clone())
    }
}

pub(super) fn joined_community(guild: &Guild) -> bool {
    guild
        .extra
        .get("visiting")
        .and_then(serde_json::Value::as_bool)
        != Some(true)
}

impl Fluxer {
    fn community_order_key(&self) -> Option<String> {
        if self.demo {
            return Some(String::new());
        }
        self.conversation_scope.account_preference_key()
    }

    fn community_order(&self, saved: &[Snowflake]) -> Vec<Snowflake> {
        let known: BTreeSet<_> = saved.iter().copied().collect();
        let mut new: Vec<_> = self
            .state
            .guilds
            .values()
            .filter(|guild| joined_community(guild) && !known.contains(&guild.id))
            .map(|guild| guild.id)
            .collect();
        if saved.is_empty() {
            // The first saved order carries forward old directory pins.
            new.sort_by_cached_key(|&id| {
                !self
                    .conversation_scope
                    .preference_key(id)
                    .is_some_and(|key| self.interface.community_pinned(&key))
            });
        }
        let mut order = saved.to_vec();
        order.extend(new);
        order
    }

    pub(super) fn ordered_communities(&self) -> Vec<&Guild> {
        let key = self.community_order_key();
        let saved = key
            .as_deref()
            .map(|key| self.interface.community_order(key))
            .unwrap_or_default();
        self.community_order(saved)
            .into_iter()
            .filter_map(|id| {
                self.state
                    .guilds
                    .get(&id)
                    .filter(|guild| joined_community(guild))
            })
            .chain(
                self.state
                    .guilds
                    .values()
                    .filter(|guild| !joined_community(guild)),
            )
            .collect()
    }

    pub(super) fn remember_community_order(&mut self) {
        if let Some(key) = self.community_order_key() {
            let saved = self.interface.community_order(&key);
            let order = self.community_order(saved);
            if saved != order {
                self.interface.set_community_order(key, order);
            }
        }
    }

    fn move_community(&mut self, source: Snowflake, target: Snowflake, cx: &mut Context<Self>) {
        if source == target
            || ![source, target]
                .iter()
                .all(|id| self.state.guilds.get(id).is_some_and(joined_community))
        {
            return;
        }
        let Some(key) = self.community_order_key() else {
            return;
        };
        let mut order = self.community_order(self.interface.community_order(&key));
        let source_index = order.iter().position(|&id| id == source).unwrap();
        let target_index = order.iter().position(|&id| id == target).unwrap();
        order.remove(source_index);
        order.insert(target_index, source);
        self.interface.set_community_order(key, order);
        if let Some(error) = &self.interface.error {
            self.error = Some(error.clone());
        }
        cx.notify();
    }

    pub(super) fn draggable_community(
        &self,
        row: Stateful<Div>,
        guild: &Guild,
        scroll: &ScrollHandle,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if self.community_order_key().is_none() || !joined_community(guild) {
            return row;
        }
        let id = guild.id;
        let generation = self.conversation_scope.generation;
        let owner = cx.weak_entity();
        let scroll = scroll.clone();
        row.tooltip(controls::tooltip("Drag to reorder · Alt+↑ / ↓"))
            .on_drag(
                CommunityDrag {
                    id,
                    generation,
                    name: guild.name.clone().into(),
                },
                move |drag, _, _, cx| {
                    cx.new(|_| CommunityDragPreview {
                        name: drag.name.clone(),
                        scroll: scroll.clone(),
                        owner: owner.clone(),
                    })
                },
            )
            .drag_over::<CommunityDrag>(move |style, drag, _, _| {
                if drag.id != id && drag.generation == generation {
                    style
                        .bg(theme_color(SELECTED))
                        .border_color(theme_color(ACCENT))
                } else {
                    style
                }
            })
            .on_drop(cx.listener(move |this, drag: &CommunityDrag, _, cx| {
                if drag.generation == this.conversation_scope.generation {
                    this.move_community(drag.id, id, cx);
                }
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                if !event.keystroke.modifiers.alt {
                    return;
                }
                let direction = match event.keystroke.key.as_str() {
                    "up" => -1,
                    "down" => 1,
                    _ => return,
                };
                cx.stop_propagation();
                let order = this.ordered_communities();
                if let Some(target) = order
                    .iter()
                    .position(|guild| guild.id == id)
                    .and_then(|index| index.checked_add_signed(direction))
                    .and_then(|index| order.get(index))
                {
                    this.move_community(id, target.id, cx);
                }
            }))
    }

    pub(super) fn sidebar_communities(
        &self,
        mut channel_rows: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let dedicated = self.interface.dedicated_navigation();
        let guilds = self
            .ordered_communities()
            .into_iter()
            .filter(|guild| !dedicated || self.selected_guild == Some(guild.id));
        let mut list = div()
            .id("sidebar-communities")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.community_scroll)
            .flex()
            .flex_col();
        for (index, guild) in guilds.enumerate() {
            let id = guild.id;
            let active = self.selected_guild == Some(id);
            let expanded = active && self.collapsed_community != Some(id);
            let label = format!("{}  {}", if expanded { "▾" } else { "▸" }, guild.name);
            let row = sidebar_button(("sidebar-guild", id.0), label)
                .flex_1()
                .min_w_0()
                .when(active, |row| {
                    row.text_color(theme_color(TEXT)).bg(theme_color(SELECTED))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.selected_guild == Some(id) {
                        this.collapsed_community = expanded.then_some(id);
                    } else {
                        this.selected_guild = Some(id);
                        this.collapsed_community = None;
                        this.command(Command::SelectGuild { guild_id: id }, cx);
                    }
                    this.community_scroll.scroll_to_item(index);
                    cx.notify();
                }));
            let row = if dedicated {
                row
            } else {
                self.draggable_community(row, guild, &self.community_scroll, cx)
            };
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .child(context_actions::trigger(
                        row,
                        context_actions::Target::Community(id),
                        cx,
                    ))
                    .when(active, |row| {
                        row.child(
                            controls::icon_button(
                                ("community-appearance", id.0),
                                controls::Icon::Settings,
                                "Community appearance",
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.open_settings(
                                        settings_view::Section::Appearance,
                                        window,
                                        cx,
                                    );
                                },
                            )),
                        )
                    }),
            );
            if expanded {
                list = list.children(std::mem::take(&mut channel_rows));
            }
        }
        list
    }
}
