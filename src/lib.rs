use std::collections::{HashMap, VecDeque};

const BOUNDARY: &str = " \t\r\n([{<\"'`,;";

pub struct Matcher {
    shortcuts: HashMap<String, String>,
    lengths: Vec<usize>,
    buffer: VecDeque<char>,
    capacity: usize,
    known_start: bool,
}

impl Matcher {
    pub fn new(shortcuts: Vec<(String, String)>) -> Self {
        let capacity = shortcuts
            .iter()
            .map(|(shortcut, _)| shortcut.chars().count())
            .max()
            .unwrap_or(1)
            + 1;
        let shortcuts: HashMap<_, _> = shortcuts
            .into_iter()
            .filter(|(shortcut, _)| !shortcut.is_empty())
            .map(|(shortcut, id)| (shortcut.to_lowercase(), id))
            .collect();
        let mut lengths: Vec<_> = shortcuts.keys().map(String::len).collect();
        lengths.sort_unstable_by(|left, right| right.cmp(left));
        lengths.dedup();
        Self {
            shortcuts,
            lengths,
            buffer: VecDeque::with_capacity(capacity),
            capacity,
            known_start: true,
        }
    }

    pub fn reset(&mut self, after_trigger: bool) {
        self.buffer.clear();
        self.known_start = true;
        if after_trigger {
            self.buffer.push_back(' ');
        }
    }

    pub fn feed(&mut self, key: char) {
        if self.buffer.len() == self.capacity {
            self.buffer.pop_front();
            self.known_start = false;
        }
        self.buffer.push_back(key);
    }

    pub fn backspace(&mut self) {
        self.buffer.pop_back();
        if self.buffer.is_empty() {
            self.known_start = false;
        }
    }

    pub fn matched(&self) -> Option<(&str, &str)> {
        let text: String = self.buffer.iter().collect::<String>().to_lowercase();
        self.lengths.iter().find_map(|&length| {
            let start = text.len().checked_sub(length)?;
            let shortcut = text.get(start..)?;
            let starts_word = text[..start]
                .chars()
                .next_back()
                .map_or(self.known_start, |ch| BOUNDARY.contains(ch));
            if !starts_word {
                return None;
            }
            self.shortcuts
                .get_key_value(shortcut)
                .map(|(shortcut, id)| (shortcut.as_str(), id.as_str()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matcher() -> Matcher {
        Matcher::new(vec![("/hi".into(), "hello".into())])
    }

    fn type_text(matcher: &mut Matcher, text: &str) {
        for character in text.chars() {
            matcher.feed(character);
        }
    }

    #[test]
    fn recognizes_shortcuts_at_word_boundaries_case_insensitively() {
        let mut matcher = matcher();
        type_text(&mut matcher, "/HI");
        assert_eq!(matcher.matched(), Some(("/hi", "hello")));

        matcher.reset(false);
        type_text(&mut matcher, "word/hi");
        assert_eq!(matcher.matched(), None);
        type_text(&mut matcher, " (/Hi");
        assert_eq!(matcher.matched(), Some(("/hi", "hello")));
    }

    #[test]
    fn ignores_a_start_boundary_removed_with_backspace() {
        let mut matcher = matcher();
        type_text(&mut matcher, "unrelated ");
        matcher.backspace();
        for _ in 0..3 {
            matcher.backspace();
        }
        type_text(&mut matcher, "/hi");
        assert_eq!(matcher.matched(), None);

        matcher.reset(true);
        type_text(&mut matcher, "/hi");
        assert_eq!(matcher.matched(), Some(("/hi", "hello")));
    }
}

#[derive(Clone, Copy)]
pub enum Trigger {
    Space,
    Tab,
    Enter,
    Insert,
}

pub struct Expansion {
    pub text: String,
    pub caret_left: usize,
}

fn markers(template: &str) -> impl Iterator<Item = (usize, &str)> {
    template.match_indices('{').filter_map(move |(start, _)| {
        let tail = &template[start + 1..];
        let end = tail.find(['{', '}'])?;
        let token = &tail[..end];
        if tail.as_bytes()[end] != b'}' {
            return None;
        }
        let is_field = token
            .strip_prefix("ask:")
            .is_some_and(|name| (1..=40).contains(&name.chars().count()));
        (matches!(token, "cursor" | "clipboard") || is_field).then_some((start, token))
    })
}

pub fn ask_fields(template: &str) -> Vec<&str> {
    let mut fields = Vec::new();
    for (_, token) in markers(template) {
        if let Some(name) = token.strip_prefix("ask:").map(str::trim)
            && !name.is_empty()
            && !fields.contains(&name)
        {
            fields.push(name);
            if fields.len() == 10 {
                break;
            }
        }
    }
    fields
}

pub fn plan_expansion(
    template: &str,
    trigger: Trigger,
    clipboard: &str,
    answers: &HashMap<String, String>,
) -> Expansion {
    let mut text = String::new();
    let mut consumed = 0;
    let mut caret = None;
    for (start, token) in markers(template) {
        text.push_str(&template[consumed..start]);
        consumed = start + token.len() + 2;
        match token {
            "cursor" => {
                caret.get_or_insert(text.len());
            }
            "clipboard" => text.push_str(clipboard),
            field => text.push_str(
                answers
                    .get(field[4..].trim())
                    .map_or(&template[start..consumed], String::as_str),
            ),
        }
    }
    text.push_str(&template[consumed..]);
    let caret_left = match caret {
        Some(position) => text[position..].replace("\r\n", "\n").chars().count(),
        None => {
            if matches!(trigger, Trigger::Space) {
                text.push(' ');
            }
            0
        }
    };
    Expansion { text, caret_left }
}

#[cfg(test)]
mod expansion_tests {
    use super::*;

    #[test]
    fn expands_in_one_pass_and_positions_the_caret() {
        let answers = HashMap::from([("Name".into(), "Amina".into())]);
        let result = plan_expansion(
            "Hello {ask:Name}{cursor}\r\n{clipboard}",
            Trigger::Space,
            "{cursor}",
            &answers,
        );
        assert_eq!(result.text, "Hello Amina\r\n{cursor}");
        assert_eq!(result.caret_left, 9);
    }

    #[test]
    fn keeps_space_only_and_preserves_unanswered_fields() {
        let template = "{ask: Name } {ask:Name} {ask:City}";
        assert_eq!(ask_fields(template), ["Name", "City"]);
        let result = plan_expansion(template, Trigger::Space, "", &HashMap::new());
        assert_eq!(result.text, format!("{template} "));
        assert_eq!(result.caret_left, 0);
    }
}
pub mod store;

pub fn match_case(template: &str, shortcut_as_typed: &str) -> String {
    let mut letters = shortcut_as_typed.chars().filter(|ch| ch.is_alphabetic());
    let Some(first) = letters.next() else {
        return template.to_owned();
    };
    if !first.is_uppercase() {
        return template.to_owned();
    }

    let uppercase =
        letters.next().is_some_and(char::is_uppercase) && letters.all(char::is_uppercase);
    let mut capitalize_next = !uppercase;
    let mut output = String::with_capacity(template.len());
    let mut consumed = 0;
    for (start, token) in markers(template) {
        push_case(
            &mut output,
            &template[consumed..start],
            uppercase,
            &mut capitalize_next,
        );
        consumed = start + token.len() + 2;
        output.push_str(&template[start..consumed]);
    }
    push_case(
        &mut output,
        &template[consumed..],
        uppercase,
        &mut capitalize_next,
    );
    output
}

fn push_case(output: &mut String, text: &str, uppercase: bool, capitalize_next: &mut bool) {
    if uppercase {
        output.push_str(&text.to_uppercase());
    } else if *capitalize_next {
        if let Some((index, letter)) = text.char_indices().find(|(_, ch)| ch.is_alphabetic()) {
            output.push_str(&text[..index]);
            output.extend(letter.to_uppercase());
            output.push_str(&text[index + letter.len_utf8()..]);
            *capitalize_next = false;
        } else {
            output.push_str(text);
        }
    } else {
        output.push_str(text);
    }
}

pub mod views;
#[cfg(windows)]
pub mod windows_input;

#[cfg(windows)]
pub mod windows_target;

#[cfg(windows)]
pub mod windows_keyboard;

#[cfg(windows)]
pub mod windows_desk;
