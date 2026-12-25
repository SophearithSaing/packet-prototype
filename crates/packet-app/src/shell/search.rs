use super::{palette::keycap, *};
use gpui::{
    Focusable, HighlightStyle, Keystroke, ScrollStrategy, StyledText, Subscription,
    UniformListScrollHandle, uniform_list,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::InputEvent,
    menu::{DropdownMenu, PopupMenuItem},
};
use packet_core::search::{Filters, Search, Sort};

struct RequestSearch {
    shell: WeakEntity<Shell>,
    origin: Option<FocusHandle>,
    scope: FocusHandle,
    list: FocusHandle,
    query: Entity<InputState>,
    search: Search,
    filters: Filters,
    collections: Vec<(Option<Id>, String)>,
    scroll: UniformListScrollHandle,
    _keys: Subscription,
}

impl Shell {
    pub(super) fn search_requests(
        &self,
        initial: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.phase != Phase::Ready
            || self.demo
            || self.prompting
            || self.run.is_some()
            || self.history.is_some()
            || window.has_active_dialog(cx)
        {
            return;
        }
        let shell = cx.weak_entity();
        let query = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search requests by name or path")
                .default_value(initial.to_owned())
        });
        let mut search = Search::new(&self.library);
        let filters = Filters::default();
        search.update(initial, &filters);
        let mut collections = vec![(None, "All collections".into())];
        collections.extend(
            self.library
                .entries
                .iter()
                .filter(|e| e.kind == Kind::Collection)
                .map(|e| (Some(e.id), e.name.clone())),
        );
        let view = cx.new(|cx: &mut Context<RequestSearch>| {
            cx.subscribe(&query, |view, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    view.refresh(cx);
                }
            })
            .detach();
            let weak = cx.weak_entity();
            let keys = cx.intercept_keystrokes(move |event, w, cx| {
                if let Some(view) = weak.upgrade()
                    && view.read(cx).scope.contains_focused(w, cx)
                {
                    view.update(cx, |view, cx| view.key(&event.keystroke, w, cx));
                }
            });
            RequestSearch {
                shell,
                origin: self.overlay_origin(window, cx),
                scope: cx.focus_handle(),
                list: cx.focus_handle(),
                query: query.clone(),
                search,
                filters,
                collections,
                scroll: UniformListScrollHandle::new(),
                _keys: keys,
            }
        });
        window.open_dialog(cx, move |dialog, w, _| {
            dialog
                .title(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.))
                        .child("Search requests"),
                )
                .rounded(px(12.))
                .centered()
                .w(px(818.).min(w.viewport_size().width - px(32.)))
                .child(view.clone())
        });
        query.update(cx, |field, cx| field.focus(window, cx));
    }
}

impl RequestSearch {
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.search
            .update(&self.query.read(cx).value(), &self.filters);
        self.scroll
            .scroll_to_item(self.search.selected(), ScrollStrategy::Nearest);
        cx.notify();
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        window.close_dialog(cx);
        if let Some(origin) = &self.origin {
            origin.focus(window, cx);
        }
    }

    fn choose(&self, id: Id, reveal: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        let _ = self.shell.update(cx, |shell, cx| {
            if reveal {
                shell.reveal(id, window, cx);
            } else {
                shell.reopen(id, window, cx);
            }
        });
    }

    fn key(&mut self, key: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        let navigating = self.query.focus_handle(cx).is_focused(w) || self.list.is_focused(w);
        match key.key.as_str() {
            // Other controls own their popups. Let GPUI dismiss the innermost
            // popup before the dialog receives Escape.
            "escape" if navigating => self.close(w, cx),
            "up" | "down" if navigating => {
                self.search.move_by(if key.key == "up" { -1 } else { 1 });
                self.scroll
                    .scroll_to_item(self.search.selected(), ScrollStrategy::Nearest);
                cx.notify();
            }
            "enter" if navigating => {
                if !key.modifiers.shift
                    && !key.modifiers.alt
                    && let Some(row) = self.search.current()
                {
                    self.choose(row.id, key.modifiers.secondary(cx), w, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn filter<T: Copy + PartialEq + 'static>(
        &self,
        button: Button,
        options: Vec<(T, String)>,
        current: T,
        set: fn(&mut Filters, T),
        cx: &Context<Self>,
    ) -> impl IntoElement + use<T> {
        let view = cx.weak_entity();
        let label = options
            .iter()
            .find(|(value, _)| *value == current)
            .unwrap()
            .1
            .clone();
        button
            .dropdown_caret(true)
            .label(label)
            .dropdown_menu(move |mut menu, _, _| {
                for (value, name) in &options {
                    let view = view.clone();
                    let value = *value;
                    menu = menu.item(
                        PopupMenuItem::new(name.clone())
                            .checked(current == value)
                            .on_click(move |_, _, cx| {
                                let _ = view.update(cx, |view, cx| {
                                    set(&mut view.filters, value);
                                    view.refresh(cx);
                                });
                            }),
                    );
                }
                menu
            })
    }

    fn empty(&self, cx: &Context<Self>) -> Div {
        let area = div()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .h(px(116.));
        if !self.search.has_requests() {
            return area.child("No saved requests").child(
                primary("create-request")
                    .child("New request")
                    .on_click(cx.listener(|view, _, w, cx| {
                        view.close(w, cx);
                        let _ = view.shell.update(cx, |s, cx| s.new_request(w, cx));
                    })),
            );
        }
        area.child("No matches").child(
            button("clear-filters")
                .text_color(rgb(ACTIVE))
                .child("Clear filters")
                .on_click(cx.listener(|view, _, w, cx| {
                    view.filters = Filters::default();
                    view.query.update(cx, |field, cx| {
                        field.set_value("", w, cx);
                        field.focus(w, cx);
                    });
                    view.refresh(cx);
                })),
        )
    }

    fn row(&self, i: usize, cx: &Context<Self>) -> Stateful<Div> {
        let row = self.search.row(i);
        let id = row.id;
        let selected = i == self.search.selected();
        let query = self.search.query();
        div()
            .id(("search-result", i))
            .flex()
            .items_center()
            .h(px(58.))
            .w_full()
            .px(px(12.))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(CANVAS)))
            .when(selected, |r| {
                r.bg(rgb(0xeff8f6))
                    .border_l(px(3.))
                    .border_color(rgb(FOCUS))
                    .pl(px(9.))
            })
            .child(
                div()
                    .w(px(60.))
                    .flex_shrink_0()
                    .font_family(MONO)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(12.))
                    .text_color(rgb(method_color(row.method)))
                    .child(row.method.label()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .mr(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight(550.))
                            .child(highlight(&row.name, query)),
                    )
                    .child(
                        div()
                            .truncate()
                            .font_family(MONO)
                            .text_size(px(12.))
                            .text_color(rgb(MUTED))
                            .child(highlight(&row.path, query)),
                    ),
            )
            .child(
                div()
                    .w(px(222.))
                    .max_w(gpui::relative(0.31))
                    .truncate()
                    .text_size(px(12.5))
                    .text_color(rgb(MUTED))
                    .child(row.trail.clone()),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .w(px(48.))
                    .when(selected, |d| d.child(keycap("Enter"))),
            )
            .on_click(cx.listener(move |view, _, w, cx| view.choose(id, false, w, cx)))
    }
}

fn highlight(text: &str, query: &str) -> StyledText {
    let styled = StyledText::new(text.to_owned());
    if query.is_empty() {
        return styled;
    }
    // Lowercasing can change byte offsets. Map the folded text back to UTF-8 boundaries.
    let mut folded = String::new();
    let mut offsets = Vec::new();
    for (i, ch) in text.char_indices() {
        folded.extend(ch.to_lowercase());
        offsets.resize(folded.len(), i);
    }
    offsets.push(text.len());
    styled.with_highlights(folded.match_indices(query).map(|(i, _)| {
        (
            offsets[i]..offsets[i + query.len()],
            HighlightStyle {
                background_color: Some(rgb(SELECTED).into()),
                color: Some(rgb(ACTIVE).into()),
                ..Default::default()
            },
        )
    }))
}

impl Render for RequestSearch {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.search.count();
        let mut methods = vec![(None, "All methods".into())];
        methods.extend(Method::ALL.map(|m| (Some(m), m.label().to_owned())));
        let order = vec![
            (Sort::Best, "Best match".into()),
            (Sort::Name, "Name".into()),
            (Sort::Recent, "Recently opened".into()),
        ];
        let height = px(58. * count.clamp(2, 8) as f32).min(w.viewport_size().height - px(320.));
        let trail = self.search.current().map(|row| &row.trail).filter(|trail| {
            let run = gpui::TextRun {
                font: gpui::font(INTER),
                len: trail.len(),
                ..Default::default()
            };
            let available = px(222.).min((w.viewport_size().width - px(112.)) * 0.31);
            trail.contains('\n')
                || w.text_system()
                    .shape_line((*trail).clone().into(), px(12.5), &[run], None)
                    .width
                    > available
        });
        div()
            .flex()
            .flex_col()
            .track_focus(&self.scope)
            .font_family(INTER)
            .text_size(px(14.))
            .text_color(rgb(INK))
            .child(
                bar(52.)
                    .px_0()
                    .border_b_0()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .rounded(px(6.))
                            .p(px(1.))
                            .border_2()
                            .border_color(if self.query.focus_handle(cx).is_focused(w) {
                                rgb(FOCUS)
                            } else {
                                rgb(PAPER)
                            })
                            .child(
                                Input::new(&self.query)
                                    .prefix(icon('\u{e8b6}'))
                                    .focus_bordered(false)
                                    .cleanable(true)
                                    .aria_label("Search requests"),
                            ),
                    )
                    .child(self.filter(
                        Button::new("collection").w(px(176.)),
                        self.collections.clone(),
                        self.filters.collection,
                        |f, c| f.collection = c,
                        cx,
                    ))
                    .child(self.filter(
                        Button::new("method").w(px(140.)),
                        methods,
                        self.filters.method,
                        |f, m| f.method = m,
                        cx,
                    )),
            )
            .child(
                bar(40.)
                    .px_0()
                    .border_b_0()
                    .justify_between()
                    .text_color(rgb(MUTED))
                    .text_size(px(13.))
                    .child(format!(
                        "{count} request{}",
                        if count == 1 { "" } else { "s" }
                    ))
                    .child(self.filter(
                        Button::new("sort").ghost(),
                        order,
                        self.filters.sort,
                        |f, s| f.sort = s,
                        cx,
                    )),
            )
            .map(|view| {
                if count == 0 {
                    view.child(self.empty(cx))
                } else {
                    view.child(
                        div()
                            .id("search-list")
                            .track_focus(&self.list)
                            .tab_stop(true)
                            .focus_visible(|s| s.border_2().border_color(rgb(FOCUS)))
                            .h(height)
                            .overflow_hidden()
                            .child(
                                uniform_list(
                                    "matches",
                                    count,
                                    cx.processor(|view, range: std::ops::Range<usize>, _, cx| {
                                        range.map(|i| view.row(i, cx)).collect::<Vec<_>>()
                                    }),
                                )
                                .track_scroll(&self.scroll)
                                .size_full(),
                            ),
                    )
                }
            })
            .when_some(trail, |view, trail| {
                view.child(
                    div()
                        .pt(px(6.))
                        .text_size(px(12.))
                        .text_color(rgb(MUTED))
                        .child(trail.clone()),
                )
            })
            .child(
                bar(44.)
                    .mt(px(10.))
                    .px_0()
                    .border_b_0()
                    .border_t_1()
                    .gap(px(8.))
                    .text_color(rgb(MUTED))
                    .text_size(px(12.))
                    .child(keycap("↑ ↓"))
                    .child("Navigate")
                    .child(keycap("Enter"))
                    .child("Open request")
                    .child(keycap(keys::display(keys::SEND, cx)))
                    .child("Reveal in collection")
                    .child(div().ml_auto())
                    .child(keycap("Esc"))
                    .child("Close"),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_component::Root;

    #[gpui::test]
    fn escape_dismisses_the_filter_before_search(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            bind_keys(cx);
            crate::workspace::bind_keys(cx);
        });
        let mut page = None;
        let (_, cx) = cx.add_window_view(|w, cx| {
            let shell = cx.new(|cx| {
                let mut s = Shell::empty(false, cx);
                s.library
                    .upsert(Entry::new("Store", None, Kind::Collection));
                s.welcome.focus(w, cx);
                s
            });
            page = Some(shell.clone());
            Root::new(shell, w, cx)
        });
        let page = page.unwrap();
        cx.simulate_keystrokes(keys::SEARCH);
        cx.simulate_keystrokes("tab enter");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: Keystroke::parse("enter").unwrap(),
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
        cx.simulate_keystrokes("escape");
        cx.update(|w, cx| {
            assert!(!w.has_active_dialog(cx));
            assert!(page.read(cx).welcome.is_focused(w));
        });
    }

    #[gpui::test]
    fn search_reveal_and_open_preserve_the_editor(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            bind_keys(cx);
            crate::workspace::bind_keys(cx);
        });
        let mut page = None;
        let collection = Entry::new("Store", None, Kind::Collection);
        let folder = Entry::new("Today", Some(collection.id), Kind::Folder);
        let saved = |name, path: &str| {
            Entry::new(
                name,
                Some(folder.id),
                Kind::Request(
                    Request::new(Method::Post, format!("http://localhost/{path}")).into(),
                ),
            )
        };
        let first = saved("First", "orders?key=private");
        let second = saved("Second", "returns");
        let (_, cx) = cx.add_window_view(|w, cx| {
            let shell = cx.new(|cx| {
                let mut s = Shell::empty(false, cx);
                s.library.entries.extend([
                    collection,
                    folder.clone(),
                    first.clone(),
                    second.clone(),
                ]);
                s.open(&first, w, cx);
                s.reveal(folder.id, w, cx);
                s
            });
            page = Some(shell.clone());
            Root::new(shell, w, cx)
        });
        let page = page.unwrap();
        cx.simulate_keystrokes("left /");
        cx.update(|w, cx| {
            assert_eq!(page.read(cx).rows().len(), 2);
            assert!(w.has_active_dialog(cx));
        });
        cx.simulate_input("private");
        cx.simulate_keystrokes("enter");
        cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
        cx.simulate_keystrokes("escape");
        cx.update(|w, cx| assert!(page.read(cx).explorer.focus.is_focused(w)));
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-l"
        } else {
            "ctrl-l"
        });
        cx.simulate_input("http://localhost/unsaved");
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-k"
        } else {
            "ctrl-k"
        });
        cx.simulate_input("retur");
        cx.simulate_keystrokes(keys::SEARCH);
        cx.simulate_keystrokes(keys::REVIEW);
        cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
        cx.simulate_keystrokes(keys::SEND);
        cx.update(|w, cx| {
            assert!(!w.has_active_dialog(cx));
            let s = page.read(cx);
            assert!(s.explorer.focus.is_focused(w));
            assert_eq!(s.explorer.selected, Some(second.id));
            assert_eq!(s.rows().len(), 4);
            assert_eq!(s.drafts.len(), 1);
            assert_eq!(s.drafts[s.active].id, first.id);
            assert!(s.drafts[0].dirty(cx));
        });
        cx.simulate_keystrokes(keys::SEARCH);
        cx.simulate_input("second");
        cx.simulate_keystrokes("enter");
        cx.update(|_, cx| {
            let s = page.read(cx);
            assert_eq!(s.drafts[s.active].id, second.id);
            assert_eq!(s.library.recent, [second.id, first.id]);
        });
        cx.simulate_keystrokes(keys::SEARCH);
        cx.simulate_keystrokes("down enter");
        cx.update(|w, cx| {
            assert!(!w.has_active_dialog(cx));
            let s = page.read(cx);
            assert_eq!(s.drafts.len(), 2);
            assert_eq!(s.drafts[s.active].id, first.id);
            assert_eq!(
                s.drafts[s.active].editor.read(cx).address(cx),
                "http://localhost/unsaved"
            );
            assert!(s.client.get().is_none() && s.run.is_none());
        });
    }
}
