//! Translates iced key events into the config crate's toolkit-neutral chords.

use dhd_config::{Chord, KeyName};
use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};

/// Returns `None` for keys that cannot be bound, such as a bare modifier.
///
/// `key` must be the event's `modified_key`, so Shift is already applied to
/// characters.
pub fn chord_from(key: &Key, modifiers: Modifiers) -> Option<Chord> {
    let key = match key.as_ref() {
        Key::Character(text) => {
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => KeyName::Char(c),
                _ => return None,
            }
        }
        Key::Named(named) => match named {
            Named::Enter => KeyName::Enter,
            Named::Escape => KeyName::Escape,
            Named::Backspace => KeyName::Backspace,
            Named::Delete => KeyName::Delete,
            Named::Tab => KeyName::Tab,
            Named::Space => KeyName::Space,
            Named::ArrowUp => KeyName::Up,
            Named::ArrowDown => KeyName::Down,
            Named::ArrowLeft => KeyName::Left,
            Named::ArrowRight => KeyName::Right,
            Named::Home => KeyName::Home,
            Named::End => KeyName::End,
            Named::PageUp => KeyName::PageUp,
            Named::PageDown => KeyName::PageDown,
            Named::F1 => KeyName::F(1),
            Named::F2 => KeyName::F(2),
            Named::F3 => KeyName::F(3),
            Named::F4 => KeyName::F(4),
            Named::F5 => KeyName::F(5),
            Named::F6 => KeyName::F(6),
            Named::F7 => KeyName::F(7),
            Named::F8 => KeyName::F(8),
            Named::F9 => KeyName::F(9),
            Named::F10 => KeyName::F(10),
            Named::F11 => KeyName::F(11),
            Named::F12 => KeyName::F(12),
            _ => return None,
        },
        Key::Unidentified => return None,
    };

    // For characters Shift is already part of `key`, so only named keys keep
    // the flag.
    let shift = modifiers.shift() && !matches!(key, KeyName::Char(_));

    Some(Chord {
        ctrl: modifiers.control(),
        alt: modifiers.alt(),
        shift,
        key,
    })
}
