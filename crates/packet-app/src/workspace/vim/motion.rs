use gpui_component::input::{Rope, RopeExt};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Motion {
    Key(char),
    Lines,
    Object { around: bool, delimiter: char },
    Selection { lines: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Command {
    Pending,
    Invalid,
    Move(Motion),
    Operate(char, Motion),
    Paste { lines: bool },
    Single(char),
}

// Counts on either side of an operator multiply. Preserve the distinction
// between G (last line) and 1G (first line).
pub(super) fn parse(keys: &str) -> (Command, Option<usize>) {
    use Command::*;
    use Motion::*;
    fn count(keys: &mut &str) -> Option<usize> {
        if keys.starts_with('0') {
            return None;
        }
        let digits = keys.len() - keys.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let (n, rest) = keys.split_at(digits);
        *keys = rest;
        n.parse().ok()
    }
    let mut rest = keys;
    let mut n = count(&mut rest);
    let op = rest.chars().next().filter(|c| "dcy".contains(*c));
    if op.is_some() {
        rest = &rest[1..];
        if let Some(multiplier) = count(&mut rest) {
            n = Some(n.unwrap_or(1).saturating_mul(multiplier));
        }
    }
    if n.is_some_and(|n| n > 100_000) || keys.len() > 14 {
        return (Invalid, None);
    }
    let Some(k) = rest.chars().next() else {
        return (Pending, n);
    };
    let motion = match rest {
        "g" => return (Pending, n),
        "gg" => Key('g'),
        _ if rest.len() == 1 && "hjklwbe0$G".contains(k) => Key(k),
        _ if rest.len() == 1 && op == Some(k) => Lines,
        "i" | "a" if op.is_some() => return (Pending, n),
        _ if op.is_some()
            && matches!(k, 'i' | 'a')
            && rest.len() == 2
            && "\"'`w()[]{}".contains(&rest[1..]) =>
        {
            Object {
                around: k == 'a',
                delimiter: rest.as_bytes()[1] as char,
            }
        }
        _ if op.is_none() && rest.len() == 1 && "iaopxuvV./?:nN\u{12}".contains(k) => {
            return (Single(k), n);
        }
        _ => return (Invalid, None),
    };
    (
        if let Some(op) = op {
            Operate(op, motion)
        } else {
            Move(motion)
        },
        n,
    )
}

pub(super) fn row(t: &Rope, p: usize) -> usize {
    t.offset_to_point(p).row
}

pub(super) fn previous(t: &Rope, p: usize) -> usize {
    p - t.chars_at(p).reversed().next().map_or(0, char::len_utf8)
}

pub(super) fn next(t: &Rope, p: usize) -> usize {
    p + t.char_at(p).map_or(0, char::len_utf8)
}

pub(super) fn end(t: &Rope, line: usize) -> usize {
    let end = t.line_end_offset(line);
    if end > 0 && t.byte(end - 1) == b'\r' {
        end - 1
    } else {
        end
    }
}

pub(super) fn normal(t: &Rope, p: usize) -> usize {
    let line = row(t, p);
    let end = end(t, line);
    if p >= end && end > t.line_start_offset(line) {
        previous(t, end)
    } else {
        p.min(end)
    }
}

fn class(c: char) -> u8 {
    if c.is_whitespace() {
        0
    } else if c.is_alphanumeric() || c == '_' {
        1
    } else {
        2
    }
}

fn word(t: &Rope, mut p: usize, key: char) -> usize {
    if key == 'b' {
        let mut chars = t.chars_at(p).reversed().peekable();
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            p -= chars.next().unwrap().len_utf8();
        }
        if let Some(&first) = chars.peek() {
            for c in chars.take_while(|c| class(*c) == class(first)) {
                p -= c.len_utf8();
            }
        }
        return p;
    }
    if key == 'e' {
        p = next(t, p);
    }
    let mut chars = t.chars_at(p).peekable();
    if key == 'w'
        && let Some(&first) = chars.peek()
    {
        while chars.peek().is_some_and(|c| class(*c) == class(first)) {
            p += chars.next().unwrap().len_utf8();
        }
    }
    while chars.peek().is_some_and(|c| c.is_whitespace()) {
        p += chars.next().unwrap().len_utf8();
    }
    if key == 'e'
        && let Some(&first) = chars.peek()
    {
        for c in chars.take_while(|c| class(*c) == class(first)) {
            p += c.len_utf8();
        }
        return previous(t, p);
    }
    p
}

pub(super) fn target(
    t: &Rope,
    mut p: usize,
    k: char,
    count: Option<usize>,
    column: &mut Option<usize>,
) -> usize {
    let line = row(t, p);
    let n = count.unwrap_or(1);
    let last = t.lines_len() - 1;
    if !matches!(k, 'j' | 'k') {
        *column = None;
    }
    match k {
        'j' | 'k' => {
            let col =
                *column.get_or_insert_with(|| t.slice(t.line_start_offset(line)..p).len_chars());
            let dest = if k == 'j' {
                (line + n).min(last)
            } else {
                line.saturating_sub(n)
            };
            let text = t.slice_line(dest);
            t.line_start_offset(dest) + text.char_to_byte_idx(col.min(text.len_chars()))
        }
        'g' | 'G' => t.line_start_offset(
            count.map_or(if k == 'g' { 0 } else { last }, |n| (n - 1).min(last)),
        ),
        '0' => t.line_start_offset(line),
        '$' => end(t, (line + n - 1).min(last)),
        'h' | 'l' => {
            let start = t.line_start_offset(line);
            let text = t.slice_line(line);
            let col = text.byte_to_char_idx(p - start);
            let dest = if k == 'h' {
                col.saturating_sub(n)
            } else {
                (col + n).min(text.len_chars())
            };
            (start + text.char_to_byte_idx(dest)).min(end(t, line))
        }
        _ => {
            for _ in 0..n {
                let dest = word(t, p, k);
                if p == dest || dest == t.len() {
                    return dest;
                }
                p = dest;
            }
            p
        }
    }
}

fn object(t: &Rope, p: usize, delimiter: char, around: bool) -> Option<Range<usize>> {
    let line = row(t, p);
    let start = t.line_start_offset(line);
    let stop = end(t, line);
    if delimiter == 'w' {
        let kind = class(t.char_at(p)?);
        let mut a = p;
        let mut b = p;
        for c in t
            .chars_at(p)
            .reversed()
            .take_while(|c| class(*c) == kind && *c != '\n')
        {
            a -= c.len_utf8();
        }
        for c in t
            .chars_at(p)
            .take_while(|c| class(*c) == kind && *c != '\n')
        {
            b += c.len_utf8();
        }
        if around {
            let before = b;
            while matches!(t.char_at(b), Some(' ' | '\t')) {
                b += 1;
            }
            if b == before {
                while a > start && matches!(t.byte(a - 1), b' ' | b'\t') {
                    a -= 1;
                }
            }
        }
        return (a < b).then_some(a..b);
    }
    let (open, close) = match delimiter {
        '(' | ')' => ('(', ')'),
        '[' | ']' => ('[', ']'),
        '{' | '}' => ('{', '}'),
        c => (c, c),
    };
    let quotes = open == close;
    let mut stack = Vec::new();
    let mut escaped = false;
    let mut string = false;
    let range = if quotes { start..stop } else { 0..t.len() };
    let mut i = range.start;
    for c in t.slice(range).chars() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if !quotes && c == '"' {
            string = !string;
        } else if !string && c == open && (!quotes || stack.is_empty()) {
            stack.push(i);
        } else if !string
            && c == close
            && let Some(a) = stack.pop()
            && i >= p
            && (quotes || a <= p)
        {
            return Some(if around { a..i + 1 } else { a + 1..i });
        }
        i += c.len_utf8();
    }
    None
}

pub(super) fn lines(t: &Rope, a: usize, b: usize) -> Range<usize> {
    t.line_start_offset(row(t, a.min(b)))..t.line_start_offset(row(t, a.max(b)) + 1)
}

pub(super) fn span(
    t: &Rope,
    p: usize,
    op: char,
    m: Motion,
    count: Option<usize>,
) -> Option<(Range<usize>, bool)> {
    let n = count.unwrap_or(1);
    let range = match m {
        Motion::Object { around, delimiter } => object(t, p, delimiter, around)?,
        Motion::Lines | Motion::Selection { lines: true } => {
            let line = row(t, p);
            return Some((
                t.line_start_offset(line)..t.line_start_offset(line + n),
                true,
            ));
        }
        Motion::Selection { lines: false } => {
            let len = t.slice(p..).len_chars().min(n);
            p..p + t.slice(p..).char_to_byte_idx(len)
        }
        Motion::Key(k) => {
            let mut dest = target(t, p, k, count, &mut None);
            if matches!(k, 'j' | 'k' | 'g' | 'G') {
                if dest == p && matches!(k, 'j' | 'k') {
                    return None;
                }
                return Some((lines(t, p, dest), true));
            }
            if k == 'e' {
                dest = next(t, dest);
            }
            if k == 'w' && op == 'c' && t.char_at(p).is_some_and(|c| !c.is_whitespace()) {
                while dest > p
                    && t.char_at(previous(t, dest))
                        .is_some_and(char::is_whitespace)
                {
                    dest = previous(t, dest);
                }
            }
            p.min(dest)..p.max(dest)
        }
    };
    Some((range, false))
}

pub(super) fn find(t: &Rope, p: usize, query: &str, backwards: bool, n: usize) -> Option<usize> {
    let text = t.to_string();
    let matches = text
        .match_indices(query)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let len = matches.len();
    if len == 0 {
        return None;
    }
    let index = if backwards {
        (matches.partition_point(|&i| i < p) + len - n % len) % len
    } else {
        (matches.partition_point(|&i| i <= p) + n - 1) % len
    };
    Some(matches[index])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_objects_and_pending_sequences() {
        assert_eq!(
            parse("3d2w"),
            (Command::Operate('d', Motion::Key('w')), Some(6))
        );
        assert_eq!(parse("d0").0, Command::Operate('d', Motion::Key('0')));
        assert_eq!(parse("ci").0, Command::Pending);
        assert_eq!(parse("ci!").0, Command::Invalid);
        assert_eq!(parse("9999999").0, Command::Invalid);
        let t = Rope::from(r#"{"coupon":"S\"AVE20", "a":[1,{"b":2}]}"#);
        assert_eq!(
            t.slice(object(&t, 12, '"', false).unwrap()).to_string(),
            r#"S\"AVE20"#
        );
        assert_eq!(
            t.slice(object(&t, 31, '{', true).unwrap()).to_string(),
            r#"{"b":2}"#
        );
    }

    #[test]
    fn motions_keep_utf8_boundaries_and_preferred_column() {
        let t = Rope::from("ü二3\r\nx\nabcd");
        let mut col = None;
        assert_eq!(target(&t, 0, 'l', Some(2), &mut col), 5);
        let p = normal(&t, target(&t, 5, 'j', None, &mut col));
        assert_eq!(p, 8);
        assert_eq!(target(&t, p, 'j', None, &mut col), 12);
        assert_eq!(normal(&t, target(&t, 0, '$', None, &mut col)), 5);
        assert_eq!(normal(&t, target(&t, 0, 'G', Some(1), &mut col)), 0);
        assert_eq!(target(&t, 0, 'e', None, &mut col), 5);
        assert_eq!(target(&t, 0, 'w', Some(2), &mut col), 10);
        assert_eq!(target(&t, 10, 'b', None, &mut col), 8);
    }

    #[test]
    fn searches_wrap_in_both_directions() {
        let t = Rope::from("a猫a猫");
        assert_eq!(find(&t, 1, "猫", true, 1), Some(5));
        assert_eq!(find(&t, 5, "猫", false, 1), Some(1));
        assert_eq!(find(&t, 5, "x", false, 1), None);
    }
}
