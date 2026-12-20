//! Three-player Kuhn poker against lists that were written from the paper, by a
//! program that shares nothing with this library, before its rules were built:
//! Szafron, Gibson and Sturtevant, "A Parameterized Family of Equilibrium
//! Profiles for Three-Player Kuhn Poker" (2013), section 2.
//!
//! `conformance/data/kuhn3_FORMAT.md` explains the lists and names our own
//! choices. Never change a list so that a game passes: the paper decides. Its
//! text does, because Figure 1 has a wrong payoff at the leaf `c43`.

use std::collections::{BTreeMap, BTreeSet};

use cardshark_core::cards::CardType;
use cardshark_core::game::{legal_actions, Action, Actor, Game, Mask, Node, Seat};
use cardshark_core::variant::{Payoff, Value as Setting, Variant, VariantError};
use cardshark_core::view::{Knowledge, SeatView, Viewer};
use cardshark_games::small_poker::{kuhn, metadata, SmallPoker};
use serde_json::{json, Value};

const HISTORIES: &str = include_str!("../conformance/data/kuhn3_histories.jsonl");
const INFORMATION_SETS: &str = include_str!("../conformance/data/kuhn3_information_sets.jsonl");
const VALUES: &str = include_str!("../conformance/data/kuhn3_values.jsonl");
const VARIANTS: &str = include_str!("../conformance/data/kuhn3_variants.jsonl");

const SEATS: [usize; 3] = [0, 1, 2];

/// What a walk through all states of a game finds.
struct Walk<'a, G: Game> {
    game: &'a G,
    histories: Vec<Value>,
    situations: BTreeSet<String>,
    /// For what a viewer may know, in words: its view and its key.
    known: BTreeMap<String, (Knowledge, Vec<u8>)>,
}

/// How a state was reached: the cards, how many deals are as likely as this one,
/// and the steps as in the list of histories.
#[derive(Clone, Default)]
struct Path {
    deal: Vec<String>,
    deals: usize,
    steps: Vec<Value>,
}

impl Path {
    fn actions(&self) -> Vec<&str> {
        self.steps.iter().map(|step| text(&step[1])).collect()
    }
}

impl<G: Game> Walk<'_, G> {
    fn visit(&mut self, state: &G::State, path: &Path) {
        let shown = self.check_views(state, path);
        let node = self.game.node(state);
        assert!(shown.is_empty() || node == Node::Terminal, "shown early");
        let mut legal = Vec::new();
        match node {
            Node::Chance => {
                let mut next = Vec::new();
                self.game
                    .outcomes(state, |card, weight| next.push((card, weight)));
                assert!(next.iter().all(|card| card.1 == next[0].1), "uneven deal");
                for &(action, _) in &next {
                    let mut after = path.clone();
                    let card = self.game.deck().card_type(action.index()).unwrap();
                    after.deal.push(self.code(card));
                    after.deals = path.deals.max(1) * next.len();
                    self.visit(&self.after(state, Actor::Chance, action), &after);
                }
            }
            Node::Decision(seats) => {
                let seats: Vec<Seat> = seats.iter().collect();
                assert_eq!(seats.len(), 1, "one seat after the other: {seats:?}");
                let seat = seats[0];
                let mut mask = Mask::new();
                legal_actions(self.game, &self.view(state, Viewer::Seat(seat)), &mut mask);
                legal = mask.iter().map(|action| (seat, action)).collect();
                let mut words: Vec<_> = legal.iter().map(|&(by, a)| self.word(by, a)).collect();
                words.sort();
                let (number, own) = (seat.index() + 1, &path.deal[seat.index()]);
                let seen = path.actions();
                let situation =
                    json!({"seat": number, "own": own, "actions": seen, "legal": words});
                self.situations.insert(situation.to_string());
                for &(by, action) in &legal {
                    let mut after = path.clone();
                    after
                        .steps
                        .push(json!([number, self.word(by, action), words]));
                    self.visit(&self.after(state, Actor::Seat(by), action), &after);
                }
            }
            Node::Terminal => {
                let mut returns = [0; 3];
                self.game.returns(state, &mut returns);
                self.histories.push(json!({
                    "deal": path.deal, "chance": format!("1/{}", path.deals), "steps": path.steps,
                    "end": if shown.is_empty() { "no_call" } else { "showdown" },
                    "shown": shown, "returns": returns,
                }));
            }
        }
        for seat in SEATS.map(Seat::new) {
            for action in (0..self.game.action_count()).map(Action::new) {
                if !legal.contains(&(seat, action)) {
                    let mut after = *state;
                    let refused = self.game.apply(&mut after, Actor::Seat(seat), action);
                    let word = self.word(seat, action);
                    let path = path.actions();
                    assert!(refused.is_err(), "{path:?}: {seat:?} may {word}");
                    assert_eq!(after, *state, "{path:?}: refusing {word} changed the state");
                }
            }
        }
    }

    /// Every viewer sees its own card and those of the seats that show, no other
    /// one. Whatever else a view tells may depend on nothing but that, the
    /// actions and how many cards are dealt. Returns the seats that show.
    fn check_views(&mut self, state: &G::State, path: &Path) -> Vec<usize> {
        let (deal, actions) = (&path.deal, path.actions());
        let [open, _] = self.cards(self.view(state, Viewer::Public).knowledge());
        let shown: Vec<_> = (0..deal.len())
            .filter(|&i| open.contains(&deal[i]))
            .collect();
        let seats = SEATS.map(|i| Viewer::Seat(Seat::new(i)));
        for (viewer, own) in [(Viewer::Public, None)]
            .into_iter()
            .chain(seats.into_iter().zip(SEATS.map(Some)))
        {
            let hands = shown
                .iter()
                .copied()
                .chain(own.filter(|&own| own < deal.len()));
            let hands: BTreeMap<_, _> = hands.map(|i| (i, &deal[i])).collect();
            let words = format!(
                "{viewer:?}, {} cards dealt, {actions:?}, sees {hands:?}, shown {shown:?}",
                deal.len()
            );
            let may_see: BTreeSet<_> = hands.values().map(|&card| card.clone()).collect();
            let view = self.view(state, viewer);
            let known = view.knowledge();
            assert_eq!(self.cards(known), [may_see.clone(), may_see], "{words}");
            let now = (known.clone(), known.key());
            let before = self
                .known
                .entry(words.clone())
                .or_insert_with(|| now.clone());
            assert!(*before == now, "{words}: the view tells more than that");
        }
        shown.iter().map(|i| i + 1).collect()
    }

    /// The cards that a viewer sees lying somewhere, and those it was told of.
    fn cards(&self, known: &Knowledge) -> [BTreeSet<String>; 2] {
        let lie = known.places().flat_map(|place| place.shown);
        let told = known.events().flat_map(|event| event.cards.shown);
        [
            lie.map(|&card| self.code(card)).collect(),
            told.map(|&card| self.code(card)).collect(),
        ]
    }

    fn view(&self, state: &G::State, viewer: Viewer) -> SeatView {
        let mut view = SeatView::new();
        view.fill(self.game, state, viewer);
        view
    }

    fn after(&self, state: &G::State, by: Actor, action: Action) -> G::State {
        let mut after = *state;
        let done = self.game.apply(&mut after, by, action);
        assert!(
            done.is_ok(),
            "{by:?} may not do {action:?}, which is offered"
        );
        after
    }

    fn code(&self, card: CardType) -> String {
        self.game.deck().label(card).code().to_owned()
    }

    fn word(&self, by: Seat, action: Action) -> String {
        let mut word = String::new();
        self.game.action_name(Actor::Seat(by), action, &mut word);
        word
    }
}

fn assert_agrees(game: &impl Game) {
    assert_eq!(game.seats(), 3);
    let mut walk = Walk {
        game,
        histories: vec![],
        situations: BTreeSet::new(),
        known: BTreeMap::new(),
    };
    walk.visit(&game.start(&[]).unwrap(), &Path::default());

    let found = walk.histories.iter().map(Value::to_string).collect();
    assert_same(&found, HISTORIES, 312);
    assert_same(&walk.situations, INFORMATION_SETS, 48);
    let keys: BTreeSet<_> = walk.known.values().map(|known| &known.1).collect();
    assert_eq!(keys.len(), walk.known.len(), "a key for two situations");
    for profile in lines(VALUES) {
        let listed = [0, 1, 2].map(|i| fraction(&profile["payoffs"][i]));
        assert_eq!(
            payoffs(&walk.histories, &profile),
            listed,
            "{}",
            profile["profile"]
        );
    }
}

fn assert_same(found: &BTreeSet<String>, list: &str, size: usize) {
    let mut listed = lines(list);
    for line in &mut listed {
        let steps = line.get_mut("steps").and_then(Value::as_array_mut);
        for step in steps.into_iter().flatten() {
            sort(&mut step[2]);
        }
        if let Some(legal) = line.get_mut("legal") {
            sort(legal);
        }
    }
    let listed: BTreeSet<_> = listed.iter().map(Value::to_string).collect();
    assert_eq!(listed.len(), size);
    assert_eq!(found.difference(&listed).next(), None, "not in the list");
    assert_eq!(
        listed.difference(found).next(),
        None,
        "never happens in the game"
    );
}

/// What each seat wins on average if all play this profile. Exact.
fn payoffs(histories: &[Value], profile: &Value) -> [Fraction; 3] {
    let mut sums = [(0, 1); 3];
    for history in histories {
        let (mut reach, mut before) = (fraction(&history["chance"]), String::new());
        for step in history["steps"].as_array().unwrap() {
            let seat = step[0].to_string();
            let mut situations = profile["situations"][&seat].as_array().unwrap().iter();
            let situation = situations.position(|s| *s == before.as_str()).unwrap();
            let card = text(&history["deal"][seat.parse::<usize>().unwrap() - 1]);
            let (n, d) = fraction(&profile["bet_or_call"][&seat][card][situation]);
            let (letter, chance) = match text(&step[1]) {
                "check" => ('K', (d - n, d)),
                "bet" => ('B', (n, d)),
                "fold" => ('F', (d - n, d)),
                "call" => ('C', (n, d)),
                other => panic!("{other:?} in a game without raises"),
            };
            before.push(letter);
            reach = lowest(reach.0 * chance.0, reach.1 * chance.1);
        }
        for (i, sum) in sums.iter_mut().enumerate() {
            let won = reach.0 * i128::from(history["returns"][i].as_i64().unwrap());
            *sum = lowest(sum.0 * reach.1 + won * sum.1, sum.1 * reach.1);
        }
    }
    sums
}

/// In lowest terms.
type Fraction = (i128, i128);

fn lowest(n: i128, d: i128) -> Fraction {
    let (mut a, mut b) = (n.abs(), d);
    while b > 0 {
        (a, b) = (b, a % b);
    }
    (n / a, d / a)
}

fn fraction(value: &Value) -> Fraction {
    let (n, d) = text(value).split_once('/').unwrap_or((text(value), "1"));
    (n.parse().unwrap(), d.parse().unwrap())
}

fn lines(file: &str) -> Vec<Value> {
    file.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

/// The order of legal actions means nothing.
fn sort(words: &mut Value) {
    let words = words.as_array_mut().unwrap();
    words.sort_by_key(Value::to_string);
}

fn variant(line: &Value) -> Result<Variant, VariantError> {
    let options = line["options"].as_object().unwrap().iter();
    let options = options.map(|(name, n)| (name.as_str(), Setting::Number(n.as_i64().unwrap())));
    kuhn().variant(&options.collect::<Vec<_>>())
}

#[test]
fn three_player_kuhn_agrees_with_the_paper() {
    let variant = variant(&lines(VARIANTS)[0]).unwrap();
    assert_agrees(&SmallPoker::new(&variant));
}

#[test]
fn kuhn_takes_and_refuses_players_and_ranks_as_listed() {
    let (mut taken, mut refused) = (0, 0);
    for line in lines(VARIANTS) {
        let variant = variant(&line);
        if line["playable"] == false {
            let message = variant.expect_err(&line["options"].to_string()).to_string();
            let names = line["message_names"].as_array().unwrap();
            assert!(
                names.iter().all(|name| message.contains(text(name))),
                "{message}"
            );
            refused += 1;
            continue;
        }
        let variant = variant.unwrap();
        let game = SmallPoker::new(&variant);
        let deck = game.deck();
        let cards = deck
            .card_types()
            .map(|card| (deck.label(card).code().to_owned(), deck.copies(card).into()));
        let about = metadata(&variant);
        assert_eq!(about.payoff, Payoff::ZeroSum);
        let bounds: Vec<_> = about
            .return_bounds
            .iter()
            .map(|seat| [*seat.start(), *seat.end()])
            .collect();
        let found = json!({
            "seats": about.seats, "cards": Value::Object(cards.collect()), "returns": bounds,
            "units_per_chip": about.return_scale, "most_decisions": about.most_decisions,
            "most_legal_actions": about.most_legal_actions, "most_chance_actions": about.most_chance_actions,
        });
        for (what, value) in found.as_object().unwrap() {
            assert_eq!(*value, line[what], "{what}");
        }
        taken += 1;
    }
    assert_eq!((taken, refused), (1, 4));
}
