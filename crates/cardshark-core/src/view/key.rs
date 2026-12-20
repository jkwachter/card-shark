use super::{CardsSeen, EventKind, Knowledge, Viewer};
use crate::cards::CardType;

#[cfg(test)]
mod tests;

/// The version of the key format, and the first byte of every key.
pub const KEY_VERSION: u8 = 1;

impl Knowledge {
    /// Appends the key of this information state: viewer, carried-in numbers,
    /// own unfinished picks and all events, in full. Two situations have the
    /// same key exactly if the viewer has seen the same.
    ///
    /// Keys are comparable within one game and one choice of options. They are
    /// made for all games alike, so a game cannot forget something in them.
    ///
    /// In this order; numbers of several bytes start with the low one:
    ///
    /// - [`KEY_VERSION`]; then the viewer, 0 for the public or the seat plus 1;
    /// - how many numbers were carried in (2 bytes), and each of them (8
    ///   bytes, two's complement);
    /// - the picks, as cards;
    /// - how many events there are (2 bytes), and for each of them: its kind (0 if
    ///   dealt), the seat that decided it, the places it went from and to (1 byte
    ///   each), the action (2 bytes), each 0 for nothing or the number plus 1;
    ///   then its cards.
    ///
    /// Cards are the number of hidden ones, the number of shown ones and each
    /// shown one, 2 bytes each. A card is its [`CardType::index`], its place in
    /// the order of the deck from 0, with nothing added.
    pub fn write_key(&self, out: &mut Vec<u8>) {
        out.push(KEY_VERSION);
        out.push(match self.viewer {
            Viewer::Public => 0,
            Viewer::Seat(seat) => small(Some(seat.index())),
        });
        count(out, self.carried_in.len());
        for value in &self.carried_in {
            out.extend_from_slice(&value.to_le_bytes());
        }
        cards(
            out,
            CardsSeen {
                shown: &self.picks,
                hidden: 0,
            },
        );
        count(out, self.events.len());
        for event in self.events() {
            let head = event.head;
            out.push(match head.kind {
                EventKind::Dealt => 0,
                EventKind::Named(kind) => small(Some(usize::from(kind))),
            });
            out.push(small(head.decided_by.map(|seat| seat.index())));
            out.push(small(head.from.map(|place| place.index())));
            out.push(small(head.to.map(|place| place.index())));
            count(out, head.action.map_or(0, |action| action.index() + 1));
            cards(out, event.cards);
        }
    }

    /// The key as a value of its own. See [`write_key`](Knowledge::write_key).
    pub fn key(&self) -> Vec<u8> {
        let mut key = Vec::new();
        self.write_key(&mut key);
        key
    }
}

/// 0 for nothing, otherwise the number plus 1.
fn small(number: Option<usize>) -> u8 {
    number.map_or(0, |n| u8::try_from(n + 1).expect("at most 254"))
}

fn count(out: &mut Vec<u8>, number: usize) {
    let number = u16::try_from(number).expect("at most 65,535");
    out.extend_from_slice(&number.to_le_bytes());
}

/// Every list is preceded by its length, so no two contents look alike.
fn cards(out: &mut Vec<u8>, seen: CardsSeen<'_>) {
    count(out, seen.hidden);
    count(out, seen.shown.len());
    for card in seen.shown {
        count(out, CardType::index(*card));
    }
}
