pub(crate) mod captures;
mod cookies;
mod create;
mod environments;
mod explorer;
mod export;
mod history;
mod import;
pub(crate) mod keys;
mod palette;
mod persistence;
mod results;
mod search;
mod settings;
mod targets;

use create::Item;
use explorer::Explorer;

use gpui::{
    App, Decorations, Div, Entity, FocusHandle, FontWeight, KeyBinding, ScrollHandle, SharedString,
    Stateful, WeakEntity, Window, actions, div, prelude::*, px, rgb,
};
use gpui_component::{
    TitleBar, WindowExt, h_resizable,
    input::{Enter, Input, InputState},
    resizable_panel,
};

use crate::{
    theme::*,
    workspace::{SharedClient, Workspace, bar, button, button_base, method_color},
};

use packet_core::{Entry, Id, Kind, Library, Method, Request};
use packet_services::storage::Store;
use persistence::Close;

actions!(
    packet,
    [
        NewRequest,
        FocusEnvironment,
        ManageEnvironments,
        NewCaptureVariable,
        ManageCookies,
        ShowHistory,
        ShowSettings,
        ShowShortcuts,
        ShowPalette,
        SearchRequests,
        ImportCollection,
        ExportCollection,
        ReviewTargets,
        SetCollectionAuth,
        NewCollection,
        NewFolder,
        ToggleExplorer,
        NextGroup,
        PreviousGroup,
        NextRequest,
        SaveRequest,
        CloseRequest,
        OpenRecent
    ]
);

pub fn bind_keys(cx: &mut App) {
    let pages = Some("Packet || Results || History");
    cx.bind_keys([
        KeyBinding::new(keys::SEARCH, SearchRequests, Some("Packet")),
        KeyBinding::new(keys::IMPORT, ImportCollection, Some("Packet")),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-k"
            } else {
                "ctrl-k"
            },
            ShowPalette,
            pages,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-,"
            } else {
                "ctrl-,"
            },
            ShowSettings,
            pages,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-/"
            } else {
                "ctrl-/"
            },
            ShowShortcuts,
            pages,
        ),
    ]);
    cx.bind_keys([KeyBinding::new(
        if cfg!(target_os = "macos") {
            "cmd-shift-h"
        } else {
            "ctrl-shift-h"
        },
        ShowHistory,
        Some("Packet || History"),
    )]);
    results::bind_keys(cx);
    cx.bind_keys([KeyBinding::new(
        keys::REVIEW,
        ReviewTargets,
        Some("Packet || Results"),
    )]);
    cx.bind_keys([
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-shift-j"
            } else {
                "ctrl-shift-j"
            },
            ManageCookies,
            Some("Packet || Results"),
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-shift-e"
            } else {
                "ctrl-shift-e"
            },
            ManageEnvironments,
            Some("Packet"),
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-e"
            } else {
                "ctrl-e"
            },
            FocusEnvironment,
            Some("Packet"),
        ),
        KeyBinding::new("f6", NextGroup, Some("Packet")),
        KeyBinding::new("shift-f6", PreviousGroup, Some("Packet")),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-n"
            } else {
                "ctrl-n"
            },
            NewRequest,
            Some("Packet"),
        ),
        KeyBinding::new("ctrl-tab", NextRequest, Some("Packet")),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-shift-n"
            } else {
                "ctrl-shift-n"
            },
            NewCollection,
            Some("Packet"),
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-alt-n"
            } else {
                "ctrl-alt-n"
            },
            NewFolder,
            Some("Packet"),
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-b"
            } else {
                "ctrl-b"
            },
            ToggleExplorer,
            Some("Packet"),
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-s"
            } else {
                "ctrl-s"
            },
            SaveRequest,
            Some("Packet"),
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-w"
            } else {
                "ctrl-w"
            },
            CloseRequest,
            Some("Packet"),
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-shift-t"
            } else {
                "ctrl-shift-t"
            },
            OpenRecent,
            Some("Packet"),
        ),
    ]);
}

struct Draft {
    id: Id,
    parent: Option<Id>,
    saved: Option<u64>,
    _changes: gpui::Subscription,
    name: SharedString,
    editor: Entity<Workspace>,
}

impl Draft {
    fn dirty(&self, cx: &App) -> bool {
        self.saved != Some(self.editor.read(cx).revision)
    }
}

#[derive(PartialEq)]
enum Phase {
    Loading,
    Failed(&'static str),
    Ready,
    Saving,
}

pub struct Shell {
    captures: captures::Queue,
    history: Option<history::Page>,
    journal: Option<packet_services::history::History>,
    run: Option<results::Run>,
    last_run: Option<results::Run>,
    environment_focus: FocusHandle,
    jars: packet_services::cookies::SharedJars,
    explorer: Explorer,
    library: Library,
    saved_recent: Vec<Id>,
    store: Option<Store>,
    phase: Phase,
    error: Option<&'static str>,
    exported: Option<std::path::PathBuf>,
    prompting: bool,
    drafts: Vec<Draft>,
    active: usize,
    tabs: ScrollHandle,
    tab_focus: FocusHandle,
    welcome: FocusHandle,
    client: SharedClient,
    demo: bool,
}

impl Shell {
    pub fn new(demo: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut shell = Self::empty(demo, cx);
        if demo {
            shell.open(
                &Entry::new(
                    "Preview order",
                    None,
                    Kind::Request(Request::new(Method::Post, String::new()).into()),
                ),
                window,
                cx,
            );
        } else {
            shell.load(window, cx);
        }
        shell
    }

    fn empty(demo: bool, cx: &mut Context<Self>) -> Self {
        Self {
            captures: Default::default(),
            history: None,
            journal: None,
            run: None,
            last_run: None,
            environment_focus: cx.focus_handle(),
            jars: Default::default(),
            explorer: Explorer::new(cx),
            phase: Phase::Ready,
            store: None,
            error: None,
            exported: None,
            prompting: false,
            library: Library::default(),
            saved_recent: Vec::new(),
            drafts: Vec::new(),
            active: 0,
            tabs: ScrollHandle::new(),
            tab_focus: cx.focus_handle(),
            welcome: cx.focus_handle(),
            client: SharedClient::default(),
            demo,
        }
    }

    fn open(&mut self, entry: &Entry, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.drafts.iter().position(|draft| draft.id == entry.id) {
            self.select(index, window, cx);
            return;
        }
        let Some(request) = entry.request() else {
            return;
        };
        let editor =
            cx.new(|cx| Workspace::restore(self.demo, request, self.client.clone(), window, cx));
        let shell = cx.weak_entity();
        editor.update(cx, |view, cx| {
            view.source = Some((shell, entry.id));
            view.history = self.journal.clone().map(|h| (h, entry.name.clone()));
            view.configure(&self.library, &self.library, entry.parent, &self.jars, cx)
        });
        let changes = cx.observe(&editor, |_, _, cx| cx.notify());
        self.drafts.push(Draft {
            id: entry.id,
            parent: entry.parent,
            saved: self.library.get(entry.id).map(|_| 0),
            name: entry.name.clone().into(),
            editor,
            _changes: changes,
        });
        self.select(self.drafts.len() - 1, window, cx);
    }

    fn reopen(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(entry) = self.library.get(id).cloned() {
            self.open(&entry, window, cx);
        }
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if window.viewport_size().width < px(1180.) {
            self.explorer.visible = false;
        }
        self.active = index;
        self.explorer.selected = Some(self.drafts[index].id);
        if self.drafts[index].saved.is_some() {
            self.library.remember(self.drafts[index].id);
        }
        self.tabs.scroll_to_item(index);
        self.drafts[index]
            .editor
            .update(cx, |editor, cx| editor.focus_url(window, cx));
        cx.notify();
    }

    // A Vim prompt disappears on blur. Restore its owning editor instead.
    fn overlay_origin(&self, window: &Window, cx: &App) -> Option<FocusHandle> {
        self.drafts
            .get(self.active)
            .and_then(|d| d.editor.read(cx).vim_origin(window, cx))
            .or_else(|| window.focused(cx))
    }

    fn cycle_focus(&self, reverse: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.phase, Phase::Ready | Phase::Saving) {
            return;
        }
        let mut groups = Vec::new();
        if self.explorer.visible {
            groups.push(self.explorer.focus.clone());
        }
        if let Some(draft) = self.drafts.get(self.active) {
            groups.push(self.tab_focus.clone());
            groups.extend(draft.editor.read(cx).focus_groups(window, cx));
        } else {
            groups.push(self.welcome.clone());
        }
        if reverse {
            groups.reverse();
        }
        let current = groups
            .iter()
            .position(|focus| focus.contains_focused(window, cx));
        groups[current.map_or(0, |i| (i + 1) % groups.len())].focus(window, cx);
        cx.notify();
    }

    fn new_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.form(Item::Request, None, window, cx);
    }

    fn welcome(&self, cx: &Context<Self>) -> Div {
        let saved = self
            .library
            .entries
            .iter()
            .any(|entry| entry.request().is_some());
        let recent = !self.library.recent.is_empty();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .justify_center()
            .pb(px(54.))
            .child(mark(54.))
            .child(
                div()
                    .mt(px(16.))
                    .text_size(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if recent {
                        "Recent requests"
                    } else if saved {
                        "Open a request"
                    } else {
                        "No requests yet"
                    }),
            )
            .child(
                div()
                    .mt(px(6.))
                    .mb(px(24.))
                    .text_color(rgb(MUTED))
                    .child(if saved {
                        "Open a saved request or start a new one."
                    } else {
                        "Create a request or import a collection to get started."
                    }),
            )
            .children(
                self.library
                    .recent
                    .iter()
                    .filter_map(|&id| self.library.get(id))
                    .chain(
                        self.library
                            .entries
                            .iter()
                            .filter(|e| !recent && e.request().is_some()),
                    )
                    .take(5)
                    .enumerate()
                    .map(|(index, entry)| {
                        let id = entry.id;
                        let method = entry.request().unwrap().method.label();
                        button(("recent", index))
                            .w(px(320.))
                            .justify_start()
                            .when(!entry.name.starts_with(&format!("{method} ")), |row| {
                                row.child(method)
                            })
                            .child(div().truncate().child(entry.name.clone()))
                            .on_click(
                                cx.listener(move |shell, _, window, cx| {
                                    shell.reopen(id, window, cx)
                                }),
                            )
                    }),
            )
            .child(
                primary("first-request")
                    .mt(px(16.))
                    .track_focus(&self.welcome)
                    .child(icon('\u{e145}'))
                    .child("New request")
                    .child(keys::hint(&NewRequest, cx))
                    .on_click(cx.listener(|shell, _, window, cx| shell.new_request(window, cx))),
            )
            .child(
                button("first-collection")
                    .mt(px(16.))
                    .child(icon('\u{f500}'))
                    .child("New collection")
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.form(Item::Collection, None, window, cx)
                    })),
            )
            .child(
                button("first-import")
                    .mt(px(8.))
                    .child(icon('\u{f090}'))
                    .child("Import collection")
                    .child(keys::hint(&ImportCollection, cx))
                    .on_click(cx.listener(|s, _, w, cx| s.import_collection(w, cx))),
            )
    }

    fn request_tabs(&self, cx: &Context<Self>) -> Div {
        let tabs = div()
            .id("request-tabs")
            .track_focus(&self.tab_focus)
            .focus_visible(|style| style.border_b_2().border_color(rgb(FOCUS)))
            .on_key_down(
                cx.listener(|shell, event: &gpui::KeyDownEvent, window, cx| {
                    if let Some(index) =
                        crate::workspace::tab_index(event, shell.active, shell.drafts.len())
                    {
                        shell.select(index, window, cx);
                        shell.tab_focus.focus(window, cx);
                    } else if event.keystroke.key == "enter" {
                        shell.select(shell.active, window, cx);
                    } else {
                        return;
                    }
                    cx.stop_propagation();
                }),
            )
            .flex()
            .h_full()
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(&self.tabs)
            .children(self.drafts.iter().enumerate().map(|(index, draft)| {
                let method = draft.editor.read(cx).method;
                button(("request", index))
                    .h_full()
                    .rounded_none()
                    .px(px(20.))
                    .border_r_1()
                    .border_color(rgb(BORDER))
                    .when(index == self.active, |tab| {
                        tab.bg(rgb(PAPER)).border_t_2().border_color(rgb(FOCUS))
                    })
                    .child(
                        div()
                            .font_family(MONO)
                            .text_color(rgb(method_color(method)))
                            .text_size(px(12.))
                            .child(method.label()),
                    )
                    .child(div().max_w(px(240.)).truncate().child(draft.name.clone()))
                    .when(!self.demo, |tab| {
                        let id = draft.id;
                        tab.when(draft.dirty(cx), |tab| tab.child("•")).child(
                            button(("close-tab", index))
                                .px(px(4.))
                                .aria_label("Close request")
                                .child("×")
                                .on_click(cx.listener(move |shell, _, window, cx| {
                                    cx.stop_propagation();
                                    shell.close(Close::Tab(id), window, cx);
                                })),
                        )
                    })
                    .on_click(
                        cx.listener(move |shell, _, window, cx| shell.select(index, window, cx)),
                    )
            }));
        bar(44.)
            .pl_0()
            .bg(rgb(CANVAS))
            .child(tabs)
            .when(!self.demo, |bar| {
                bar.child(
                    button("new-request")
                        .aria_label("New request")
                        .child(icon('\u{e145}'))
                        .on_click(
                            cx.listener(|shell, _, window, cx| shell.new_request(window, cx)),
                        ),
                )
            })
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(run) = &self.run {
            return self.results(run, window, cx);
        }
        if self.history.is_some() {
            return self.history_page(window, cx);
        }
        let compact = window.viewport_size().width < px(1180.);
        if compact && !self.explorer.compact && self.explorer.visible {
            self.toggle_explorer(window, cx);
        }
        self.explorer.compact = compact;
        let client_title = cfg!(target_os = "linux")
            && matches!(window.window_decorations(), Decorations::Client { .. });
        let page = div()
            .size_full()
            .flex()
            .flex_col()
            .key_context("Packet")
            .on_action(cx.listener(|s, _: &ExportCollection, w, cx| s.export_collection(w, cx)))
            .on_action(cx.listener(|s, _: &ImportCollection, w, cx| s.import_collection(w, cx)))
            .on_action(cx.listener(|s, _: &SearchRequests, w, cx| s.search_requests("", w, cx)))
            .on_action(cx.listener(|s, _: &ShowPalette, w, cx| s.palette(w, cx)))
            .on_action(cx.listener(|s, _: &ShowSettings, w, cx| s.settings(false, w, cx)))
            .on_action(cx.listener(|s, _: &ShowShortcuts, w, cx| s.settings(true, w, cx)))
            .on_action(
                cx.listener(|shell, _: &ShowHistory, window, cx| shell.show_history(window, cx)),
            )
            .on_action(cx.listener(|shell, _: &ReviewTargets, window, cx| shell.review(window, cx)))
            .on_action(
                cx.listener(|shell, _: &crate::workspace::FocusUrl, window, cx| {
                    if let Some(draft) = shell.drafts.get(shell.active) {
                        draft
                            .editor
                            .update(cx, |editor, cx| editor.select_url(window, cx));
                    }
                }),
            )
            .on_action(cx.listener(|shell, _: &FocusEnvironment, window, cx| {
                if !shell.demo && shell.phase == Phase::Ready {
                    shell.environment_focus.focus(window, cx);
                }
            }))
            .on_action(
                cx.listener(|shell, _: &ManageCookies, window, cx| shell.cookies(window, cx)),
            )
            .on_action(cx.listener(|shell, _: &SetCollectionAuth, window, cx| {
                shell.collection_auth(window, cx)
            }))
            .on_action(cx.listener(|shell, _: &NewCaptureVariable, window, cx| {
                if shell.phase == Phase::Ready && !shell.demo && !window.has_active_dialog(cx) {
                    shell.edit_environments(None, None, true, window, cx);
                }
            }))
            .on_action(cx.listener(|shell, _: &ManageEnvironments, window, cx| {
                shell.environments(None, window, cx)
            }))
            .on_action(
                cx.listener(|shell, _: &NextGroup, window, cx| {
                    shell.cycle_focus(false, window, cx)
                }),
            )
            .on_action(cx.listener(|shell, _: &PreviousGroup, window, cx| {
                shell.cycle_focus(true, window, cx)
            }))
            .on_action(cx.listener(|shell, _: &NewCollection, window, cx| {
                shell.form(Item::Collection, None, window, cx)
            }))
            .on_action(cx.listener(|shell, _: &NewFolder, window, cx| {
                shell.form(Item::Folder, None, window, cx)
            }))
            .on_action(cx.listener(|shell, _: &ToggleExplorer, window, cx| {
                shell.toggle_explorer(window, cx)
            }))
            .on_action(
                cx.listener(|shell, _: &SaveRequest, window, cx| shell.save_active(window, cx)),
            )
            .on_action(cx.listener(|shell, _: &CloseRequest, window, cx| {
                if let Some(draft) = shell.drafts.get(shell.active) {
                    shell.close(Close::Tab(draft.id), window, cx);
                }
            }))
            .on_action(cx.listener(|shell, _: &OpenRecent, window, cx| {
                if let Some(&id) = shell
                    .library
                    .recent
                    .iter()
                    .find(|&&id| !shell.drafts.iter().any(|d| d.id == id))
                {
                    shell.reopen(id, window, cx);
                }
            }))
            .on_action(
                cx.listener(|shell, _: &NewRequest, window, cx| shell.new_request(window, cx)),
            )
            .on_action(cx.listener(|shell, _: &NextRequest, window, cx| {
                if shell.drafts.len() > 1 {
                    shell.select((shell.active + 1) % shell.drafts.len(), window, cx);
                }
            }))
            .bg(rgb(PAPER))
            .font_family(INTER)
            .text_size(px(14.))
            .text_color(rgb(INK))
            .when(client_title, |page| {
                page.child(TitleBar::new().on_close_window(
                    cx.listener(|shell, _, window, cx| shell.close_window(window, cx)),
                ))
            })
            .child(
                bar(56.)
                    .child(signature())
                    .when(
                        !self.demo && matches!(self.phase, Phase::Ready | Phase::Saving),
                        |row| {
                            row.child(
                                button("toggle-explorer")
                                    .aria_label("Toggle collections")
                                    .child(icon('\u{e9e2}'))
                                    .on_click(cx.listener(|shell, _, window, cx| {
                                        shell.toggle_explorer(window, cx)
                                    })),
                            )
                        },
                    )
                    .when(!self.demo && self.phase == Phase::Ready, |bar| {
                        bar.child(self.search_button(window, cx))
                    })
                    .child(div().flex_1())
                    .when(
                        !self.demo
                            && !self.explorer.visible
                            && self.phase == Phase::Ready
                            && window.viewport_size().width >= px(890.),
                        |row| {
                            row.child(button("history").child("History").on_click(
                                cx.listener(|shell, _, window, cx| shell.show_history(window, cx)),
                            ))
                        },
                    )
                    .when(
                        self.last_run.as_ref().is_some_and(|run| {
                            self.drafts
                                .get(self.active)
                                .is_some_and(|d| d.id == run.request_id)
                        }),
                        |row| {
                            row.child(button("last-run").child("Last run").on_click(
                                cx.listener(|shell, _, window, cx| shell.restore_run(window, cx)),
                            ))
                        },
                    )
                    .when(self.demo, |row| row.child("Offline example"))
                    .when(
                        !self.demo && matches!(self.phase, Phase::Ready | Phase::Saving),
                        |row| {
                            row.child(
                                button("cookies")
                                    .child(icon('\u{eaac}'))
                                    .aria_label("Cookies")
                                    .when(window.viewport_size().width >= px(940.), |b| {
                                        b.child("Cookies")
                                    })
                                    .on_click(cx.listener(|shell, _, window, cx| {
                                        shell.cookies(window, cx)
                                    })),
                            )
                            .child(self.environment_menu(cx))
                            .child(self.settings_button(cx))
                        },
                    )
                    .when(!self.demo && !self.drafts.is_empty(), |row| {
                        row.child(
                            button("save")
                                .child(if self.phase == Phase::Saving {
                                    "Saving…"
                                } else if self.drafts[self.active].dirty(cx) {
                                    "Save"
                                } else {
                                    "Saved"
                                })
                                .on_click(cx.listener(|shell, _, window, cx| {
                                    shell.save_active(window, cx)
                                })),
                        )
                    }),
            )
            .when_some(self.exported.clone(), |page, path| {
                page.child(
                    bar(40.)
                        .text_color(rgb(ACTIVE))
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .child(format!("Exported to {}", path.display())),
                        )
                        .child(
                            button("reveal-export")
                                .child("Reveal in folder")
                                .on_click(move |_, _, cx| cx.reveal_path(&path)),
                        )
                        .child(
                            button("dismiss-export")
                                .aria_label("Dismiss")
                                .child(icon('\u{e5cd}'))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.exported = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when_some(self.error, |page, error| {
                page.child(bar(40.).text_color(rgb(ERROR)).child(error))
            });
        match self.phase {
            Phase::Loading => return page.child(bar(60.).child("Opening workspace…")),
            Phase::Failed(message) => {
                return page.child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(16.))
                        .child(message)
                        .child(
                            primary("retry")
                                .track_focus(&self.welcome)
                                .child("Retry")
                                .on_click(
                                    cx.listener(|shell, _, window, cx| shell.load(window, cx)),
                                ),
                        ),
                );
            }
            _ => {}
        }
        let main = div()
            .size_full()
            .flex()
            .flex_col()
            .min_w_0()
            .overflow_hidden();
        let main = if let Some(draft) = self.drafts.get(self.active) {
            main.child(self.request_tabs(cx))
                .when_some(
                    self.library
                        .active_environment
                        .and_then(|env| self.captures.error(draft.id, env)),
                    |main, message| main.child(bar(36.).text_color(rgb(ERROR)).child(message)),
                )
                .child(div().flex_1().min_h_0().child(draft.editor.clone()))
        } else {
            main.child(self.welcome(cx))
        };
        let content = div().flex_1().min_h_0();
        page.child(if self.explorer.visible {
            content.child(
                h_resizable("explorer-split")
                    .child(
                        resizable_panel()
                            .size(px(264.))
                            .fixed()
                            .size_range(px(192.)..px(420.))
                            .child(self.sidebar(cx)),
                    )
                    .child(
                        resizable_panel()
                            .size_range(px(420.)..gpui::Pixels::MAX)
                            .child(main),
                    ),
            )
        } else {
            content.child(main)
        })
    }
}

fn primary(id: &'static str) -> Stateful<Div> {
    button_base(id)
        .h(px(40.))
        .px(px(18.))
        .gap(px(12.))
        .bg(rgb(0x202829))
        .text_color(rgb(PAPER))
        .rounded(px(6.))
        .hover(|style| style.bg(rgb(0x354041)))
}

// GPUI's Linux fallback prompt clips long destination lists and has no
// keyboard navigation. Keep both decisions inside the modal focus scope.
pub(crate) fn confirm_run(
    title: &'static str,
    detail: String,
    cancel: &'static str,
    accept: String,
    window: &mut Window,
    cx: &mut App,
    confirmed: impl Fn(&mut Window, &mut App) + 'static,
) {
    let focus = cx.focus_handle();
    let initial = focus.clone();
    let confirmed = std::rc::Rc::new(confirmed);
    window.open_dialog(cx, move |dialog, window, _| {
        let confirmed = confirmed.clone();
        dialog
            .title(title)
            .centered()
            .w(px(580.).min(window.viewport_size().width - px(36.)))
            .keyboard(false)
            .overlay_closable(false)
            .close_button(false)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .on_key_down(|event, window, cx| {
                        if event.keystroke.key == "escape" {
                            cx.stop_propagation();
                            window.close_dialog(cx);
                        }
                    })
                    .child(
                        div()
                            .id("warning")
                            .max_h(window.viewport_size().height - px(220.))
                            .overflow_y_scroll()
                            .rounded(px(6.))
                            .bg(rgb(0xfff2d9))
                            .text_color(rgb(0x884400))
                            .p(px(14.))
                            .text_size(px(14.))
                            .child(detail.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(12.))
                            .child(
                                button("decline")
                                    .track_focus(&initial)
                                    .child(cancel)
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(primary("accept").child(accept.clone()).on_click(
                                move |_, window, cx| {
                                    window.close_dialog(cx);
                                    confirmed(window, cx);
                                },
                            )),
                    ),
            )
    });
    focus.focus(window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use gpui_component::Root;

    #[gpui::test]
    fn keyboard_can_create_and_switch_local_drafts(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            bind_keys(cx);
            crate::workspace::bind_keys(cx);
        });
        let mut shell = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let page = cx.new(|cx| {
                let shell = Shell::empty(false, cx);
                shell.welcome.focus(window, cx);
                shell
            });
            shell = Some(page.clone());
            Root::new(page, window, cx)
        });
        let shell = shell.unwrap();
        let new = if cfg!(target_os = "macos") {
            "cmd-n"
        } else {
            "ctrl-n"
        };
        for name in ["First", "Second"] {
            cx.simulate_keystrokes(new);
            cx.simulate_input(name);
            cx.simulate_keystrokes(if cfg!(target_os = "macos") {
                "cmd-enter"
            } else {
                "ctrl-enter"
            });
            cx.update(|_, cx| {
                let page = shell.read(cx);
                assert_eq!(page.drafts[page.active].name.as_ref(), name);
                assert!(page.client.get().is_none());
            });
        }
        cx.simulate_keystrokes("ctrl-tab");
        cx.update(|_, cx| assert_eq!(shell.read(cx).active, 0));
        cx.simulate_keystrokes("shift-f6 right");
        cx.update(|window, cx| {
            assert!(shell.read(cx).tab_focus.is_focused(window));
            assert_eq!(shell.read(cx).active, 1);
        });
        cx.simulate_keystrokes("enter f6");
        cx.simulate_input("42");
        cx.update(|_, cx| {
            let request = shell.read(cx).drafts[1].editor.read(cx).snapshot(cx);
            assert_eq!(request.cases[0].body, "42");
        });
        for width in [1440., 1180., 1179., 940., 939., 640.] {
            cx.simulate_resize(gpui::size(px(width), px(800.)));
            cx.run_until_parked();
            if width == 1440. {
                cx.simulate_keystrokes(if cfg!(target_os = "macos") {
                    "cmd-b"
                } else {
                    "ctrl-b"
                });
            }
            cx.update(|_, cx| {
                assert_eq!(shell.read(cx).explorer.visible, width >= 1180.);
                assert!(shell.read(cx).client.get().is_none());
            });
        }
    }
}
