use super::*;
use gpui::{ExternalPaths, Focusable, PathPromptOptions, Subscription, Task};
use gpui_component::{
    Disableable,
    button::{Button, ButtonVariants},
    input::InputEvent,
    menu::{DropdownMenu, PopupMenuItem},
};
use packet_services::import::{self, Preview, Source};
use std::path::PathBuf;

struct Import {
    shell: WeakEntity<Shell>,
    scope: FocusHandle,
    file_focus: FocusHandle,
    source: Source,
    name: Entity<InputState>,
    file: Option<String>,
    preview: Option<Preview>,
    server: Option<usize>,
    loading: Option<Task<()>>,
    saving: bool,
    error: Option<String>,
    _keys: Subscription,
}

impl Shell {
    pub(super) fn import_collection(&self, w: &mut Window, cx: &mut Context<Self>) {
        if self.demo
            || self.prompting
            || self.phase != Phase::Ready
            || self.store.is_none()
            || self.run.is_some()
            || self.history.is_some()
            || w.has_active_dialog(cx)
        {
            return;
        }
        let shell = cx.weak_entity();
        let file_focus = cx.focus_handle();
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("Collection name"));
        let view = cx.new(|cx: &mut Context<Import>| {
            cx.subscribe(&name, |s, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    s.error = None;
                    cx.notify();
                }
            })
            .detach();
            let weak = cx.weak_entity();
            let keys = cx.intercept_keystrokes(move |event, w, cx| {
                let key = &event.keystroke;
                if key.key == "enter"
                    && key.modifiers.secondary(cx)
                    && let Some(view) = weak.upgrade()
                    && view.read(cx).scope.contains_focused(w, cx)
                {
                    cx.stop_propagation();
                    if !key.modifiers.shift && !key.modifiers.alt {
                        view.update(cx, |s, cx| s.submit(w, cx));
                    }
                }
            });
            Import {
                shell,
                scope: cx.focus_handle(),
                file_focus: file_focus.clone(),
                source: Source::Postman,
                name,
                file: None,
                preview: None,
                server: None,
                saving: false,
                loading: None,
                error: None,
                _keys: keys,
            }
        });
        w.open_dialog(cx, move |dialog, w, cx| {
            let active = !view.read(cx).saving;
            dialog
                .title(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.))
                        .child(icon('\u{f090}'))
                        .child("Import collection"),
                )
                .centered()
                .rounded(px(12.))
                .w(px(704.).min(w.viewport_size().width - px(32.)))
                .keyboard(active)
                .close_button(active)
                .overlay_closable(active)
                .child(view.clone())
        });
        file_focus.focus(w, cx);
    }
}

impl Import {
    fn clear(&mut self) {
        // Dropping the task disconnects stale results, including after a format change.
        self.loading = None;
        self.file = None;
        self.preview = None;
        self.error = None;
        self.server = None;
    }

    fn choose(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.loading.is_some() {
            return;
        }
        let selected = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(w, async move |view, cx| {
            let result = selected.await;
            let _ = view.update_in(cx, |view, w, cx| match result {
                Ok(Ok(Some(paths))) => view.load(&paths, w, cx),
                Ok(Ok(None)) => {}
                _ => {
                    view.error =
                        Some("Could not open the file picker. Drop a local file here.".into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn load(&mut self, paths: &[PathBuf], w: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.clear();
        self.file_focus.focus(w, cx);
        cx.notify();
        let [path] = paths else {
            self.error = Some("Choose one file at a time.".into());
            return;
        };
        let path = path.clone();
        self.file = Some(
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        );
        let parse = cx.background_spawn(async move { import::load(&path) });
        self.loading = Some(cx.spawn_in(w, async move |view, cx| {
            let result = parse.await;
            let _ = view.update_in(cx, |view, w, cx| {
                view.loading = None;
                match result {
                    Ok(preview) => {
                        view.source = preview.source;
                        view.name.update(cx, |field, cx| {
                            field.set_value(preview.name().to_owned(), w, cx);
                            field.focus(w, cx);
                            field.select_all(w, cx);
                        });
                        view.preview = Some(preview);
                    }
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            });
        }));
    }

    fn validate(&self, preview: &Preview, cx: &App) -> Result<(), &'static str> {
        let shell = self.shell.upgrade().ok_or("Workspace closed.")?;
        let shell = shell.read(cx);
        let name = self.name.read(cx).value();
        if shell
            .drafts
            .iter()
            .any(|d| d.parent.is_none() && d.name == name.trim())
        {
            return Err("An open request already has that name.");
        }
        preview.validate(&shell.library, &name)
    }

    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(preview) = &self.preview else { return };
        if self.saving || self.validate(preview, cx).is_err() {
            return;
        }
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let name = self.name.read(cx).value();
        let view = cx.weak_entity();
        let next = preview.prepare(&shell.read(cx).library, &name, self.server);
        let (next, root) = match next {
            Ok(value) => value,
            Err(error) => {
                self.error = Some(error.into());
                cx.notify();
                return;
            }
        };
        self.saving = true;
        self.error = None;
        cx.notify();
        shell.update(cx, |s, cx| {
            s.write(next, w, cx, move |s, result, w, cx| {
                if let Err(error) = result {
                    let _ = view.update(cx, |view, cx| {
                        view.error = Some(error.into());
                        view.saving = false;
                        cx.notify();
                    });
                    return;
                }
                w.close_dialog(cx);
                s.reveal(root, w, cx);
            });
        });
    }

    fn formats(&self, cx: &Context<Self>) -> Div {
        let choices = [
            (
                Source::Postman,
                '\u{f500}',
                "Postman Collection",
                "v2.1 · JSON",
            ),
            (
                Source::OpenApi,
                '\u{e86f}',
                "OpenAPI",
                "3.0 or 3.1 · JSON or YAML",
            ),
        ];
        div()
            .flex()
            .gap(px(12.))
            .children(choices.map(|(source, glyph, title, description)| {
                let selected = self.source == source;
                button(title)
                    .flex_1()
                    .min_w_0()
                    .h(px(68.))
                    .px(px(16.))
                    .gap(px(12.))
                    .border_1()
                    .border_color(rgb(BORDER))
                    .rounded(px(6.))
                    .tab_stop(selected)
                    .when(selected, |b| {
                        b.bg(rgb(0xeff8f6))
                            .border_color(rgb(FOCUS))
                            .text_color(rgb(ACTIVE))
                    })
                    .child(icon(glyph))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_color(rgb(MUTED))
                                    .text_size(px(12.))
                                    .child(description),
                            ),
                    )
                    .child(
                        div()
                            .rounded_full()
                            .size(px(16.))
                            .border_1()
                            .border_color(rgb(BORDER))
                            .bg(rgb(PAPER))
                            .when(selected, |c| c.border_4().border_color(rgb(FOCUS))),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if !s.saving && s.source != source {
                            s.clear();
                            s.source = source;
                            s.file_focus.focus(w, cx);
                            cx.notify();
                        }
                    }))
            }))
    }

    fn file_row(&self, cx: &Context<Self>) -> Stateful<Div> {
        let choose = Button::new("choose-file")
            .ghost()
            .track_focus(&self.file_focus)
            .text_color(rgb(ACTIVE))
            .font_weight(FontWeight::SEMIBOLD)
            .label(if self.loading.is_some() {
                "Reading…"
            } else if self.file.is_some() {
                "Change file…"
            } else {
                "Choose file…"
            })
            .on_click(cx.listener(|s, _, w, cx| s.choose(w, cx)));
        div()
            .id("drop-file")
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(6.))
            .p(px(12.))
            .bg(rgb(CANVAS))
            .border_1()
            .border_color(rgb(BORDER))
            .drag_over::<ExternalPaths>(|style, _, _, _| {
                style.bg(rgb(SELECTED)).border_color(rgb(FOCUS))
            })
            .on_drop(cx.listener(|s, paths: &ExternalPaths, w, cx| s.load(paths.paths(), w, cx)))
            .when_some(self.file.clone(), |row, file| {
                row.child(icon('\u{e873}'))
                    .child(div().min_w_0().truncate().font_family(MONO).child(file))
            })
            .when(self.file.is_none(), |row| {
                row.h(px(112.))
                    .justify_center()
                    .child(icon('\u{f090}'))
                    .child("Drop a local file here or")
            })
            .when_some(self.preview.as_ref(), |r, p| {
                r.child(
                    div()
                        .text_color(rgb(MUTED))
                        .child(format!("{:.1} KB", p.bytes as f64 / 1024.)),
                )
            })
            .when(self.file.is_some(), |row| row.child(div().flex_1()))
            .child(choose)
    }

    fn summary(&self, p: &Preview, w: &Window, cx: &Context<Self>) -> Div {
        let shell = self.shell.upgrade();
        let env = shell
            .as_ref()
            .and_then(|s| s.read(cx).library.environment());
        let base = (p.source == Source::OpenApi && self.server.is_none()).then_some("base_url");
        let missing = p
            .variables
            .iter()
            .map(String::as_str)
            .chain(base)
            .filter(|key| !env.is_some_and(|env| env.variables.iter().any(|v| v.name == *key)))
            .collect::<std::collections::BTreeSet<_>>();
        let mut warnings = p
            .warnings
            .iter()
            .map(|(what, count)| format!("{what}: {count}"))
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            warnings.push(format!(
                "Missing variables: {}",
                missing.into_iter().collect::<Vec<_>>().join(", ")
            ));
        }
        let mut summary = div()
            .debug_selector(|| "import-preview".into())
            .flex()
            .flex_col()
            .gap(px(10.))
            .flex_shrink_0()
            .child("New collection name")
            .child(
                div()
                    .rounded(px(6.))
                    .border_2()
                    .border_color(if self.name.focus_handle(cx).is_focused(w) {
                        rgb(FOCUS)
                    } else {
                        rgb(PAPER)
                    })
                    .child(
                        Input::new(&self.name)
                            .disabled(self.saving)
                            .focus_bordered(false)
                            .aria_label("New collection name"),
                    ),
            );
        if p.source == Source::OpenApi {
            let choices = std::iter::once((None, "{{base_url}} · Environment".to_owned()))
                .chain(
                    p.servers
                        .iter()
                        .enumerate()
                        .map(|(i, s)| (Some(i), s.clone())),
                )
                .collect::<Vec<_>>();
            let current = self.server;
            let label = choices[current.map_or(0, |i| i + 1)].1.clone();
            let view = cx.weak_entity();
            summary = summary.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child("Server")
                    .child(
                        Button::new("server")
                            .dropdown_caret(true)
                            .label(label)
                            .dropdown_menu(move |mut menu, _, _| {
                                for (index, name) in &choices {
                                    let view = view.clone();
                                    let index = *index;
                                    menu = menu.item(
                                        PopupMenuItem::new(name.clone())
                                            .checked(index == current)
                                            .on_click(move |_, _, cx| {
                                                let _ = view.update(cx, |s, cx| {
                                                    s.server = index;
                                                    cx.notify();
                                                });
                                            }),
                                    );
                                }
                                menu.scrollable(true)
                            }),
                    ),
            );
        }
        summary
            .child(
                div()
                    .mt(px(6.))
                    .flex()
                    .items_center()
                    .child("Import preview")
                    .child(
                        div()
                            .ml_auto()
                            .text_color(rgb(MUTED))
                            .text_size(px(12.))
                            .child(format!(
                                "{} · {}",
                                count(p.folders.len(), "folder"),
                                count(p.requests, "request")
                            )),
                    ),
            )
            .when(!p.folders.is_empty(), |s| {
                s.child(
                    gpui::uniform_list(
                        "folders",
                        p.folders.len(),
                        cx.processor(|s, range: std::ops::Range<usize>, _, _| {
                            let Some(p) = &s.preview else {
                                return Vec::new();
                            };
                            range
                                .map(|i| {
                                    let (name, n) = &p.folders[i];
                                    bar(38.)
                                        .w_full()
                                        .px(px(12.))
                                        .child(icon('\u{e2c7}'))
                                        .child(div().flex_1().truncate().child(name.clone()))
                                        .child(
                                            div()
                                                .text_color(rgb(MUTED))
                                                .text_size(px(12.))
                                                .child(count(*n, "request")),
                                        )
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .h(px(38. * p.folders.len().min(3) as f32))
                    .border_1()
                    .border_color(rgb(BORDER))
                    .rounded(px(5.)),
                )
            })
            .when(!warnings.is_empty(), |s| {
                s.child(
                    div()
                        .mt(px(6.))
                        .rounded(px(6.))
                        .bg(rgb(0xfff4d9))
                        .text_color(rgb(0x834003))
                        .flex()
                        .gap(px(10.))
                        .p(px(12.))
                        .child(icon('\u{f083}'))
                        .child(div().flex_1().min_w_0().child(warnings.join("\n"))),
                )
            })
    }
}

fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

impl Render for Import {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let valid = self.preview.as_ref().map(|p| self.validate(p, cx));
        let can_submit = matches!(valid, Some(Ok(()))) && !self.saving;
        let error = self
            .error
            .as_deref()
            .or_else(|| valid.and_then(Result::err));
        let label = if self.saving {
            "Importing…".to_string()
        } else {
            self.preview.as_ref().map_or_else(
                || "Import".into(),
                |p| format!("Import {}", count(p.requests, "request")),
            )
        };
        div()
            .flex()
            .flex_col()
            .track_focus(&self.scope)
            .gap(px(14.))
            .text_size(px(13.5))
            .child(
                div()
                    .id("import-body")
                    .max_h(w.viewport_size().height - px(200.))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(16.))
                            .p(px(2.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(10.))
                                    .on_key_down(cx.listener(
                                        |s, event: &gpui::KeyDownEvent, w, cx| {
                                            if !s.saving
                                                && matches!(
                                                    event.keystroke.key.as_str(),
                                                    "left" | "right" | "up" | "down"
                                                )
                                            {
                                                s.clear();
                                                s.source = match s.source {
                                                    Source::Postman => Source::OpenApi,
                                                    Source::OpenApi => Source::Postman,
                                                };
                                                s.file_focus.focus(w, cx);
                                                cx.notify();
                                                cx.stop_propagation();
                                            }
                                        },
                                    ))
                                    .child("Source format")
                                    .child(self.formats(cx))
                                    .child(self.file_row(cx)),
                            )
                            .when_some(self.preview.as_ref(), |body, p| {
                                body.child(self.summary(p, w, cx))
                            }),
                    ),
            )
            .when_some(error, |d, e| {
                d.child(
                    div()
                        .debug_selector(|| "import-error".into())
                        .text_color(rgb(ERROR))
                        .child(e.to_owned()),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap(px(12.))
                    .pt(px(14.))
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .when(!self.saving, |row| {
                        row.child(
                            Button::new("cancel-import")
                                .h(px(36.))
                                .border_1()
                                .border_color(rgb(BORDER))
                                .label("Cancel")
                                .on_click(|_, w, cx| w.close_dialog(cx)),
                        )
                    })
                    .child(
                        Button::new("import")
                            .primary()
                            .h(px(36.))
                            .label(format!("{}   {}", label, keys::display(keys::SEND, cx)))
                            .disabled(!can_submit)
                            .on_click(cx.listener(|s, _, w, cx| s.submit(w, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{KeyUpEvent, Keystroke, VisualTestContext};
    use gpui_component::Root;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../packet-services/tests/fixtures")
            .join(name)
    }

    fn enter(cx: &mut VisualTestContext) {
        cx.simulate_keystrokes("enter");
        cx.simulate_event(KeyUpEvent {
            keystroke: Keystroke::parse("enter").unwrap(),
        });
        cx.run_until_parked();
    }

    #[track_caller]
    fn pick(cx: &mut VisualTestContext, path: Option<PathBuf>) {
        cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
        enter(cx);
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response(move |options| {
            assert!(options.files && !options.multiple && !options.directories);
            path.map(|file| vec![file])
        });
        cx.run_until_parked();
    }

    fn workspace<'a>(
        cx: &'a mut gpui::TestAppContext,
        path: &std::path::Path,
    ) -> (Entity<Shell>, &'a mut VisualTestContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            bind_keys(cx);
            crate::workspace::bind_keys(cx);
        });
        let mut page = None;
        let (store, library) = Store::open(path).unwrap();
        let (_, cx) = cx.add_window_view(|w, cx| {
            let shell = cx.new(|cx| {
                let mut s = Shell::empty(false, cx);
                s.store = Some(store);
                s.library = library;
                s.welcome.focus(w, cx);
                s
            });
            page = Some(shell.clone());
            Root::new(shell, w, cx)
        });
        (page.unwrap(), cx)
    }

    #[gpui::test]
    fn picker_previews_then_creates_one_collection(cx: &mut gpui::TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("db");
        let (page, cx) = workspace(cx, &db);
        cx.simulate_keystrokes(keys::IMPORT);
        pick(cx, None);
        pick(cx, Some(fixture("inventory.postman.json")));
        cx.simulate_keystrokes("escape");
        cx.update(|w, cx| {
            assert!(page.read(cx).welcome.is_focused(w));
            assert!(page.read(cx).library.entries.is_empty());
        });
        assert!(Store::open(&db).unwrap().1.entries.is_empty());
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-k"
        } else {
            "ctrl-k"
        });
        cx.simulate_input("import");
        cx.simulate_keystrokes("enter");
        pick(cx, Some(fixture("inventory.postman.json")));
        cx.simulate_keystrokes(keys::REVIEW);
        cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
        cx.simulate_keystrokes(keys::SEND);
        cx.run_until_parked();
        cx.update(|w, cx| {
            assert!(!w.has_active_dialog(cx));
            let s = page.read(cx);
            assert!(s.explorer.visible && s.explorer.focus.is_focused(w));
            assert_eq!(s.explorer.selected, Some(s.library.entries[0].id));
            assert_eq!(s.library.entries.len(), 6);
            assert!(s.drafts.is_empty() && s.client.get().is_none());
        });
        let before = Store::open(&db).unwrap().1;
        let request = before
            .entries
            .iter()
            .find(|e| e.request().is_some())
            .unwrap();
        cx.update(|w, cx| {
            page.update(cx, |s, cx| {
                s.open(request, w, cx);
                s.reveal(before.entries[0].id, w, cx);
            })
        });
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-l"
        } else {
            "ctrl-l"
        });
        cx.simulate_input("http://localhost/unsaved");
        cx.update(|w, cx| page.read(cx).explorer.focus.clone().focus(w, cx));
        cx.simulate_keystrokes("shift-f10 down down down enter");
        pick(cx, Some(fixture("inventory.postman.json")));
        cx.simulate_keystrokes(keys::SEND);
        cx.run_until_parked();
        cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
        assert_eq!(Store::open(&db).unwrap().1, before);
        cx.simulate_input("Second inventory");
        cx.simulate_keystrokes("tab tab");
        enter(cx);
        cx.run_until_parked();
        assert_eq!(Store::open(&db).unwrap().1.entries.len(), 12);
        cx.update(|_, cx| {
            let s = page.read(cx);
            let draft = &s.drafts[s.active];
            assert_eq!(draft.id, request.id);
            assert_eq!(
                draft.editor.read(cx).address(cx),
                "http://localhost/unsaved"
            );
            assert!(draft.dirty(cx) && s.client.get().is_none());
        });
    }

    #[gpui::test]
    fn failed_import_stays_open_and_preserves_the_workspace(cx: &mut gpui::TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("db");
        let (page, cx) = workspace(cx, &db);
        cx.simulate_keystrokes(keys::IMPORT);
        let broken = temp.path().join("invalid.json");
        std::fs::write(&broken, "{invalid").unwrap();
        pick(cx, Some(broken));
        #[cfg(debug_assertions)]
        assert!(cx.debug_bounds("import-error").is_some());
        cx.simulate_keystrokes(keys::SEND);
        pick(cx, Some(fixture("catalog.json")));
        #[cfg(debug_assertions)]
        assert!(cx.debug_bounds("import-error").is_none());
        let (mut other, mut library) = Store::open(&db).unwrap();
        library.upsert(Entry::new("Concurrent edit", None, Kind::Collection));
        other.save(&library).unwrap();
        cx.simulate_keystrokes(keys::SEND);
        cx.run_until_parked();
        cx.update(|w, cx| {
            assert!(w.has_active_dialog(cx));
            assert!(page.read(cx).library.entries.is_empty());
            assert!(page.read(cx).client.get().is_none());
        });
        assert_eq!(Store::open(&db).unwrap().1, library);
        #[cfg(debug_assertions)]
        assert!(cx.debug_bounds("import-error").is_some());
        cx.simulate_keystrokes("escape");
        cx.update(|w, cx| assert!(!w.has_active_dialog(cx)));
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn reset_preview_on_format_change_and_choose_server(cx: &mut gpui::TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("db");
        let (_page, cx) = workspace(cx, &db);
        cx.simulate_keystrokes(keys::IMPORT);
        pick(cx, Some(fixture("orders.yaml")));
        assert!(cx.debug_bounds("import-error").is_none());
        assert!(cx.debug_bounds("import-preview").is_some());
        cx.simulate_keystrokes("shift-tab left");
        assert!(cx.debug_bounds("import-preview").is_none());
        cx.simulate_keystrokes(keys::SEND);
        cx.run_until_parked();
        cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
        pick(cx, Some(fixture("orders.yaml")));
        cx.simulate_keystrokes("tab");
        enter(cx);
        cx.simulate_keystrokes("down down enter");
        cx.simulate_keystrokes(keys::SEND);
        cx.run_until_parked();
        let saved = Store::open(&db).unwrap().1;
        assert_eq!(saved.entries.len(), 5);
        for request in saved.entries.iter().filter_map(Entry::request) {
            assert!(
                request.url.starts_with("https://example.org/v1/"),
                "{}",
                request.url
            );
        }
    }
}
