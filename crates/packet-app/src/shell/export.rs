use super::import::count;
use super::*;
use gpui::{Focusable, Subscription, Task};
use gpui_component::{
    Disableable,
    button::{Button, ButtonVariants},
    input::{EditorState, InputEvent},
    menu::{DropdownMenu, PopupMenuItem},
};
use packet_services::{
    export::{self, Collection, Destination, Document, Target, Version},
    import::Source,
};
use std::{collections::HashSet, sync::Arc};

#[cfg(test)]
mod tests;

struct Export {
    shell: WeakEntity<Shell>,
    scope: FocusHandle,
    format_focus: FocusHandle,
    initial: FocusHandle,
    choices: Vec<(Id, String)>,
    root: Id,
    collection: Arc<Collection>,
    pending: Vec<Id>,
    excluded: HashSet<Id>,
    source: Source,
    version: Version,
    yaml: bool,
    active_only: bool,
    name: Entity<InputState>,
    rendering: Option<Task<()>>,
    document: Option<Arc<Document>>,
    preview: Option<Entity<EditorState>>,
    replacement: Option<Destination>,
    busy: bool,
    error: Option<&'static str>,
    _keys: Subscription,
}

impl Shell {
    fn export_snapshot(&self, root: Id, cx: &App) -> Option<(Arc<Collection>, Vec<Id>)> {
        let mut collection = Collection::new(&self.library, root).ok()?;
        let mut dirty = vec![];
        for draft in &self.drafts {
            if self
                .library
                .collection(draft.parent)
                .is_some_and(|e| e.id == root)
            {
                collection.select_payload(draft.id, draft.editor.read(cx).payload_id());
                if draft.dirty(cx) {
                    dirty.push(draft.id);
                }
            }
        }
        Some((Arc::new(collection), dirty))
    }

    pub(super) fn export_collection(&self, w: &mut Window, cx: &mut Context<Self>) {
        if self.demo
            || self.phase != Phase::Ready
            || self.prompting
            || self.run.is_some()
            || self.history.is_some()
            || w.has_active_dialog(cx)
        {
            return;
        }
        let choices = self
            .library
            .entries
            .iter()
            .filter(|e| e.kind == Kind::Collection)
            .map(|e| (e.id, e.name.clone()))
            .collect::<Vec<_>>();
        let Some(root) = self
            .library
            .collection(self.explorer.selected)
            .or_else(|| {
                self.library
                    .collection(self.drafts.get(self.active).and_then(|d| d.parent))
            })
            .map(|e| e.id)
            .or_else(|| choices.first().map(|c| c.0))
        else {
            return;
        };
        let Some((collection, pending)) = self.export_snapshot(root, cx) else {
            return;
        };
        let shell = cx.weak_entity();
        let view = cx.new(|cx: &mut Context<Export>| {
            let name = cx.new(|cx| InputState::new(w, cx));
            cx.subscribe(&name, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
            let weak = cx.weak_entity();
            let keys = cx.intercept_keystrokes(move |event, w, cx| {
                let Some(view) = weak.upgrade() else { return };
                if !view.read(cx).scope.contains_focused(w, cx) {
                    return;
                }
                let key = &event.keystroke;
                if key.key == "enter" && key.modifiers.secondary(cx) {
                    cx.stop_propagation();
                    if !key.modifiers.shift && !key.modifiers.alt {
                        view.update(cx, |s, cx| s.save_as(w, cx));
                    }
                } else if key.key == "escape"
                    && (view.read(cx).preview.is_some() || view.read(cx).replacement.is_some())
                {
                    cx.stop_propagation();
                    view.update(cx, |s, cx| s.back(w, cx));
                }
            });
            Export {
                shell,
                scope: cx.focus_handle(),
                format_focus: cx.focus_handle(),
                initial: cx.focus_handle(),
                choices,
                root,
                collection,
                pending,
                excluded: HashSet::new(),
                source: Source::OpenApi,
                version: Version::V31,
                yaml: true,
                active_only: false,
                name,
                rendering: None,
                document: None,
                preview: None,
                replacement: None,
                busy: false,
                error: None,
                _keys: keys,
            }
        });
        let form = view.clone();
        w.open_dialog(cx, move |dialog, w, cx| {
            let s = view.read(cx);
            let title = if s.replacement.is_some() {
                "Replace file?"
            } else if s.preview.is_some() {
                "Preview file"
            } else {
                "Export collection"
            };
            dialog
                .title(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.))
                        .child(icon('\u{f09b}'))
                        .child(title),
                )
                .centered()
                .rounded(px(12.))
                .w(px(704.).min(w.viewport_size().width - px(32.)))
                .keyboard(!s.busy)
                .close_button(!s.busy)
                .overlay_closable(!s.busy)
                .child(view.clone())
        });
        // The dialog owns the view after opening.
        form.update(cx, |s, cx| s.start(w, cx));
    }
}

impl Export {
    fn collection_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let choices = self.choices.clone();
        let current = self.root;
        let view = cx.weak_entity();
        Button::new("collection")
            .flex_1()
            .min_w_0()
            .h(px(36.))
            .dropdown_caret(true)
            .child(icon('\u{e2c8}'))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .child(self.collection.name.clone()),
            )
            .child(
                div()
                    .border_l_1()
                    .border_color(rgb(BORDER))
                    .pl(px(9.))
                    .text_color(rgb(MUTED))
                    .child(format!(
                        "{} · {}",
                        count(self.collection.folders, "folder"),
                        count(self.collection.requests().count(), "request")
                    )),
            )
            .dropdown_menu(move |mut menu, _, _| {
                for (id, label) in &choices {
                    let id = *id;
                    let view = view.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label.clone())
                            .checked(current == id)
                            .on_click(move |_, w, cx| {
                                let _ = view.update(cx, |s, cx| s.switch(id, w, cx));
                            }),
                    );
                }
                menu.scrollable(true)
            })
    }

    fn request_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        let included = self.collection.requests().count() - self.excluded.len();
        let collection = self.collection.clone();
        let document = self.document.clone();
        let excluded = self.excluded.clone();
        Button::new("requests")
            .h(px(36.))
            .dropdown_caret(true)
            .label(format!("Requests ({included})"))
            .dropdown_menu(move |mut menu, _, _| {
                for (id, mut label) in collection.request_labels() {
                    if document.as_ref().is_some_and(|d| d.conflicts.contains(&id)) {
                        label.insert_str(0, "Conflict · ");
                    }
                    let view = view.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(!excluded.contains(&id))
                            .on_click(move |_, w, cx| {
                                let _ = view.update(cx, |s, cx| {
                                    if s.busy {
                                        return;
                                    }
                                    if !s.excluded.remove(&id) {
                                        s.excluded.insert(id);
                                    }
                                    s.refresh(w, cx);
                                });
                            }),
                    );
                }
                menu.scrollable(true)
            })
    }

    fn source(&mut self, source: Source, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.source = source;
        self.format_focus.focus(w, cx);
        self.set_name(&self.name.read(cx).value(), w, cx);
        self.refresh(w, cx);
    }

    fn formats(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .gap(px(12.))
            .on_key_down(cx.listener(|s, event: &gpui::KeyDownEvent, w, cx| {
                if matches!(
                    event.keystroke.key.as_str(),
                    "left" | "right" | "up" | "down"
                ) {
                    let source = match s.source {
                        Source::Postman => Source::OpenApi,
                        Source::OpenApi => Source::Postman,
                    };
                    s.source(source, w, cx);
                    cx.stop_propagation();
                }
            }))
            .children([Source::Postman, Source::OpenApi].map(|source| {
                let active = self.source == source;
                import::format_card(source, active)
                    .when(active, |b| b.track_focus(&self.format_focus))
                    .on_click(cx.listener(move |s, _, w, cx| s.source(source, w, cx)))
            }))
    }

    fn toggle(&mut self, second: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        match self.source {
            Source::Postman => self.active_only = second,
            Source::OpenApi => self.yaml = !second,
        }
        self.set_name(&self.name.read(cx).value(), w, cx);
        self.refresh(w, cx);
    }

    fn options(&self, cx: &Context<Self>) -> Div {
        let view = cx.weak_entity();
        let version = self.version;
        let postman = self.source == Source::Postman;
        let labels = if postman {
            ["One request per payload", "Active payload only"]
        } else {
            ["YAML", "JSON"]
        };
        let second = if postman {
            self.active_only
        } else {
            !self.yaml
        };
        div()
            .flex()
            .gap(px(12.))
            .when(!postman, |row| {
                row.child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child("OpenAPI version")
                        .child(
                            Button::new("version")
                                .dropdown_caret(true)
                                .label(version.label())
                                .dropdown_menu(move |mut menu, _, _| {
                                    for choice in [Version::V31, Version::V30] {
                                        let view = view.clone();
                                        menu = menu.item(
                                            PopupMenuItem::new(choice.label())
                                                .checked(choice == version)
                                                .on_click(move |_, w, cx| {
                                                    let _ = view.update(cx, |s, cx| {
                                                        if !s.busy {
                                                            s.version = choice;
                                                            s.refresh(w, cx);
                                                        }
                                                    });
                                                }),
                                        );
                                    }
                                    menu
                                }),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(if postman {
                        "Payload tabs"
                    } else {
                        "File format"
                    })
                    .child(
                        div()
                            .flex()
                            .gap(px(4.))
                            .bg(rgb(CANVAS))
                            .p(px(3.))
                            .rounded(px(6.))
                            .on_key_down(cx.listener(
                                move |s, event: &gpui::KeyDownEvent, w, cx| {
                                    if matches!(event.keystroke.key.as_str(), "left" | "right") {
                                        s.toggle(!second, w, cx);
                                        cx.stop_propagation();
                                    }
                                },
                            ))
                            .children(labels.into_iter().enumerate().map(|(i, label)| {
                                let selected = (i == 1) == second;
                                Button::new(label)
                                    .ghost()
                                    .flex_1()
                                    .label(label)
                                    .when(selected, |b| {
                                        b.bg(rgb(PAPER))
                                            .text_color(rgb(ACTIVE))
                                            .border_1()
                                            .border_color(rgb(BORDER))
                                    })
                                    .on_click(
                                        cx.listener(move |s, _, w, cx| s.toggle(i == 1, w, cx)),
                                    )
                            })),
                    ),
            )
    }

    fn details(&self) -> Div {
        let area = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .text_size(px(13.))
            .rounded(px(6.))
            .bg(rgb(CANVAS))
            .p(px(12.));
        let Some(doc) = &self.document else {
            return if self.rendering.is_some() {
                area.child("Preparing preview…")
            } else {
                area
            };
        };
        if !doc.conflicts.is_empty() {
            return area.text_color(rgb(ERROR)).child("Conflicting paths or methods. Open Requests and uncheck conflicting entries, or choose Postman.");
        }
        let summary = if self.source == Source::Postman {
            format!(
                "{} · {}",
                count(doc.requests, "request"),
                if self.active_only {
                    "Only the active payload is included."
                } else {
                    "Each payload becomes a separate request."
                }
            )
        } else {
            format!(
                "{} · {}",
                count(doc.requests, "operation"),
                count(doc.examples, "named payload example")
            )
        };
        area.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_color(rgb(SUCCESS))
                .child(icon('\u{f0be}'))
                .child(summary),
        )
        .child("Stored credentials, cookies, environment values and history are excluded.")
        .child("Packet settings and target checks are not portable.")
        .children(
            doc.warnings
                .iter()
                .map(|warning| div().text_color(rgb(0x884400)).child(*warning)),
        )
    }

    fn form(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child("Collection")
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(self.collection_menu(cx))
                    .child(self.request_menu(cx)),
            )
            .child("Export as")
            .child(self.formats(cx))
            .child(self.options(cx))
            .child("File name")
            .child(
                Input::new(&self.name)
                    .aria_label("File name")
                    .disabled(self.busy),
            )
            .child(self.details())
    }
}

impl Render for Export {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = div()
            .flex()
            .flex_col()
            .track_focus(&self.scope)
            .text_size(px(13.5))
            .gap(px(14.));
        let mut footer = div()
            .flex()
            .items_center()
            .justify_end()
            .border_t_1()
            .border_color(rgb(BORDER))
            .pt(px(14.))
            .gap(px(10.));
        let mut error = self.error;
        if let Some(dest) = &self.replacement {
            panel = panel.child(format!(
                "Replace {}? The existing file will be lost.",
                dest.path.display()
            ));
            footer = footer
                .child(
                    Button::new("keep-file")
                        .label("Cancel")
                        .track_focus(&self.initial)
                        .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
                )
                .child(
                    Button::new("replace-file")
                        .danger()
                        .label("Replace")
                        .on_click(cx.listener(|s, _, w, cx| {
                            if let Some(dest) = s.replacement.take() {
                                s.write(dest, true, w, cx);
                            }
                        })),
                );
        } else if !self.pending.is_empty() {
            panel = panel.child(format!(
                "{} has unsaved edits in {}. Save these changes before including them?",
                self.collection.name,
                count(self.pending.len(), "request")
            ));
            footer = footer
                .child(
                    Button::new("cancel")
                        .label("Cancel")
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .child(
                    Button::new("saved-only")
                        .track_focus(&self.initial)
                        .label("Use saved versions")
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.pending.clear();
                            s.start(w, cx);
                        })),
                )
                .child(
                    Button::new("save-edits")
                        .primary()
                        .label("Save changes")
                        .on_click(cx.listener(|s, _, w, cx| s.save_edits(w, cx))),
                );
        } else {
            let usable = self.ready().is_some();
            let filename = export::filename(&self.name.read(cx).value(), self.target());
            error = error.or(filename.as_ref().err().copied());
            if let Some(editor) = &self.preview {
                panel = panel
                    .child(
                        div()
                            .debug_selector(|| "file-preview".into())
                            .flex()
                            .h((w.viewport_size().height - px(370.))
                                .min(px(480.))
                                .max(px(120.)))
                            .border_1()
                            .border_color(rgb(BORDER))
                            .child(crate::workspace::code(editor, "Export preview", true)),
                    )
                    .child(
                        div()
                            .id("export-notes")
                            .max_h(px(150.))
                            .overflow_y_scroll()
                            .child(self.details()),
                    );
                footer = footer.child(
                    Button::new("back")
                        .ghost()
                        .label("Back")
                        .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
                );
            } else {
                panel = panel.child(
                    div()
                        .id("export-content")
                        .max_h(w.viewport_size().height - px(214.))
                        .overflow_y_scroll()
                        .child(self.form(cx)),
                );
                footer = footer.child(
                    Button::new("preview")
                        .ghost()
                        .disabled(!usable)
                        .child(icon('\u{e86f}'))
                        .label("Preview file")
                        .on_click(cx.listener(|s, _, w, cx| s.show_preview(w, cx))),
                );
            }
            footer = footer
                .child(div().flex_1())
                .child(
                    Button::new("cancel")
                        .label("Cancel")
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .child(
                    Button::new("export")
                        .primary()
                        .disabled(!usable || filename.is_err())
                        .label(format!("Export…   {}", keys::display(keys::SEND, cx)))
                        .on_click(cx.listener(|s, _, w, cx| s.save_as(w, cx))),
                );
        }
        panel
            .when_some(error, |p, e| p.child(div().text_color(rgb(ERROR)).child(e)))
            .when_else(self.busy, |p| p.child("Saving…"), |p| p.child(footer))
    }
}

impl Export {
    fn target(&self) -> Target {
        match self.source {
            Source::Postman => Target::Postman {
                active_only: self.active_only,
            },
            Source::OpenApi => Target::OpenApi {
                version: self.version,
                yaml: self.yaml,
            },
        }
    }

    fn start(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.excluded.clear();
        self.set_name(&export::suggested_stem(&self.collection.name), w, cx);
        self.refresh(w, cx);
        if self.pending.is_empty() {
            self.format_focus.focus(w, cx);
        } else {
            self.initial.focus(w, cx);
        }
    }

    fn set_name(&self, stem: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Ok(filename) = export::filename(stem, self.target()) {
            self.name
                .update(cx, |name, cx| name.set_value(filename, w, cx));
        }
    }

    fn refresh(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.document = None;
        self.rendering = None;
        self.preview = None;
        cx.notify();
        if !self.pending.is_empty() {
            return;
        }
        let target = self.target();
        let excluded = self.excluded.clone();
        let collection = self.collection.clone();
        let render = cx.background_spawn(async move { collection.render(target, &excluded) });
        self.rendering = Some(cx.spawn_in(w, async move |view, cx| {
            let result = render.await;
            let _ = view.update(cx, |s, cx| {
                s.rendering = None;
                match result {
                    Ok(doc) => s.document = Some(Arc::new(doc)),
                    Err(error) => s.error = Some(error),
                }
                cx.notify();
            });
        }));
    }

    fn switch(&mut self, root: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.root == root {
            return;
        }
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        if let Some((collection, pending)) = shell.read(cx).export_snapshot(root, cx) {
            self.root = root;
            self.collection = collection;
            self.pending = pending;
            self.start(w, cx);
        }
    }

    fn save_edits(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let view = cx.weak_entity();
        shell.update(cx, |shell, cx| {
            let mut next = shell.library.clone();
            let mut revisions = vec![];
            for draft in &shell.drafts {
                if self.pending.contains(&draft.id) {
                    let editor = draft.editor.read(cx);
                    revisions.push((draft.id, editor.revision));
                    next.upsert(Entry {
                        id: draft.id,
                        name: draft.name.to_string(),
                        parent: draft.parent,
                        kind: Kind::Request(editor.snapshot(cx).into()),
                    });
                }
            }
            shell.write(next, w, cx, move |shell, result, w, cx| {
                if result.is_ok() {
                    for (id, revision) in revisions {
                        if let Some(d) = shell.drafts.iter_mut().find(|d| d.id == id) {
                            d.saved = Some(revision);
                        }
                    }
                }
                let _ = view.update(cx, |s, cx| {
                    s.busy = false;
                    if let Err(error) = result {
                        s.error = Some(error);
                        s.initial.focus(w, cx);
                    } else if let Some((collection, pending)) = shell.export_snapshot(s.root, cx) {
                        s.collection = collection;
                        s.pending = pending;
                        s.start(w, cx);
                    }
                    cx.notify();
                });
            });
        });
    }

    fn show_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.ready() else { return };
        let yaml = matches!(self.target(), Target::OpenApi { yaml: true, .. });
        let editor = cx.new(|cx| {
            EditorState::new(w, cx)
                .language(if yaml { "plaintext" } else { "json" })
                .searchable(true)
                .replaceable(false)
                .soft_wrap(true)
                .default_value(doc.text.to_string())
        });
        editor.focus_handle(cx).focus(w, cx);
        self.preview = Some(editor);
        cx.notify();
    }

    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.replacement.take().is_none() {
            self.preview = None;
        }
        self.restore_focus(w, cx);
        cx.notify();
    }

    fn restore_focus(&self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(preview) = &self.preview {
            preview.focus_handle(cx).focus(w, cx);
        } else {
            self.format_focus.focus(w, cx);
        }
    }

    fn ready(&self) -> Option<&Arc<Document>> {
        self.document
            .as_ref()
            .filter(|doc| !self.busy && !doc.text.is_empty() && doc.conflicts.is_empty())
    }

    fn save_as(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ready().is_none() || self.replacement.is_some() {
            return;
        }
        let target = self.target();
        let Ok(name) = export::filename(&self.name.read(cx).value(), target) else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let picker = cx.prompt_for_new_path(&export::default_directory(), Some(&name));
        cx.spawn_in(w, async move |view, cx| {
            let result = match picker.await {
                Ok(Ok(Some(path))) => cx
                    .background_spawn(async move { Destination::inspect(path, target) })
                    .await
                    .map(Some),
                Ok(Ok(None)) => Ok(None),
                _ => Err("Could not open Save As. Check your desktop file picker."),
            };
            let _ = view.update_in(cx, |s, w, cx| {
                s.busy = false;
                match result {
                    Ok(Some(dest)) if dest.needs_confirmation() => {
                        s.replacement = Some(dest);
                        s.initial.focus(w, cx);
                    }
                    Ok(Some(dest)) => s.write(dest, false, w, cx),
                    Ok(None) => s.restore_focus(w, cx),
                    Err(error) => {
                        s.error = Some(error);
                        s.restore_focus(w, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn write(
        &mut self,
        dest: Destination,
        confirmed: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self.ready().cloned() else {
            return;
        };
        self.busy = true;
        cx.notify();
        let save = cx.background_spawn(async move { dest.save(&document, confirmed) });
        cx.spawn_in(w, async move |view, cx| {
            let result = save.await;
            let _ = view.update_in(cx, |s, w, cx| {
                s.busy = false;
                match result {
                    Ok(path) => {
                        w.close_dialog(cx);
                        let _ = s.shell.update(cx, |shell, cx| {
                            shell.exported = Some(path);
                            cx.notify();
                        });
                    }
                    Err(error) => {
                        s.error = Some(error);
                        s.restore_focus(w, cx);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}
