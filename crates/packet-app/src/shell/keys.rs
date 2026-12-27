use super::*;
use crate::workspace::SendRequest;
use gpui::{Action, Keystroke};
use packet_core::Preferences;

pub(super) const IMPORT: &str = if cfg!(target_os = "macos") {
    "cmd-shift-i"
} else {
    "ctrl-shift-i"
};
pub(super) const SEARCH: &str = if cfg!(target_os = "macos") {
    "cmd-p"
} else {
    "ctrl-p"
};
pub(crate) const SEND: &str = if cfg!(target_os = "macos") {
    "cmd-enter"
} else {
    "ctrl-enter"
};
pub(crate) const REVIEW: &str = if cfg!(target_os = "macos") {
    "cmd-shift-enter"
} else {
    "ctrl-shift-enter"
};
pub(super) const NAMES: [&str; 2] = ["Send request", "Send to multiple environments"];

pub(crate) fn chords(prefs: &Preferences) -> [&str; 2] {
    [
        prefs.send_key.as_deref().unwrap_or(SEND),
        prefs.review_key.as_deref().unwrap_or(REVIEW),
    ]
}

pub(super) fn display(key: &str, cx: &App) -> String {
    let os = cx.platform_info().os;
    let Ok(stroke) = Keystroke::parse_with_os(key, os) else {
        return String::new();
    };
    if cx.platform_info().is_mac() {
        return stroke.display(os).to_string();
    }
    key.split('-')
        .map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|first| format!("{}{}", first.to_ascii_uppercase(), chars.as_str()))
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn hint(action: &dyn Action, cx: &App) -> String {
    let os = cx.platform_info().os;
    cx.key_bindings()
        .borrow()
        .bindings()
        .find(|b| b.action().partial_eq(action))
        .map(|b| display(&b.keystrokes()[0].unparse(os), cx))
        .unwrap_or_default()
}

fn editable(action: &dyn Action) -> bool {
    action.partial_eq(&SendRequest) || action.partial_eq(&ReviewTargets)
}

fn label(binding: &KeyBinding, cx: &App) -> String {
    let action = binding.action();
    let key = binding.keystrokes()[0].unparse(cx.platform_info().os);
    let name = action.name().rsplit("::").next().unwrap_or_default();
    match name {
        "Inspect" | "Section" => match key.as_str() {
            "alt-q" => "Request parameters",
            "alt-r" => "Request headers",
            "alt-a" => "Request authentication",
            "alt-d" => "Request body",
            "alt-t" => "Capture response values",
            "alt-b" => "Response body",
            "alt-h" => "Response headers",
            "alt-c" => "Response cookies",
            "alt-p" => "Pretty / raw",
            "alt-w" => "Wrap response",
            "alt-f" | "ctrl-f" | "cmd-f" => "Find in response",
            "alt-x" => "Expand response",
            _ => "Copy response",
        }
        .into(),
        "ShowSettings" => "Settings".into(),
        "ShowShortcuts" => "All shortcuts".into(),
        "ShowPalette" => "Command palette".into(),
        "FocusUrl" => "Focus URL".into(),
        "FocusEnvironment" => "Switch environment".into(),
        _ => {
            let mut result = String::new();
            for c in name.chars() {
                if c.is_uppercase() && !result.is_empty() {
                    result.push(' ');
                    result.push(c.to_ascii_lowercase());
                } else {
                    result.push(c);
                }
            }
            result
        }
    }
}

pub(super) fn shortcuts(cx: &App) -> Vec<(String, String)> {
    let os = cx.platform_info().os;
    let mut rows = cx
        .key_bindings()
        .borrow()
        .bindings()
        .filter(|b| {
            !editable(b.action())
                && (b.action().name().starts_with("packet::")
                    || matches!(
                        b.action().name().rsplit("::").next(),
                        Some("Section" | "Inspect" | "SelectPayload" | "FocusResult")
                    ))
        })
        .map(|b| (label(b, cx), display(&b.keystrokes()[0].unparse(os), cx)))
        .collect::<Vec<_>>();
    rows.extend(
        [
            ("Filter history", "/"),
            ("Search requests in explorer", "/"),
            ("Explorer row menu", "Shift F10"),
            ("Open history as new request", "Enter"),
            ("New environment", "Alt N"),
            ("Add environment variable", "Alt V"),
            ("Activate environment", "Alt A"),
            ("Vim · Move, with optional count", "h j k l · 3j"),
            ("Vim · Word motions", "w b e"),
            ("Vim · Line edges and first / last line", "0 $ · gg G"),
            ("Vim · Delete, change, yank", "d c y + motion"),
            (
                "Vim · Inner / around text objects",
                "i / a + w \" ' ` ( [ {",
            ),
            ("Vim · Delete / yank lines", "dd yy"),
            ("Vim · Paste / delete character", "p x"),
            ("Vim · Insert, append, open line", "i a o"),
            ("Vim · Visual characters / lines", "v V"),
            ("Vim · Undo, redo, repeat", "u · Ctrl R · ."),
            ("Vim · Search forward / backward", "/ ? · Enter"),
            ("Vim · Next / previous match", "n N"),
            ("Vim · Save request / jump to line", ":w / :<line> · Enter"),
            ("Vim · Cancel / return to Normal", "Esc"),
            ("Vim · Leave editor", "F6 / Shift F6"),
        ]
        .map(|(a, k)| (a.into(), k.into())),
    );
    rows.sort();
    rows.dedup();
    rows
}

pub(super) fn validate(prefs: &Preferences, cx: &App) -> Result<(), String> {
    let os = cx.platform_info().os;
    let [a, b] = chords(prefs);
    if a == b {
        return Err(
            "Send request and Send to multiple environments need different shortcuts.".into(),
        );
    }
    for key in [a, b] {
        if matches!(key, SEND | REVIEW) {
            continue;
        }
        let stroke = Keystroke::parse_with_os(key, os).map_err(|_| "Invalid shortcut.")?;
        let m = stroke.modifiers;
        let primary = if cfg!(target_os = "macos") {
            m.platform && !m.control
        } else {
            m.control && !m.platform
        };
        if let Some(binding) = cx
            .key_bindings()
            .borrow()
            .bindings()
            .filter(|b| !editable(b.action()) && b.keystrokes()[0].unparse(os) == key)
            .max_by_key(|b| b.action().name().starts_with("packet::"))
        {
            return Err(format!("Already assigned to {}.", label(binding, cx)));
        }
        if !primary
            || m.alt
            || m.function
            || stroke.unparse(os) != key
            || stroke.key.len() != 1
            || !stroke.key.as_bytes()[0].is_ascii_alphanumeric()
        {
            return Err("Use Ctrl (⌘ on Mac), optionally Shift, and a letter or number.".into());
        }
        if matches!(stroke.key.as_str(), "q" | "w" | "t" | "r") && !m.shift {
            return Err(format!(
                "Reserved for {}.",
                match stroke.key.as_str() {
                    "q" => "Quit",
                    "w" => "Close window",
                    "t" => "New tab",
                    _ => "Reload",
                }
            ));
        }
    }
    Ok(())
}

pub(super) fn apply(prefs: &Preferences, cx: &mut App) {
    gpui_component::Theme::update(cx, |theme| {
        theme.mono_font_size = px(prefs.font_size.into())
    });
    // Preserve GPUI's editor bindings, order and context predicates.
    let mut bindings = cx
        .key_bindings()
        .borrow()
        .bindings()
        .cloned()
        .collect::<Vec<_>>();
    for binding in &mut bindings {
        if editable(binding.action()) {
            let index = usize::from(binding.action().partial_eq(&ReviewTargets));
            *binding = KeyBinding::load(
                chords(prefs)[index],
                binding.action().boxed_clone(),
                binding.predicate(),
                false,
                None,
                cx,
            )
            .expect("validated single chord");
        }
    }
    cx.clear_key_bindings();
    cx.bind_keys(bindings);
    cx.refresh_windows();
}
