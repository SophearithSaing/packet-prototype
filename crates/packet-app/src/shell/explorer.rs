use super::*;
use gpui::{
    DismissEvent, Focusable, MouseButton, Pixels, Point, ScrollStrategy, UniformListScrollHandle,
    anchored, deferred, point, uniform_list,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    menu::{DropdownMenu, PopupMenu, PopupMenuItem, ShowContextMenu},
};
use std::collections::{HashMap, HashSet};

const ROW_HEIGHT: f32 = 34.;

pub(super) struct Explorer {
    pub(super) visible: bool,
    pub(super) compact: bool,
    pub(super) selected: Option<Id>,
    collapsed: HashSet<Id>,
    pub(super) focus: FocusHandle,
    scroll: UniformListScrollHandle,
    menu: Option<(Entity<PopupMenu>, Point<Pixels>)>,
}

impl Explorer {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            visible: false,
            compact: false,
            selected: None,
            collapsed: HashSet::new(),
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            menu: None,
        }
    }
}

#[cfg(test)]
#[gpui::test]
fn menu_actions_follow_the_selected_collection(cx: &mut gpui::TestAppContext) {
    use gpui_component::Root;
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_keys(cx);
        crate::workspace::bind_keys(cx);
    });
    let mut page = None;
    let tmp = tempfile::tempdir().unwrap();
    let (mut db, mut library) = Store::open(&tmp.path().join("db")).unwrap();
    let selected = Entry::new("Inventory", None, Kind::Collection);
    for i in 0..72 {
        library.upsert(Entry::new(
            &format!("Collection {i}"),
            None,
            Kind::Collection,
        ));
    }
    library.upsert(selected.clone());
    db.save(&library).unwrap();
    let (_, cx) = cx.add_window_view(|w, cx| {
        let shell = cx.new(|cx| {
            let mut s = Shell::empty(false, cx);
            s.library = library;
            s.store = Some(db);
            s.reveal(selected.id, w, cx);
            s
        });
        page = Some(shell.clone());
        Root::new(shell, w, cx)
    });
    let page = page.unwrap();
    cx.simulate_keystrokes("shift-f10");
    cx.update(|_, cx| assert!(page.read(cx).explorer.menu.is_some()));
    cx.simulate_keystrokes("escape");
    cx.update(|w, cx| {
        let s = page.read(cx);
        assert!(s.explorer.menu.is_none());
        assert!(s.explorer.focus.is_focused(w));
    });
    cx.simulate_keystrokes("shift-f10 down down enter");
    cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
    cx.simulate_input("Stock");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = page.read(cx);
        let entry = s.library.entries.last().unwrap();
        assert_eq!(entry.name, "Stock");
        assert_eq!(entry.parent, Some(selected.id));
        assert_eq!(entry.kind, Kind::Folder);
        assert!(s.client.get().is_none());
    });
}

impl Shell {
    pub(super) fn toggle_explorer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.demo || self.phase != Phase::Ready {
            return;
        }
        self.explorer.visible = !self.explorer.visible;
        if self.explorer.visible {
            self.explorer.focus.focus(window, cx);
        } else {
            self.explorer.menu = None;
            if self.drafts.is_empty() {
                self.welcome.focus(window, cx);
            } else {
                self.select(self.active, window, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn reveal(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        self.explorer.visible = true;
        self.explorer.selected = Some(id);
        let mut current = Some(id);
        while let Some(id) = current {
            self.explorer.collapsed.remove(&id);
            current = self.library.get(id).and_then(|e| e.parent);
        }
        if let Some(index) = self
            .rows()
            .iter()
            .position(|&(i, _)| self.library.entries[i].id == id)
        {
            self.explorer
                .scroll
                .scroll_to_item(index, ScrollStrategy::Nearest);
        }
        self.explorer.focus.focus(window, cx);
        cx.notify();
    }

    // Store entry indices and indentation only; GPUI renders the visible range.
    pub(super) fn rows(&self) -> Vec<(usize, usize)> {
        let mut children = HashMap::new();
        for (index, entry) in self.library.entries.iter().enumerate().rev() {
            children
                .entry(entry.parent)
                .or_insert_with(Vec::new)
                .push(index);
        }
        let mut stack: Vec<_> = children
            .remove(&None)
            .unwrap_or_default()
            .into_iter()
            .map(|e| (e, 0))
            .collect();
        let mut rows = Vec::new();
        while let Some((index, depth)) = stack.pop() {
            let entry = &self.library.entries[index];
            rows.push((index, depth));
            if !self.explorer.collapsed.contains(&entry.id)
                && let Some(items) = children.remove(&Some(entry.id))
            {
                stack.extend(items.into_iter().map(|e| (e, depth + 1)));
            }
        }
        rows
    }

    fn activate(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        self.explorer.selected = Some(id);
        if self.library.get(id).and_then(Entry::request).is_some() {
            self.reopen(id, window, cx);
        } else {
            if !self.explorer.collapsed.remove(&id) {
                self.explorer.collapsed.insert(id);
            }
            self.explorer.focus.focus(window, cx);
            cx.notify();
        }
    }

    fn rename_item(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.library.get(id) else {
            return;
        };
        let item = match entry.kind {
            Kind::Collection => Item::Collection,
            Kind::Folder => Item::Folder,
            Kind::Request(_) => Item::Request,
        };
        self.form(item, Some(entry.clone()), window, cx);
    }

    fn remove_item(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        if self.phase != Phase::Ready || self.prompting {
            return;
        }
        let Some(entry) = self.library.get(id) else {
            return;
        };
        let mut ids = HashSet::from([id]);
        for child in &self.library.entries {
            if child.parent.is_some_and(|p| ids.contains(&p)) {
                ids.insert(child.id);
            }
        }
        if self.drafts.iter().any(|draft| ids.contains(&draft.id)) {
            self.error = Some("Close the requests in this selection before deleting it.");
            cx.notify();
            return;
        }
        self.prompting = true;
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            &format!("Delete “{}”?", entry.name),
            Some(&format!(
                "This permanently removes {} saved item(s), including all contents.",
                ids.len()
            )),
            &["Cancel", "Delete"],
            cx,
        );
        cx.spawn_in(window, async move |shell, cx| {
            let answer = answer.await;
            let _ = shell.update_in(cx, |shell, window, cx| {
                shell.prompting = false;
                if answer != Ok(1) || shell.drafts.iter().any(|draft| ids.contains(&draft.id)) {
                    return;
                }
                let mut next = shell.library.clone();
                next.entries.retain(|e| !ids.contains(&e.id));
                next.collection_auth.retain(|id, _| !ids.contains(id));
                next.tabs.retain(|id| !ids.contains(id));
                next.recent.retain(|id| !ids.contains(id));
                next.active = next.active.filter(|id| !ids.contains(id));
                shell.write(next, window, cx, |shell, result, window, cx| {
                    shell.error = result.err();
                    shell.explorer.selected = None;
                    shell.explorer.focus.focus(window, cx);
                });
            });
        })
        .detach();
    }

    fn tree_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.explorer.focus.is_focused(window) || self.phase != Phase::Ready {
            return;
        }
        let key = event.keystroke.key.as_str();
        if key == "/" && event.keystroke.modifiers == Default::default() {
            self.search_requests("", window, cx);
            cx.stop_propagation();
            return;
        }
        let rows = self.rows();
        if rows.is_empty() {
            return;
        }
        let entries = &self.library.entries;
        let index = rows
            .iter()
            .position(|&(i, _)| Some(entries[i].id) == self.explorer.selected);
        if index.is_none() && matches!(key, "f2" | "delete") {
            return;
        }
        let i = index.unwrap_or(0);
        let entry = &entries[rows[i].0];
        let id = entry.id;
        let target = match key {
            "down" => Some(index.map(|i| (i + 1).min(rows.len() - 1)).unwrap_or(0)),
            "up" => Some(i.saturating_sub(1)),
            "home" => Some(0),
            "end" => Some(rows.len() - 1),
            "left" if entry.request().is_some() || self.explorer.collapsed.contains(&id) => rows
                .iter()
                .position(|&(i, _)| Some(entries[i].id) == entry.parent),
            "right" if !self.explorer.collapsed.contains(&id) => rows
                .iter()
                .position(|&(i, _)| entries[i].parent == Some(id)),
            "left" | "right" | "enter" | "f2" | "delete" => None,
            _ => return,
        };
        if let Some(index) = target {
            self.explorer.selected = Some(entries[rows[index].0].id);
            self.explorer
                .scroll
                .scroll_to_item(index, ScrollStrategy::Nearest);
        } else {
            match key {
                "enter" => self.activate(id, window, cx),
                "f2" => self.rename_item(id, window, cx),
                "delete" => self.remove_item(id, window, cx),
                "left" => {
                    self.explorer.collapsed.insert(id);
                }
                "right" => {
                    self.explorer.collapsed.remove(&id);
                }
                _ => {}
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn keyboard_menu(&mut self, _: &ShowContextMenu, w: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows();
        let Some((index, &(entry, _))) = rows
            .iter()
            .enumerate()
            .find(|(_, row)| Some(self.library.entries[row.0].id) == self.explorer.selected)
            .or_else(|| rows.first().map(|row| (0, row)))
        else {
            return;
        };
        let scroll = self.explorer.scroll.0.borrow().base_handle.clone();
        let bounds = scroll.bounds();
        let y = bounds.top() + scroll.offset().y + px((index + 1) as f32 * ROW_HEIGHT);
        self.row_menu(
            self.library.entries[entry].id,
            point(
                bounds.right() - px(32.),
                y.clamp(bounds.top(), bounds.bottom()),
            ),
            w,
            cx,
        );
    }

    fn row_menu(
        &mut self,
        id: Id,
        position: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.phase != Phase::Ready || self.prompting || w.has_active_dialog(cx) {
            return;
        }
        let Some(entry) = self.library.get(id) else {
            return;
        };
        let request = entry.request().is_some();
        let collection = entry.kind == Kind::Collection;
        self.explorer.selected = Some(id);
        let focus = self.explorer.focus.clone();
        focus.focus(w, cx);
        let open = cx.listener(move |s, _, w, cx| s.activate(id, w, cx));
        let rename = cx.listener(move |s, _, w, cx| s.rename_item(id, w, cx));
        let delete = cx.listener(move |s, _, w, cx| s.remove_item(id, w, cx));
        let menu = PopupMenu::build(w, cx, |menu, _, _| {
            let menu = menu.action_context(focus);
            let menu = if request {
                menu.item(PopupMenuItem::new("Open request").on_click(open))
            } else {
                menu.menu("New request…", Box::new(NewRequest))
                    .menu("New folder…", Box::new(NewFolder))
            };
            menu.when(collection, |m| {
                m.menu("Import collection…", Box::new(ImportCollection))
                    .menu("Export collection…", Box::new(ExportCollection))
            })
            .item(PopupMenuItem::new("Rename…").on_click(rename))
            .separator()
            .item(PopupMenuItem::new("Delete…").danger().on_click(delete))
        });
        cx.subscribe(&menu, |s, menu, _: &DismissEvent, cx| {
            if s.explorer
                .menu
                .as_ref()
                .is_some_and(|(open, _)| *open == menu)
            {
                s.explorer.menu = None;
                cx.notify();
            }
        })
        .detach();
        menu.focus_handle(cx).focus(w, cx);
        self.explorer.menu = Some((menu, position));
        cx.notify();
    }

    fn tree_row(
        &self,
        entry: &Entry,
        depth: usize,
        i: usize,
        w: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = entry.id;
        let current = self
            .drafts
            .get(self.active)
            .is_some_and(|draft| draft.id == id);
        let selected = self.explorer.selected == Some(id);
        let focused = self.explorer.focus.is_focused(w);
        let depth = depth.min(5);
        let inset = 20. * depth as f32;
        let mut row = div()
            .id(("tree-row", i))
            .relative()
            .flex()
            .items_center()
            .h(px(ROW_HEIGHT))
            .w_full()
            .gap(px(7.))
            .pr(px(4.))
            .pl(px(6. + inset))
            .text_size(px(13.5))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(0xebeeed)))
            .children((0..depth).map(|level| {
                div()
                    .absolute()
                    .left(px(12. + 20. * level as f32))
                    .top_0()
                    .bottom_0()
                    .w(px(1.))
                    .bg(rgb(BORDER))
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    s.row_menu(id, event.position, w, cx);
                }),
            )
            .on_click(cx.listener(move |s, _, w, cx| s.activate(id, w, cx)));
        if let Some(request) = entry.request() {
            row = row
                .pl(px(7. + inset))
                .when(current, |row| {
                    row.text_color(rgb(ACTIVE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(
                            div()
                                .absolute()
                                .left(px((inset - 9.).max(0.)))
                                .top(px(5.))
                                .bottom(px(5.))
                                .w(px(3.))
                                .bg(rgb(FOCUS)),
                        )
                })
                .child(
                    div()
                        .font_family(MONO)
                        .w(px(43.))
                        .flex_shrink_0()
                        .text_size(px(11.5))
                        .text_color(rgb(method_color(request.method)))
                        .child(request.method.label()),
                );
        } else {
            let closed = self.explorer.collapsed.contains(&id);
            row = row
                .when(entry.kind == Kind::Collection, |r| {
                    r.font_weight(FontWeight::SEMIBOLD)
                })
                .child(
                    div()
                        .w(px(14.))
                        .text_color(rgb(MUTED))
                        .child(icon(if closed { '\u{e5cc}' } else { '\u{e5cf}' })),
                )
                .child(icon(if closed { '\u{e2c7}' } else { '\u{e2c8}' }));
        }
        row.child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(entry.name.clone()),
        )
        .when(
            current || selected || entry.kind == Kind::Collection,
            |row| {
                row.child(
                    button(("row-menu", i))
                        .tab_stop(false)
                        .px(px(4.))
                        .aria_label(format!("Actions for {}", entry.name))
                        .child(icon('\u{e5d3}'))
                        .on_click(cx.listener(move |s, event: &gpui::ClickEvent, w, cx| {
                            cx.stop_propagation();
                            s.row_menu(id, event.position(), w, cx);
                        })),
                )
            },
        )
        .when(selected && focused, |row| {
            row.child(
                div()
                    .absolute()
                    .inset_0()
                    .border_2()
                    .border_color(rgb(FOCUS)),
            )
        })
    }

    pub(super) fn sidebar(&self, cx: &Context<Self>) -> Div {
        let rows = self.rows();
        let tree = self.explorer.focus.clone();
        let has_collection = self
            .library
            .entries
            .iter()
            .any(|e| e.kind == Kind::Collection);
        let search = button("search-requests")
            .flex_1()
            .min_w_0()
            .justify_start()
            .border_1()
            .border_color(rgb(BORDER))
            .bg(rgb(PAPER))
            .text_color(rgb(MUTED))
            .aria_label("Search requests")
            .child(icon('\u{e8b6}'))
            .child(div().min_w_0().flex_1().truncate().child("Search requests"))
            .child(palette::keycap(keys::hint(&SearchRequests, cx)))
            .on_click(cx.listener(|shell, _, window, cx| shell.search_requests("", window, cx)));
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(CANVAS))
            .overflow_hidden()
            .child(
                bar(44.)
                    .px(px(12.))
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .h_full()
                            .gap(px(6.))
                            .text_color(rgb(ACTIVE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .border_b_2()
                            .border_color(rgb(FOCUS))
                            .child(icon('\u{e2c8}'))
                            .child("Collections"),
                    )
                    .child(
                        button("history")
                            .ml_auto()
                            .px(px(4.))
                            .child(icon('\u{e889}'))
                            .child("History")
                            .on_click(
                                cx.listener(|shell, _, window, cx| shell.show_history(window, cx)),
                            ),
                    ),
            )
            .child(
                bar(52.).px(px(10.)).gap(px(4.)).child(search).child(
                    Button::new("create-item")
                        .ghost()
                        .w(px(32.))
                        .accessibility_label("Create new")
                        .child(icon('\u{e145}'))
                        .dropdown_menu(move |menu, _, _| {
                            menu.action_context(tree.clone())
                                .menu("New request…", Box::new(NewRequest))
                                .menu("New collection…", Box::new(NewCollection))
                                .item(
                                    PopupMenuItem::new("New folder…")
                                        .action(Box::new(NewFolder))
                                        .disabled(!has_collection),
                                )
                                .separator()
                                .menu("Import collection…", Box::new(ImportCollection))
                        }),
                ),
            )
            .child(
                div()
                    .id("tree")
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .px(px(10.))
                    .track_focus(&self.explorer.focus)
                    .tab_stop(true)
                    .on_action(cx.listener(Self::keyboard_menu))
                    .on_key_down(cx.listener(Self::tree_key))
                    .child(
                        uniform_list(
                            "saved-tree",
                            rows.len(),
                            cx.processor(move |s, range: std::ops::Range<usize>, w, cx| {
                                range
                                    .map(|i| {
                                        let (entry, depth) = rows[i];
                                        s.tree_row(&s.library.entries[entry], depth, i, w, cx)
                                    })
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&self.explorer.scroll)
                        .size_full(),
                    ),
            )
            .when_some(self.explorer.menu.as_ref(), |sidebar, (menu, position)| {
                sidebar.child(deferred(
                    anchored()
                        .position(*position)
                        .snap_to_window_with_margin(px(8.))
                        .child(menu.clone()),
                ))
            })
            .child(
                bar(40.)
                    .border_t_1()
                    .justify_between()
                    .child("Environments")
                    .child(
                        button("manage-env")
                            .aria_label("Manage environments")
                            .child(icon('\u{e145}'))
                            .on_click(cx.listener(|shell, _, window, cx| {
                                shell.environments(None, window, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .id("environment-rail")
                    .max_h(px(150.))
                    .overflow_y_scroll()
                    .children(
                        self.library
                            .environments
                            .iter()
                            .enumerate()
                            .map(|(i, env)| {
                                let id = env.id;
                                button(("environment", i))
                                    .h(px(34.))
                                    .w_full()
                                    .justify_start()
                                    .px(px(20.))
                                    .child(
                                        div()
                                            .text_color(rgb(if env.production {
                                                ERROR
                                            } else {
                                                FOCUS
                                            }))
                                            .child("●"),
                                    )
                                    .child(div().flex_1().truncate().child(env.name.clone()))
                                    .when(self.library.active_environment == Some(id), |row| {
                                        row.child("✓")
                                    })
                                    .on_click(cx.listener(move |shell, _, window, cx| {
                                        shell.environments(Some(id), window, cx)
                                    }))
                            }),
                    ),
            )
    }
}
