mod motion;
#[cfg(test)]
mod tests;
mod ui;

use super::*;
use gpui::Keystroke;
use gpui_component::{
    WindowExt,
    input::{Redo, Rope, RopeExt, Undo},
};
use motion::{Command, Motion, end, next, normal, previous, row};
use std::ops::Range;

struct Visual {
    anchor: usize,
    head: usize,
    lines: bool,
}

struct Prompt {
    prefix: char,
    input: Entity<InputState>,
    _blur: Subscription,
}

#[derive(Clone)]
struct Edit {
    command: Command,
    count: Option<usize>,
    replacement: String,
    erase_left: usize,
    erase_right: usize,
}

impl Edit {
    fn new(command: Command, count: Option<usize>) -> Self {
        Self {
            command,
            count,
            replacement: String::new(),
            erase_left: 0,
            erase_right: 0,
        }
    }
}

struct Insertion {
    edit: Edit,
    start: usize,
    // A cheap, shared rope snapshot after the opening command. Capture the
    // committed text on exit, including paste, IME and native indentation.
    before: Rope,
}

impl Insertion {
    fn finish(mut self, after: &Rope) -> Option<Edit> {
        let start = self.start;
        if after == &self.before {
            return (!matches!(self.edit.command, Command::Single('i' | 'a'))).then_some(self.edit);
        }
        // Keep the insertion point inside the diff, even when identical text
        // occurs on either side. Backspace and Delete can cross that point.
        let left = self.before.slice(..start);
        let right = self.before.slice(start..);
        let common_left = left
            .chars()
            .zip(after.chars())
            .take_while(|(a, b)| a == b)
            .count();
        let from = left.char_to_byte_idx(common_left);
        let rest = after.slice(from..);
        let common_right = right
            .chars_at(right.len())
            .reversed()
            .zip(rest.chars_at(rest.len()).reversed())
            .take_while(|(a, b)| a == b)
            .count();
        self.edit.erase_left = left.len_chars() - common_left;
        self.edit.erase_right = right.len_chars() - common_right;
        let end = rest.char_to_byte_idx(rest.len_chars() - common_right);
        self.edit.replacement = rest.slice(..end).to_string();
        Some(self.edit)
    }
}

pub(crate) struct Vim {
    editor: Entity<EditorState>,
    pending: String,
    visual: Option<Visual>,
    insertion: Option<Insertion>,
    prompt: Option<Prompt>,
    error: Option<&'static str>,
    search: Option<(String, bool)>,
    column: Option<usize>,
    register: Option<(String, bool)>,
    last: Option<Edit>,
}

impl Workspace {
    pub(super) fn current_vim(&self) -> Option<&Entity<Vim>> {
        if !self.preferences.vim || self.expanded {
            return None;
        }
        let case = &self.payloads[self.active];
        match self.table.page {
            fields::Page::Body if matches!(case.format, Format::Json | Format::Text) => {
                Some(&case.vim)
            }
            fields::Page::Auth if self.fields.auth.scheme == packet_core::Scheme::Jwt => {
                self.jwt.as_ref().map(|p| &p.vim)
            }
            _ => None,
        }
    }

    pub(crate) fn vim_origin(&self, w: &Window, cx: &App) -> Option<gpui::FocusHandle> {
        self.current_vim()
            .map(|v| v.read(cx))
            .filter(|v| v.focused(w, cx))
            .map(|v| v.editor.focus_handle(cx))
    }

    pub(super) fn listen_vim(cx: &mut Context<Self>) -> Subscription {
        let weak = cx.weak_entity();
        cx.intercept_keystrokes(move |event, w, cx| {
            let Some(workspace) = weak.upgrade() else {
                return;
            };
            let view = workspace.read(cx);
            let Some(vim) = view.current_vim() else {
                return;
            };
            if !vim.read(cx).focused(w, cx) {
                return;
            }
            let key = &event.keystroke;
            if vim.read(cx).prompt.is_some()
                && keys::chords(&view.preferences)
                    .contains(&key.unparse(cx.platform_info().os).as_str())
            {
                cx.stop_propagation();
                return;
            }
            let vim = vim.clone();
            if !w.has_active_dialog(cx) {
                vim.update(cx, |v, cx| v.key(key, w, cx));
            }
        })
    }
}

impl Vim {
    pub(crate) fn attach(
        editor: &Entity<EditorState>,
        cx: &mut Context<Workspace>,
    ) -> Entity<Self> {
        let vim = cx.new(|cx: &mut Context<Self>| {
            // Pointer clicks and Insert-mode arrow keys move the native caret
            // without changing text or running a modal command.
            let mut cursor = editor.read(cx).cursor();
            cx.observe(editor, move |_, editor, cx| {
                let next = editor.read(cx).cursor();
                if cursor != next {
                    cursor = next;
                    cx.notify();
                }
            })
            .detach();
            cx.subscribe(editor, |v, _, event: &InputEvent, cx| match event {
                InputEvent::Blur => v.cancel(cx),
                InputEvent::Focus => cx.notify(),
                // An external edit (formatting, paste, undo) can invalidate both endpoints.
                InputEvent::Change if v.visual.is_some() => {
                    v.visual = None;
                    v.pending.clear();
                    cx.notify();
                }
                _ => {}
            })
            .detach();
            Self {
                editor: editor.clone(),
                pending: String::new(),
                visual: None,
                insertion: None,
                prompt: None,
                error: None,
                search: None,
                column: None,
                register: None,
                last: None,
            }
        });
        cx.observe(&vim, |_, _, cx| cx.notify()).detach();
        vim
    }

    fn focused(&self, w: &Window, cx: &App) -> bool {
        self.editor.focus_handle(cx).is_focused(w)
            || self
                .prompt
                .as_ref()
                .is_some_and(|p| p.input.focus_handle(cx).is_focused(w))
    }

    fn cursor(&self, cx: &App) -> usize {
        let e = self.editor.read(cx);
        if let Some(v) = &self.visual {
            v.head
        } else if self.insertion.is_some() {
            e.cursor()
        } else {
            normal(e.text(), e.cursor())
        }
    }

    fn select(&self, range: Range<usize>, reverse: bool, cx: &mut Context<Self>) {
        self.editor.update(cx, |e, cx| {
            e.set_selected_range_with_direction(range, reverse, cx)
        });
    }

    fn place(&mut self, p: usize, cx: &mut Context<Self>) {
        let t = self.editor.read(cx).text();
        let p = normal(t, p);
        if let Some(v) = &mut self.visual {
            v.head = p;
            let a = v.anchor;
            let range = if v.lines {
                motion::lines(t, a, p)
            } else {
                a.min(p)..next(t, a.max(p))
            };
            self.select(range, p < a, cx);
        } else {
            self.select(p..p, false, cx);
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.pending.clear();
        self.column = None;
        self.error = None;
        if let Some(v) = self.visual.take() {
            self.place(v.head, cx);
        }
        if let Some(insert) = self.insertion.take() {
            let e = self.editor.read(cx);
            let t = e.text();
            if let Some(edit) = insert.finish(t) {
                self.last = Some(edit);
            }
            let p = e.cursor();
            let p = if p > t.line_start_offset(row(t, p)) {
                previous(t, p)
            } else {
                p
            };
            self.place(p, cx);
            self.editor.update(cx, |e, _| e.end_undo_group());
        }
        cx.notify();
    }

    fn key(&mut self, key: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        let k = key.key.as_str();
        let m = key.modifiers;
        if self.prompt.is_some() {
            if k == "enter" || k == "escape" {
                cx.stop_propagation();
                if k == "escape" || (!m.control && !m.platform && !m.alt && !m.shift) {
                    self.close_prompt(k == "enter", w, cx);
                }
            }
            return;
        }
        if k == "escape" && !m.alt {
            cx.stop_propagation();
            if self.pending.is_empty() {
                self.cancel(cx);
            } else {
                self.pending.clear();
                cx.notify();
            }
            return;
        }
        if self.insertion.is_some() {
            return;
        }
        let redo = m.control && !m.platform && !m.alt && !m.shift && k == "r";
        if !redo
            && (m.alt || m.platform || m.control || m.function || k.starts_with('f') && k.len() > 1)
        {
            return;
        }
        cx.stop_propagation();
        self.error = None;
        cx.notify();
        let c = if redo {
            '\u{12}'
        } else {
            match k {
                "left" => 'h',
                "right" => 'l',
                "up" => 'k',
                "down" => 'j',
                _ => {
                    let text = key.key_char.as_deref().unwrap_or(k);
                    if text.len() != 1 || !text.is_ascii() {
                        self.pending.clear();
                        return;
                    }
                    let c = text.as_bytes()[0] as char;
                    if m.shift {
                        match c {
                            ';' => ':',
                            '\'' => '"',
                            '/' => '?',
                            '4' => '$',
                            _ => c.to_ascii_uppercase(),
                        }
                    } else {
                        c
                    }
                }
            }
        };
        self.pending.push(c);
        let (command, count) = motion::parse(&self.pending);
        let visual_op = self.visual.is_some() && self.pending.len() == 1 && "dcy".contains(c);
        if command == Command::Pending && !visual_op {
            return;
        }
        self.pending.clear();
        let p = self.cursor(cx);
        if visual_op {
            let v = self.visual.take().unwrap();
            let n = if v.lines {
                let t = self.editor.read(cx).text();
                row(t, v.head).abs_diff(row(t, v.anchor)) + 1
            } else {
                self.editor.read(cx).selected_text().len_chars()
            };
            let start = v.head.min(v.anchor);
            self.select(start..start, false, cx);
            self.edit(
                Edit::new(
                    Command::Operate(c, Motion::Selection { lines: v.lines }),
                    Some(n),
                ),
                false,
                w,
                cx,
            );
            return;
        }
        if !matches!(command, Command::Move(Motion::Key('j' | 'k'))) {
            self.column = None;
        }
        match command {
            Command::Move(Motion::Key(k)) => {
                let dest =
                    motion::target(self.editor.read(cx).text(), p, k, count, &mut self.column);
                self.place(dest, cx);
            }
            Command::Single('v' | 'V') => {
                let lines = c == 'V';
                match &mut self.visual {
                    Some(v) if v.lines == lines => self.visual = None,
                    Some(v) => v.lines = lines,
                    None => {
                        self.visual = Some(Visual {
                            anchor: p,
                            head: p,
                            lines,
                        })
                    }
                }
                self.place(p, cx);
            }
            _ if self.visual.is_some() => {}
            Command::Single(':' | '/' | '?') => self.open_prompt(c, w, cx),
            Command::Single('n' | 'N') => self.find(c == 'N', count.unwrap_or(1), cx),
            Command::Single('u' | '\u{12}') => {
                for _ in 0..count.unwrap_or(1).min(100) {
                    if redo {
                        w.dispatch_action(Box::new(Redo), cx);
                    } else {
                        w.dispatch_action(Box::new(Undo), cx);
                    }
                }
            }
            Command::Single('.') => {
                if let Some(mut edit) = self.last.clone() {
                    edit.count = count.or(edit.count);
                    self.edit(edit, true, w, cx);
                }
            }
            Command::Single('p') => {
                if let Some((text, lines)) = &self.register {
                    let edit = Edit {
                        replacement: text.clone(),
                        ..Edit::new(Command::Paste { lines: *lines }, count)
                    };
                    self.edit(edit, false, w, cx);
                }
            }
            Command::Single('i' | 'a' | 'o' | 'x') | Command::Operate(_, _) => {
                self.edit(Edit::new(command, count), false, w, cx)
            }
            _ => {}
        }
    }

    fn edit(&mut self, edit: Edit, replay: bool, w: &mut Window, cx: &mut Context<Self>) {
        let p = self.cursor(cx);
        let t = self.editor.read(cx).text();
        let line = row(t, p);
        let mut prefix = edit.replacement.clone();
        let mut insert = false;
        let mut range = match edit.command {
            Command::Single('i' | 'a' | 'o') => {
                insert = true;
                let at = match edit.command {
                    Command::Single('o') => {
                        if edit.erase_left == 0 {
                            prefix.insert(0, '\n');
                        }
                        end(t, line)
                    }
                    Command::Single('a') => next(t, p).min(end(t, line)),
                    _ => p,
                };
                at..at
            }
            Command::Paste { lines } => {
                let n = edit.count.unwrap_or(1);
                if prefix.len().saturating_mul(n) > 8 * 1024 * 1024 {
                    self.error = Some("Paste exceeds 8 MiB");
                    return;
                }
                prefix = prefix.repeat(n);
                let at = if lines {
                    if line + 1 == t.lines_len() {
                        prefix.pop();
                        prefix.insert(0, '\n');
                    }
                    t.line_start_offset(line + 1)
                } else {
                    next(t, p).min(end(t, line))
                };
                at..at
            }
            command => {
                let (op, m) = match command {
                    Command::Operate(op, m) => (op, m),
                    Command::Single('x') => ('d', Motion::Key('l')),
                    _ => return,
                };
                let Some((mut range, lines)) = motion::span(t, p, op, m, edit.count) else {
                    return;
                };
                if range.is_empty() && !lines && op != 'c' {
                    return;
                }
                let mut text = t.slice(range.clone()).to_string();
                let unterminated = !text.ends_with('\n');
                if lines && unterminated {
                    text.push('\n');
                }
                self.register = Some((text, lines));
                if op == 'y' {
                    self.place(p, cx);
                    return;
                }
                insert = op == 'c';
                if lines {
                    if insert {
                        if range.end > range.start && t.byte(range.end - 1) == b'\n' {
                            range.end = end(t, row(t, range.end - 1));
                        }
                    } else if range.end == t.len() && range.start > 0 && unterminated {
                        range.start = end(t, row(t, range.start) - 1);
                    }
                }
                range
            }
        };
        if replay && insert {
            let left = edit
                .erase_left
                .saturating_sub(usize::from(edit.command == Command::Single('o')));
            let first = t.slice(..range.start).len_chars().saturating_sub(left);
            let last = (t.slice(..range.end).len_chars() + edit.erase_right).min(t.len_chars());
            range = t.char_to_byte_idx(first)..t.char_to_byte_idx(last);
        }
        let start = range.start;
        let caret = self.editor.update(cx, |e, cx| {
            e.begin_undo_group();
            e.set_selected_range(range.clone(), cx);
            if !range.is_empty() || !prefix.is_empty() {
                e.replace(prefix, w, cx);
            }
            e.cursor()
        });
        if insert && !replay {
            self.insertion = Some(Insertion {
                edit,
                start: caret,
                before: self.editor.read(cx).text().clone(),
            });
        } else {
            let t = self.editor.read(cx).text();
            let dest = if edit.command == (Command::Paste { lines: true }) {
                t.line_start_offset(line + 1)
            } else if caret == start {
                start
            } else {
                previous(t, caret)
            };
            self.place(dest, cx);
            self.editor.update(cx, |e, _| e.end_undo_group());
            self.last = Some(edit);
        }
    }

    fn open_prompt(&mut self, prefix: char, w: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(w, cx));
        let blur = cx.subscribe(&input, |v, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Blur) {
                v.prompt = None;
                cx.notify();
            }
        });
        input.focus_handle(cx).focus(w, cx);
        self.prompt = Some(Prompt {
            prefix,
            input,
            _blur: blur,
        });
    }

    fn close_prompt(&mut self, submit: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.prompt.take() else {
            return;
        };
        self.editor.focus_handle(cx).focus(w, cx);
        cx.notify();
        if !submit {
            return;
        }
        let value = prompt.input.read(cx).value();
        if prompt.prefix == ':' {
            let cmd = value.trim();
            if cmd == "w" {
                w.dispatch_action(Box::new(crate::shell::SaveRequest), cx);
            } else if !cmd.is_empty() && cmd.bytes().all(|b| b.is_ascii_digit()) {
                let t = self.editor.read(cx).text();
                match cmd.parse::<usize>() {
                    Ok(n) if (1..=t.lines_len()).contains(&n) => {
                        self.place(t.line_start_offset(n - 1), cx)
                    }
                    _ => self.error = Some("Line out of range"),
                }
            } else {
                self.error = Some("Unknown Vim command");
            }
        } else {
            if !value.is_empty() {
                self.search = Some((value.to_string(), prompt.prefix == '?'));
            }
            self.find(false, 1, cx);
        }
    }

    fn find(&mut self, reverse: bool, count: usize, cx: &mut Context<Self>) {
        let Some((query, back)) = &self.search else {
            self.error = Some("No previous search");
            return;
        };
        match motion::find(
            self.editor.read(cx).text(),
            self.cursor(cx),
            query,
            *back ^ reverse,
            count,
        ) {
            Some(p) => self.place(p, cx),
            None => self.error = Some("Pattern not found"),
        }
    }
}
