use super::*;
use gpui_component::{
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Item {
    Request,
    Collection,
    Folder,
}

impl Item {
    const TYPES: [Self; 3] = [Self::Request, Self::Collection, Self::Folder];

    fn label(self) -> &'static str {
        match self {
            Self::Request => "Request",
            Self::Collection => "Collection",
            Self::Folder => "Folder",
        }
    }
}

struct Form {
    shell: WeakEntity<Shell>,
    item: Item,
    rename: Option<Entry>,
    name: Entity<InputState>,
    url: Entity<InputState>,
    method: Method,
    parent: Option<Id>,
    locations: Vec<(Id, String)>,
    error: Option<&'static str>,
    saving: bool,
}

impl Shell {
    pub(super) fn form(
        &self,
        item: Item,
        rename: Option<Entry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.demo || self.phase != Phase::Ready || window.has_active_dialog(cx) {
            return;
        }
        let selected = self.explorer.selected.and_then(|id| self.library.get(id));
        let parent = selected.and_then(|entry| {
            if entry.request().is_some() {
                entry.parent
            } else {
                Some(entry.id)
            }
        });
        let mut locations = Vec::new();
        for entry in self
            .library
            .entries
            .iter()
            .filter(|entry| entry.request().is_none())
        {
            let mut parts = vec![entry.name.as_str()];
            let mut current = entry;
            while let Some(parent) = current.parent.and_then(|id| self.library.get(id)) {
                parts.push(&parent.name);
                current = parent;
            }
            parts.reverse();
            locations.push((entry.id, parts.join("  /  ")));
        }
        let title = if rename.is_some() {
            "Rename"
        } else {
            "Create new"
        };
        let initial = rename
            .as_ref()
            .map(|entry| entry.name.clone())
            .unwrap_or_default();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(initial));
        let url = cx.new(|cx| InputState::new(window, cx).placeholder("http://localhost:8080/"));
        let shell = cx.weak_entity();
        let form = cx.new(|_| Form {
            shell,
            item,
            rename,
            name: name.clone(),
            url,
            method: Method::Post,
            parent: parent.or_else(|| {
                (item == Item::Folder)
                    .then(|| locations.first().map(|p| p.0))
                    .flatten()
            }),
            locations,
            error: None,
            saving: false,
        });
        window.open_dialog(cx, move |dialog, _, cx| {
            let active = !form.read(cx).saving;
            dialog
                .title(title)
                .w(px(530.))
                .keyboard(active)
                .close_button(active)
                .overlay_closable(active)
                .child(form.clone())
        });
        name.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
    }
}

impl Form {
    fn choose(&mut self, item: Item, cx: &mut Context<Self>) {
        self.error = None;
        self.item = item;
        if item == Item::Folder && self.parent.is_none() {
            self.parent = self.locations.first().map(|p| p.0);
        }
        cx.notify();
    }

    fn entry(&self, shell: &Shell, cx: &App) -> Result<Entry, &'static str> {
        let name = self.name.read(cx).value();
        let name = name.trim();
        if name.is_empty() {
            return Err("Enter a name.");
        }
        let entry = if let Some(old) = &self.rename {
            Entry {
                name: name.into(),
                ..old.clone()
            }
        } else {
            match self.item {
                Item::Request => Entry::new(
                    name,
                    self.parent,
                    Kind::Request(
                        Request::new(self.method, self.url.read(cx).value().to_string()).into(),
                    ),
                ),
                Item::Collection => Entry::new(name, None, Kind::Collection),
                Item::Folder if self.parent.is_none() => return Err("Create a collection first."),
                Item::Folder => Entry::new(name, self.parent, Kind::Folder),
            }
        };
        if shell
            .library
            .entries
            .iter()
            .any(|e| e.id != entry.id && e.parent == entry.parent && e.name == name)
            || shell
                .drafts
                .iter()
                .any(|d| d.id != entry.id && d.parent == entry.parent && d.name == name)
        {
            return Err("This location already has an item with that name.");
        }
        Ok(entry)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        if self.saving {
            return;
        }
        let entry = match self.entry(shell.read(cx), cx) {
            Ok(entry) => entry,
            Err(error) => {
                self.error = Some(error);
                self.name.update(cx, |field, cx| field.focus(window, cx));
                cx.notify();
                return;
            }
        };
        let opening = entry.request().is_some() && self.rename.is_none();
        if opening && entry.parent.is_none() {
            window.close_dialog(cx);
            shell.update(cx, |shell, cx| shell.open(&entry, window, cx));
            return;
        }
        self.saving = true;
        self.error = None;
        cx.notify();
        let form = cx.weak_entity();
        shell.update(cx, |shell, cx| {
            let mut next = shell.library.clone();
            next.upsert(entry.clone());
            if opening {
                next.tabs = shell
                    .drafts
                    .iter()
                    .filter(|d| d.saved.is_some())
                    .map(|d| d.id)
                    .collect();
                next.tabs.push(entry.id);
                next.active = Some(entry.id);
                next.remember(entry.id);
            }
            shell.write(next, window, cx, move |shell, result, window, cx| {
                if let Err(error) = result {
                    let _ = form.update(cx, |form, cx| {
                        form.error = Some(error);
                        form.saving = false;
                        cx.notify();
                    });
                    return;
                }
                window.close_dialog(cx);
                shell.reveal(entry.id, window, cx);
                if opening {
                    shell.open(&entry, window, cx);
                } else if let Some(draft) = shell.drafts.iter_mut().find(|d| d.id == entry.id) {
                    draft.editor.update(cx, |editor, _| {
                        if let Some((_, name)) = &mut editor.history {
                            name.clone_from(&entry.name);
                        }
                    });
                    draft.name = entry.name.into();
                }
            });
        });
    }

    fn destination(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let mut choices = Vec::new();
        if self.item == Item::Request {
            choices.push((None, "Local draft".to_string()));
        }
        choices.extend(
            self.locations
                .iter()
                .map(|(id, label)| (Some(*id), label.clone())),
        );
        let parent = self.parent;
        let label = choices
            .iter()
            .find(|p| p.0 == parent)
            .map(|p| p.1.clone())
            .unwrap_or_default();
        let form = cx.weak_entity();
        Button::new("location")
            .label(label)
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (id, label) in &choices {
                    let id = *id;
                    let form = form.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label.clone())
                            .checked(parent == id)
                            .on_click(move |_, _, cx| {
                                let _ = form.update(cx, |form, cx| {
                                    form.parent = id;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            })
    }

    fn method_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let form = cx.weak_entity();
        let current = self.method;
        Button::new("new-method")
            .label(current.label())
            .dropdown_caret(true)
            .text_color(rgb(method_color(current)))
            .dropdown_menu(move |mut menu, _, _| {
                for method in Method::ALL {
                    let form = form.clone();
                    menu = menu.item(
                        PopupMenuItem::new(method.label())
                            .checked(method == current)
                            .on_click(move |_, _, cx| {
                                let _ = form.update(cx, |form, cx| {
                                    form.method = method;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            })
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let create = self.rename.is_none();
        let label = format!("{} name", self.item.label());
        let submit = if create {
            format!("Create {}", self.item.label().to_lowercase())
        } else {
            "Rename".into()
        };
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .capture_action(cx.listener(|form, _: &Enter, window, cx| {
                cx.stop_propagation();
                form.submit(window, cx);
            }))
            .when(create, |form| {
                form.child(
                    div()
                        .flex()
                        .mb(px(8.))
                        .gap(px(4.))
                        .bg(rgb(CANVAS))
                        .p(px(4.))
                        .rounded(px(6.))
                        .on_key_down(cx.listener(|form, event: &gpui::KeyDownEvent, _, cx| {
                            let delta = match event.keystroke.key.as_str() {
                                "left" => 2,
                                "right" => 1,
                                _ => return,
                            };
                            form.choose(Item::TYPES[(form.item as usize + delta) % 3], cx);
                            cx.stop_propagation();
                        }))
                        .children(Item::TYPES.into_iter().map(|item| {
                            button(item.label())
                                .flex_1()
                                .child(item.label())
                                .when(item == self.item, |b| {
                                    b.bg(rgb(PAPER))
                                        .text_color(rgb(ACTIVE))
                                        .font_weight(FontWeight::SEMIBOLD)
                                })
                                .on_click(cx.listener(move |form, _, _, cx| form.choose(item, cx)))
                        })),
                )
            })
            .child(label.clone())
            .child(Input::new(&self.name).aria_label(label))
            .when_some(self.error, |form, error| {
                form.child(div().text_color(rgb(ERROR)).child(error))
            })
            .when(create && self.item != Item::Collection, |form| {
                if self.item == Item::Folder && self.locations.is_empty() {
                    form.child(
                        button("need-parent")
                            .child("Create a collection first")
                            .on_click(
                                cx.listener(|form, _, _, cx| form.choose(Item::Collection, cx)),
                            ),
                    )
                } else {
                    form.child("Save in").child(self.destination(cx))
                }
            })
            .when(create && self.item == Item::Request, |form| {
                form.child("Endpoint").child(
                    div().flex().gap(px(8.)).child(self.method_menu(cx)).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.url).aria_label("URL")),
                    ),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap(px(12.))
                    .mt(px(8.))
                    .when(!self.saving, |row| {
                        row.child(
                            button("cancel")
                                .child("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                    })
                    .child(
                        primary("create")
                            .child(if self.saving {
                                "Saving…".into()
                            } else {
                                submit
                            })
                            .on_click(cx.listener(|form, _, window, cx| form.submit(window, cx))),
                    ),
            )
    }
}
