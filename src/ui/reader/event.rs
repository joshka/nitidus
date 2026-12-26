//! The event an invitation is about, as fields of the header card.

use crate::mail::{Invitation, Purpose};
use crate::ui::card::{Field, Tone};
use crate::ui::dates;

/// When and where the event is and who holds it, after word that it is off.
pub fn fields(event: &Invitation) -> Vec<Field> {
    let off = (event.purpose == Purpose::CallsOff).then(|| "Called off".to_owned());
    let when = event.when.map(|when| match event.repeats {
        Some(often) => format!("{} · {often}", dates::span(when)),
        None => dates::span(when),
    });
    let host = event.organizer.as_ref().map(ToString::to_string);
    let rows = [
        ("Event", off, Tone::Missing),
        ("When", when, Tone::Accent),
        ("Where", event.place.clone(), Tone::Plain),
        ("Host", host, Tone::Plain),
    ];
    rows.into_iter()
        .filter_map(|(label, value, tone)| {
            Some(Field {
                label,
                value: value?,
                tone,
            })
        })
        .collect()
}
