use super::*;
use gpui_component::input::Escape;
use packet_core::{Auth, Field, Fields, Scheme, Target, sensitive};
use packet_services::credentials::Vault;

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub(super) enum Page {
    Params,
    Headers,
    Auth,
    Captures,
    #[default]
    Body,
}

#[derive(Clone, PartialEq, Debug, Action)]
#[action(no_json)]
pub(super) struct Section(pub Page);

pub(super) fn bind_keys(cx: &mut App) {
    cx.bind_keys(
        [
            ("alt-q", Page::Params),
            ("alt-r", Page::Headers),
            ("alt-a", Page::Auth),
            ("alt-d", Page::Body),
            ("alt-t", Page::Captures),
        ]
        .map(|(key, page)| KeyBinding::new(key, Section(page), Some("Workspace"))),
    );
}

pub(super) struct Table {
    pub page: Page,
    add_param: gpui::FocusHandle,
    add_header: gpui::FocusHandle,
    params: Vec<Row>,
    headers: Vec<Row>,
    scroll: ScrollHandle,
    original: Option<(gpui::EntityId, String)>,
}

struct Row {
    key: Entity<InputState>,
    value: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone, Copy)]
enum Change {
    Toggle,
    Duplicate,
    Up,
    Down,
    Remove,
}

impl Table {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            page: Page::Body,
            add_param: cx.focus_handle(),
            add_header: cx.focus_handle(),
            params: vec![],
            headers: vec![],
            scroll: ScrollHandle::new(),
            original: None,
        }
    }

    fn add_button(&self, page: Page) -> &gpui::FocusHandle {
        if page == Page::Params {
            &self.add_param
        } else {
            &self.add_header
        }
    }

    pub(super) fn focus(&self, cx: &App) -> gpui::FocusHandle {
        self.rows(self.page)
            .first()
            .map(|row| row.key.focus_handle(cx))
            .unwrap_or_else(|| self.add_button(self.page).clone())
    }

    pub fn reset(&mut self, fields: &Fields, window: &mut Window, cx: &mut Context<Workspace>) {
        if self.page == Page::Body {
            self.params.clear();
            self.headers.clear();
            return;
        }
        for (page, data) in [
            (Page::Params, &fields.params),
            (Page::Headers, &fields.headers),
        ] {
            let rows = data
                .iter()
                .enumerate()
                .map(|(index, field)| {
                    let key = cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder("Key")
                            .default_value(field.name.clone())
                    });
                    let value = cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder("Value")
                            .default_value(field.value.clone())
                            .masked(sensitive(&field.name))
                    });
                    let subscriptions = [&key, &value]
                        .into_iter()
                        .enumerate()
                        .map(|(column, input)| {
                            cx.subscribe_in(
                                input,
                                window,
                                move |view, input, event: &InputEvent, window, cx| match event {
                                    InputEvent::Focus => {
                                        view.table.page = page;
                                        cx.notify();
                                    }
                                    InputEvent::Change => {
                                        let text = input.read(cx).value().to_string();
                                        if view
                                            .table
                                            .original
                                            .as_ref()
                                            .is_none_or(|(id, _)| *id != input.entity_id())
                                        {
                                            let Some(row) = view.rows_mut(page).get(index) else {
                                                return;
                                            };
                                            let old =
                                                if column == 0 { &row.name } else { &row.value };
                                            view.table.original =
                                                Some((input.entity_id(), old.clone()));
                                        }
                                        let Some(row) = view.rows_mut(page).get_mut(index) else {
                                            return;
                                        };
                                        if column == 0 {
                                            row.name = text;
                                            let mask = sensitive(&row.name);
                                            view.table.rows(page)[index]
                                                .value
                                                .update(cx, |v, cx| v.set_masked(mask, window, cx));
                                        } else {
                                            row.value = text;
                                            row.equals = true;
                                        }
                                        view.sync_fields(page, window, cx);
                                    }
                                    InputEvent::Blur => {
                                        if view
                                            .table
                                            .original
                                            .as_ref()
                                            .is_some_and(|(id, _)| *id == input.entity_id())
                                        {
                                            view.table.original = None;
                                        }
                                    }
                                    InputEvent::PressEnter {
                                        secondary: false, ..
                                    } => {
                                        let rows = view.table.rows(page);
                                        if column == 0 {
                                            rows[index].value.focus_handle(cx).focus(window, cx);
                                        } else if index + 1 == rows.len() {
                                            view.add_row(page, window, cx);
                                        } else {
                                            rows[index + 1].key.focus_handle(cx).focus(window, cx);
                                        }
                                    }
                                    _ => {}
                                },
                            )
                        })
                        .collect();
                    Row {
                        key,
                        value,
                        _subscriptions: subscriptions,
                    }
                })
                .collect();
            if page == Page::Params {
                self.params = rows;
            } else {
                self.headers = rows;
            }
        }
    }

    fn rows(&self, page: Page) -> &[Row] {
        if page == Page::Params {
            &self.params
        } else {
            &self.headers
        }
    }
}

impl Workspace {
    fn rows_mut(&mut self, page: Page) -> &mut Vec<Field> {
        if page == Page::Params {
            &mut self.fields.params
        } else {
            &mut self.fields.headers
        }
    }

    fn sync_fields(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if page == Page::Params {
            self.url.update(cx, |input, cx| {
                input.set_value(self.fields.display_url(&input.value()), window, cx);
            });
        }
        for case in &mut self.payloads {
            case.changed();
        }
        self.edited(cx);
    }

    pub(super) fn section(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.expanded = false;
        self.rename = None;
        self.table.page = page;
        if page == Page::Auth {
            self.open_jwt(window, cx);
            self.check_references(cx);
            self.auth_panel.focus.focus(window, cx);
            cx.notify();
            return;
        }
        if let Some(panel) = &mut self.jwt {
            panel.clear_preview();
        }
        self.check_references(cx);
        if page == Page::Captures {
            self.capture.field.focus_handle(cx).focus(window, cx);
            cx.notify();
            return;
        }
        if page == Page::Body {
            self.select(self.active, window, cx);
            return;
        }
        self.table.reset(&self.fields, window, cx);
        self.table
            .scroll
            .scroll_to_item(usize::from(page == Page::Headers));
        self.table.focus(cx).focus(window, cx);
        cx.notify();
    }

    fn add_row(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.rows_mut(page).push(Field::new("", ""));
        self.table.page = page;
        self.table.reset(&self.fields, window, cx);
        self.table
            .rows(page)
            .last()
            .unwrap()
            .key
            .focus_handle(cx)
            .focus(window, cx);
        self.edited(cx);
    }

    fn change_row(
        &mut self,
        page: Page,
        i: usize,
        change: Change,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.rows_mut(page);
        if i >= rows.len() {
            return;
        }
        match change {
            Change::Toggle => rows[i].enabled = !rows[i].enabled,
            Change::Duplicate => rows.insert(i + 1, rows[i].clone()),
            Change::Up if i > 0 => rows.swap(i, i - 1),
            Change::Down if i + 1 < rows.len() => rows.swap(i, i + 1),
            Change::Remove => {
                rows.remove(i);
            }
            _ => return,
        }
        self.table.reset(&self.fields, window, cx);
        self.sync_fields(page, window, cx);
    }

    pub(super) fn effective_auth(&self) -> &Auth {
        if self.fields.auth.scheme == Scheme::Inherit {
            &self.inherited
        } else {
            &self.fields.auth
        }
    }

    fn generated(&self, cx: &App) -> Vec<(String, String)> {
        let case = &self.payloads[self.active];
        let mut values = vec![];
        if (case.body.read(cx).text().len() > 0 || case.format == Format::Multipart)
            && !self
                .fields
                .headers
                .iter()
                .any(|h| h.enabled && h.name.eq_ignore_ascii_case("content-type"))
        {
            values.push(("Content-Type".into(), case.format.content_type().into()));
        }
        if let Some(name) = self.effective_auth().header() {
            let value = if self.effective_auth().scheme == Scheme::Jwt {
                "Bearer ••••••••"
            } else {
                "••••••••"
            };
            values.push((name.to_owned(), value.into()));
        }
        if self.preferences.network.send_cookies
            && !self.fields.omit_cookies
            && let Ok(url) = self.destination(cx)
            && let Ok(jars) = self.jars.lock()
            && !jars
                .header(self.environment.as_ref().map(|e| e.id), &url)
                .is_empty()
        {
            values.push(("Cookie".into(), "••••••••".into()));
        }
        values
    }

    pub(super) fn target(&self) -> Target<'_> {
        Target {
            environment: self.environment.as_ref(),
            credentials: &Vault,
        }
    }

    pub fn destination(&self, cx: &App) -> packet_core::Check<url::Url> {
        self.target().destination(&self.url.read(cx).value())
    }

    pub(super) fn request_sections(&self, cx: &Context<Self>) -> Div {
        let count = |rows: &[Field]| {
            rows.iter()
                .filter(|r| r.enabled && !r.name.is_empty())
                .count()
        };
        bar(48.)
            .px(px(8.))
            .gap(px(2.))
            .children(
                [
                    ("Params", Page::Params, count(&self.fields.params)),
                    (
                        "Headers",
                        Page::Headers,
                        count(&self.fields.headers) + self.generated(cx).len(),
                    ),
                    ("Auth", Page::Auth, 0),
                    ("Body", Page::Body, 0),
                    (
                        "Captures",
                        Page::Captures,
                        usize::from(self.fields.capture.is_some()),
                    ),
                ]
                .into_iter()
                .map(|(name, page, n)| {
                    button(name)
                        .px(px(7.))
                        .h_full()
                        .rounded_none()
                        .child(name)
                        .when(n > 0, |tab| {
                            tab.child(
                                div()
                                    .text_size(px(11.))
                                    .bg(rgb(CANVAS))
                                    .px(px(4.))
                                    .child(n.to_string()),
                            )
                        })
                        .when(self.table.page == page, |tab| {
                            tab.border_b_2()
                                .border_color(rgb(FOCUS))
                                .text_color(rgb(ACTIVE))
                        })
                        .on_click(
                            cx.listener(move |view, _, window, cx| view.section(page, window, cx)),
                        )
                }),
            )
            .child(div().flex_1())
            .child(
                button("curl")
                    .aria_label("Copy redacted cURL")
                    .child("< >")
                    .on_click(cx.listener(
                        |view, _, _, cx| match packet_services::redacted_command(
                            &view.snapshot(cx),
                            view.target(),
                            &view.inherited,
                        ) {
                            Ok(command) => {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(command))
                            }
                            Err(err) => {
                                view.payloads[view.active].notice = Some(err);
                                cx.notify();
                            }
                        },
                    )),
            )
    }

    pub(super) fn fields_pane(&self, cx: &Context<Self>) -> Div {
        pane()
            .child(self.request_sections(cx))
            .child(
                div()
                    .id("fields")
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h_0()
                    .track_scroll(&self.table.scroll)
                    .child(self.grid(Page::Params, &self.fields.params, cx))
                    .child(self.grid(Page::Headers, &self.fields.headers, cx)),
            )
            .child(
                metadata().child("Shared by all payloads").child(
                    button("omit-cookies")
                        .child(if !self.preferences.network.send_cookies {
                            "Cookies disabled in Settings"
                        } else if self.fields.omit_cookies {
                            "Cookies off"
                        } else {
                            "Cookies on"
                        })
                        .on_click(cx.listener(|view, _, window, cx| {
                            if !view.preferences.network.send_cookies {
                                return;
                            }
                            view.fields.omit_cookies = !view.fields.omit_cookies;
                            view.sync_fields(Page::Headers, window, cx);
                        })),
                ),
            )
    }

    fn grid(&self, page: Page, fields: &[Field], cx: &Context<Self>) -> Stateful<Div> {
        let params = page == Page::Params;
        let title = if params {
            "Query parameters"
        } else {
            "Request headers"
        };
        let cell = |input: &Entity<InputState>| {
            let field = input.clone();
            div()
                .flex_1()
                .min_w_0()
                .capture_action(cx.listener(move |view, _: &Escape, window, cx| {
                    cx.stop_propagation();
                    field.update(cx, |input, cx| {
                        if let Some((id, text)) = &view.table.original
                            && *id == field.entity_id()
                        {
                            input.replace_all(text.clone(), window, cx)
                        }
                    });
                }))
                .child(Input::new(input).small().appearance(false).bordered(false))
        };
        div()
            .id(title)
            .p(px(16.))
            .child(
                bar(40.)
                    .px_0()
                    .justify_between()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(
                        button(title)
                            .track_focus(self.table.add_button(page))
                            .text_color(rgb(ACTIVE))
                            .child(if params {
                                "+ Add parameter"
                            } else {
                                "+ Add header"
                            })
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.add_row(page, window, cx)
                            })),
                    ),
            )
            .child(
                bar(34.)
                    .bg(rgb(CANVAS))
                    .text_size(px(12.))
                    .pl(px(48.))
                    .child(div().flex_1().child("Key"))
                    .child(div().flex_1().child("Value")),
            )
            .children(fields.iter().zip(self.table.rows(page)).enumerate().map(
                |(i, (field, row))| {
                    let view = cx.weak_entity();
                    let total = fields.len();
                    bar(44.)
                        .px(px(4.))
                        .gap(px(5.))
                        .child(
                            button(("enable", i))
                                .aria_label("Enable row")
                                .text_color(rgb(ACTIVE))
                                .child(if field.enabled { "☑" } else { "☐" })
                                .on_click(cx.listener(move |v, _, window, cx| {
                                    v.change_row(page, i, Change::Toggle, window, cx)
                                })),
                        )
                        .child(cell(&row.key))
                        .child(cell(&row.value))
                        .child(
                            Button::new(("row", i))
                                .ghost()
                                .small()
                                .label("•••")
                                .dropdown_menu(move |mut menu, _, _| {
                                    for (label, change, enabled) in [
                                        ("Duplicate", Change::Duplicate, true),
                                        ("Move up", Change::Up, i > 0),
                                        ("Move down", Change::Down, i + 1 < total),
                                        ("Remove", Change::Remove, true),
                                    ] {
                                        let view = view.clone();
                                        menu = menu.item(
                                            PopupMenuItem::new(label).disabled(!enabled).on_click(
                                                move |_, window, cx| {
                                                    let _ = view.update(cx, |view, cx| {
                                                        view.change_row(page, i, change, window, cx)
                                                    });
                                                },
                                            ),
                                        );
                                    }
                                    menu
                                }),
                        )
                },
            ))
            .when(!params, |grid| {
                grid.children(self.generated(cx).into_iter().map(|(name, value)| {
                    bar(40.)
                        .text_size(px(12.))
                        .font_family(MONO)
                        .child(icon('\u{e899}'))
                        .child(div().flex_1().child(name))
                        .child(div().flex_1().child(value))
                }))
                .when(self.effective_auth().header().is_some(), |grid| {
                    grid.child(
                        button("edit-generated-auth")
                            .child("Edit generated header in Auth")
                            .text_color(rgb(ACTIVE))
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.section(Page::Auth, window, cx)
                            })),
                    )
                })
            })
    }
}
