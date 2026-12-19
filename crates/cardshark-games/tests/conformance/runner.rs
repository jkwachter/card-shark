//! Compares a game with the lists. Every check stops at the first difference
//! and says it in words.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Debug;

use cardshark_core::cards::CardType;
use cardshark_core::game::{legal_actions, Action, Actor, Game, Mask, Node, Seat};
use cardshark_core::view::{SeatView, Viewer};
use serde_json::Value;

/// What the engine calls its actions.
const WORDS: [&str; 5] = ["fold", "check", "call", "bet", "raise"];

/// The lists for one game, and the words of its paper.
pub struct Paper {
    pub histories: &'static str,
    pub information_sets: &'static str,
    pub scenarios: &'static str,
    /// Published strategies and the value they give. Only Kuhn has one.
    pub value: Option<&'static str>,
    /// What the paper calls each of [`WORDS`].
    pub words: [&'static str; 5],
}

pub type Checked<T = ()> = Result<T, String>;
/// An exact fraction in lowest terms.
type Ratio = (i64, i64);
/// The state, the probability of its cards, and the path to it in words.
type Reached<S> = (S, Ratio, Vec<String>);
/// The seat that acts (1 or 2) and its legal actions in the paper's words.
type Turn = (usize, Vec<(String, Action)>);

/// One action of a list, with the seat and the legal actions it names, if any.
pub struct Step {
    word: String,
    listed: Option<(usize, Vec<String>)>,
}

macro_rules! require {
    ($holds:expr, $($text:tt)+) => {
        if !$holds {
            return Err(format!($($text)+));
        }
    };
}

pub struct Runner<'a, G: Game> {
    pub game: &'a G,
    pub paper: &'a Paper,
}

impl<G: Game> Runner<'_, G> {
    /// The histories, the information sets, the scenarios and the value.
    pub fn all(&self) -> [Checked; 4] {
        let value = self.paper.value.map_or(Ok(()), |file| self.value(file));
        [
            self.histories(),
            self.information_sets(),
            self.scenarios(),
            value,
        ]
    }

    /// All histories: cards, seats, legal actions, probabilities and returns. On
    /// the way, nobody else may act, and nobody sees a hand that is not shown.
    fn histories(&self) -> Checked {
        let mut listed = BTreeSet::new();
        for (i, line) in lines(self.paper.histories).iter().enumerate() {
            let problem = |text| format!("history {}: {text}", i + 1);
            listed.insert(self.history(line).map_err(problem)?);
        }
        let mut endings = 0;
        self.walk(&self.start(), &mut Vec::new(), &mut |path, state| {
            endings += usize::from(self.game.node(state) == Node::Terminal);
            let checked = self
                .only_legal(state)
                .and_then(|()| self.hands(path, state));
            checked.map_err(|text| format!("after '{}': {text}", path.join(" ")))
        })?;
        same("the number of different histories", &endings, &listed.len())
    }

    fn history(&self, line: &Value) -> Checked<String> {
        let whole = std::slice::from_ref(&line["steps"]);
        let rounds = line["rounds"].as_array().map_or(whole, Vec::as_slice);
        let steps = rounds.iter().flat_map(array).map(|step| Step {
            word: text(&step[1]),
            listed: Some((small(&step[0]), words(&step[2]))),
        });
        let (state, chance, path) = self.replay(&cards(line), &steps.collect::<Vec<_>>())?;
        same(
            "the probability of the cards",
            &chance,
            &fraction(&line["chance"]),
        )
        .and_then(|()| self.same_returns(&state, &line["returns"]))
        .map_err(|text| format!("{}: {text}", path.join(" ")))
        .map(|()| path.join(" "))
    }

    /// What each seat can tell apart, neither more nor less, and what it may do.
    fn information_sets(&self) -> Checked {
        let mut listed = BTreeMap::new();
        for line in lines(self.paper.information_sets) {
            let mut seen = vec![format!(
                "seat {} with {} sees",
                line["seat"],
                text(&line["own"])
            )];
            for (i, round) in array(&line["rounds"]).iter().enumerate() {
                seen.extend((i == 1).then(|| text(&line["board"])));
                seen.extend(words(round));
            }
            listed.insert(seen.join(" "), words(&line["legal"]));
        }
        let mut sets: HashMap<Vec<u8>, String> = HashMap::new();
        let mut keys: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        self.walk(&self.start(), &mut Vec::new(), &mut |path, state| {
            if !matches!(self.game.node(state), Node::Decision(_)) {
                return Ok(());
            }
            let (seat, legal) = self.turn(state)?;
            let mut seen = vec![format!("seat {seat} with {} sees", path[seat - 1])];
            seen.extend_from_slice(&path[2..]);
            let seen = seen.join(" ");
            let Some(listed) = listed.get(&seen) else {
                return Err(format!("{seen}: this situation is not in the list"));
            };
            same_legal(&legal, listed).map_err(|text| format!("{seen}: {text}"))?;
            // The papers call a check a call, so the lists do not notice this.
            let answers = matches!(path[path.len() - 1].as_str(), "bet" | "raise");
            for &(_, action) in &legal {
                let name = self.name(Actor::Seat(Seat::new(seat - 1)), action);
                let opens = matches!(name.as_str(), "check" | "bet");
                require!(opens != answers, "{seen}: '{name}' is the wrong word here");
            }
            let key = self.key(state, seat);
            let other = sets.entry(key.clone()).or_insert_with(|| seen.clone());
            require!(
                *other == seen,
                "the seat cannot tell '{other}' from '{seen}'"
            );
            let before = keys.entry(seen).or_insert_with(|| key.clone());
            let path = path.join(" ");
            require!(
                *before == key,
                "{path}: seat {seat} sees something it must not know"
            );
            Ok(())
        })?;
        let missing = listed.keys().find(|&seen| !keys.contains_key(seen));
        missing.map_or(Ok(()), |seen| Err(format!("{seen}: never occurs")))
    }

    fn scenarios(&self) -> Checked {
        for line in lines(self.paper.scenarios) {
            let problem = |found| format!("{} ({}): {found}", text(&line["id"]), line["title"]);
            self.scenario(&line).map_err(problem)?;
        }
        Ok(())
    }

    fn scenario(&self, line: &Value) -> Checked {
        let steps = steps(line);
        let (state, ..) = self.replay(&cards(line), &steps)?;
        let expect = &line["expect"];
        for (key, want) in expect.as_object().expect("an object") {
            match key.as_str() {
                "returns" => self.same_returns(&state, want)?,
                "to_act" => same("the seat to act", &self.turn(&state)?.0, &small(want))?,
                "legal" => same_legal(&self.turn(&state)?.1, &words(want))?,
                "rejected" => words(want)
                    .iter()
                    .try_for_each(|word| self.is_refused(&state, word))?,
                "next_card" => {
                    let listed = want.as_object().expect("an object");
                    let total = listed.values().map(number).sum();
                    let listed: BTreeMap<_, _> = listed
                        .iter()
                        .map(|(card, weight)| (card.clone(), ratio(number(weight), total)))
                        .collect();
                    let next = self.outcomes(&state).into_iter();
                    let next = next.map(|(card, _, p)| (card, p)).collect();
                    same("the next card", &next, &listed)?;
                }
                "first_cards" => {
                    let mut deals = Vec::new();
                    for (first, action, p) in self.outcomes(&state) {
                        let mut next = state;
                        self.act(&mut next, Actor::Chance, action)?;
                        let second = self.outcomes(&next).into_iter();
                        deals.extend(second.map(|(card, _, q)| (times(p, q), first.clone(), card)));
                    }
                    same("the number of deals", &deals.len(), &small(want))?;
                    let even = deals.iter().all(|deal| deal.0 == deals[0].0);
                    require!(even, "not every deal is as likely as {:?}", deals[0]);
                }
                "paid" => {
                    let paid = [self.paid(&state, 0)?, self.paid(&state, 1)?];
                    same("the chips paid", &paid[..], &numbers(want))?;
                }
                "same_for" | "differs_for" => {
                    let mut other = line.clone();
                    other["deal"] = expect["other"].clone();
                    let (other, ..) = self.replay(&cards(&other), &steps)?;
                    let same = self.key(&state, small(want)) == self.key(&other, small(want));
                    require!(
                        same == (key == "same_for"),
                        "seat {want} {} tell this deal from {}",
                        if same { "cannot" } else { "can" },
                        expect["other"]
                    );
                }
                "other" => {}
                _ => return Err(format!("the runner does not know '{key}'")),
            }
        }
        Ok(())
    }

    /// The value for seat 1 when both play the published strategies. Exact, and
    /// computed from the game's own probabilities and returns.
    fn value(&self, file: &str) -> Checked {
        let file: Value = serde_json::from_str(file).expect("valid JSON");
        for profile in array(&file["profiles"]) {
            let mut value = (0, 1);
            for line in array(&profile["histories"]) {
                let (state, mut reach, path) = self.replay(&cards(line), &steps(line))?;
                for (i, word) in path[2..].iter().enumerate() {
                    let before = match i {
                        0 => "start".to_owned(),
                        _ => path[2..2 + i].join(","),
                    };
                    let seat = i % 2;
                    let card = text(&line["deal"][seat]);
                    let bets =
                        &profile["bet_probability"][(seat + 1).to_string()][before.as_str()][&card];
                    let (n, d) = fraction(bets);
                    reach = times(reach, if word == "bet" { (n, d) } else { (d - n, d) });
                }
                let what = format!("the probability of '{}'", path.join(" "));
                same(&what, &reach, &fraction(&line["reach"]))?;
                let (n, d) = times(reach, (self.returns(&state)?[0], 1));
                value = ratio(value.0 * d + n * value.1, value.1 * d);
            }
            let what = format!("the value at gamma {}", profile["gamma"]);
            same(&what, &value, &fraction(&file["value_seat_1"]))?;
        }
        Ok(())
    }

    fn start(&self) -> G::State {
        self.game.start(&[]).expect("nothing is carried in")
    }

    /// Deals these cards whenever the game waits for one, and plays the steps.
    fn replay(&self, cards: &[String], steps: &[Step]) -> Checked<Reached<G::State>> {
        let (mut state, mut chance, mut path) = (self.start(), (1, 1), Vec::new());
        let (mut cards, mut steps) = (cards.iter(), steps.iter());
        loop {
            let at = |text| format!("after '{}': {text}", path.join(" "));
            let (by, action, word) = match self.game.node(&state) {
                Node::Chance => {
                    let Some(card) = cards.next() else { break };
                    let mut outcomes = self.outcomes(&state).into_iter();
                    let found = outcomes.find(|outcome| outcome.0 == *card);
                    let (_, action, p) =
                        found.ok_or_else(|| at(format!("{card} cannot be dealt")))?;
                    chance = times(chance, p);
                    (Actor::Chance, action, card)
                }
                Node::Decision(_) => {
                    let Some(step) = steps.next() else { break };
                    let (seat, legal) = self.turn(&state).map_err(at)?;
                    if let Some((listed_seat, listed)) = &step.listed {
                        same("the seat to act", &seat, listed_seat).map_err(at)?;
                        same_legal(&legal, listed).map_err(at)?;
                    }
                    let found = legal.iter().find(|entry| entry.0 == step.word);
                    let found = found.ok_or_else(|| at(format!("'{}' is not legal", step.word)))?;
                    (Actor::Seat(Seat::new(seat - 1)), found.1, &step.word)
                }
                Node::Terminal => break,
            };
            self.act(&mut state, by, action).map_err(at)?;
            path.push(word.clone());
        }
        let left = steps.next().map(|step| &step.word).or(cards.next());
        match left {
            None => Ok((state, chance, path)),
            Some(left) => Err(format!("{path:?}: the game does not wait for '{left}'")),
        }
    }

    /// Visits every state below this one.
    fn walk(
        &self,
        state: &G::State,
        path: &mut Vec<String>,
        visit: &mut dyn FnMut(&[String], &G::State) -> Checked,
    ) -> Checked {
        visit(path, state)?;
        let next: Vec<(Actor, String, Action)> = match self.game.node(state) {
            Node::Terminal => return Ok(()),
            Node::Chance => {
                let outcomes = self.outcomes(state).into_iter();
                outcomes
                    .map(|(card, a, _)| (Actor::Chance, card, a))
                    .collect()
            }
            Node::Decision(_) => {
                let (seat, legal) = self.turn(state)?;
                let by = Actor::Seat(Seat::new(seat - 1));
                legal.into_iter().map(|(word, a)| (by, word, a)).collect()
            }
        };
        for (by, word, action) in next {
            let mut after = *state;
            self.act(&mut after, by, action)?;
            path.push(word);
            self.walk(&after, path, visit)?;
            path.pop();
        }
        Ok(())
    }

    fn act(&self, state: &mut G::State, by: Actor, action: Action) -> Checked {
        let done = self.game.apply(state, by, action);
        let refused = |_| format!("'{}' is listed and refused", self.name(by, action));
        done.map(drop).map_err(refused)
    }

    fn name(&self, by: Actor, action: Action) -> String {
        let mut name = String::new();
        self.game.action_name(by, action, &mut name);
        name
    }

    /// The paper's word for an action. Two engine words can share one.
    fn word(&self, by: Actor, action: Action) -> Checked<&'static str> {
        let name = self.name(by, action);
        let found = WORDS.iter().position(|&word| word == name);
        let word = found.map(|i| self.paper.words[i]);
        word.ok_or(format!("the papers have no '{name}'"))
    }

    /// The papers name no suits; the lists call them a and b.
    fn card(&self, card: CardType) -> String {
        let code = self.game.deck().label(card).code();
        code.replace('h', "a").replace('s', "b")
    }

    /// Every card that can come next, with its probability.
    fn outcomes(&self, state: &G::State) -> Vec<(String, Action, Ratio)> {
        let mut found = Vec::new();
        self.game
            .outcomes(state, |action, weight| found.push((action, weight)));
        let total = found.iter().map(|entry| i64::from(entry.1)).sum();
        let deck = self.game.deck();
        let in_words = |(action, weight): (Action, u32)| {
            let card = deck.card_type(action.index()).expect("a card of the deck");
            (self.card(card), action, ratio(weight.into(), total))
        };
        found.into_iter().map(in_words).collect()
    }

    fn turn(&self, state: &G::State) -> Checked<Turn> {
        let Node::Decision(seats) = self.game.node(state) else {
            return Err("nobody may act".to_owned());
        };
        let mut seats = seats.iter();
        let (Some(seat), None) = (seats.next(), seats.next()) else {
            return Err("several seats act at once".to_owned());
        };
        let (mut view, mut mask) = (SeatView::new(), Mask::new());
        view.fill(self.game, state, Viewer::Seat(seat));
        legal_actions(self.game, &view, &mut mask);
        let mut legal: Vec<(String, Action)> = Vec::new();
        for action in mask.iter() {
            let word = self.word(Actor::Seat(seat), action)?;
            legal.push((word.to_owned(), action));
        }
        legal.sort();
        Ok((seat.index() + 1, legal))
    }

    fn returns(&self, state: &G::State) -> Checked<[i64; 2]> {
        let over = self.game.node(state) == Node::Terminal;
        require!(over, "the hand is not over");
        let mut returns = [0; 2];
        self.game.returns(state, &mut returns);
        Ok(returns)
    }

    fn same_returns(&self, state: &G::State, listed: &Value) -> Checked {
        same("the returns", &self.returns(state)?[..], &numbers(listed))
    }

    /// Every action with this word is refused for both seats and changes nothing.
    fn is_refused(&self, state: &G::State, word: &str) -> Checked {
        let mut tried = 0;
        for action in (0..self.game.action_count()).map(Action::new) {
            for seat in [1, 2] {
                let by = Actor::Seat(Seat::new(seat - 1));
                if self.word(by, action)? != word {
                    continue;
                }
                self.refuses(state, seat, action)?;
                tried += 1;
            }
        }
        require!(tried > 0, "the game has no action for '{word}'");
        Ok(())
    }

    fn refuses(&self, state: &G::State, seat: usize, action: Action) -> Checked {
        let by = Actor::Seat(Seat::new(seat - 1));
        let name = self.name(by, action);
        let mut after = *state;
        let refused = self.game.apply(&mut after, by, action).is_err();
        require!(refused, "seat {seat} may {name}, which the list forbids");
        require!(after == *state, "the refused '{name}' changed the state");
        Ok(())
    }

    /// Neither seat can do anything but what [`turn`](Runner::turn) offers.
    fn only_legal(&self, state: &G::State) -> Checked {
        let (acts, legal) = match self.game.node(state) {
            Node::Decision(_) => self.turn(state)?,
            _ => (0, Vec::new()),
        };
        for action in (0..self.game.action_count()).map(Action::new) {
            for seat in [1, 2] {
                if seat != acts || legal.iter().all(|entry| entry.1 != action) {
                    self.refuses(state, seat, action)?;
                }
            }
        }
        Ok(())
    }

    /// Southey et al.: both hands are shown at the end, but not if somebody has
    /// folded. Kuhn does not say it; for his game it is our choice.
    fn hands(&self, path: &[String], state: &G::State) -> Checked {
        let last: Vec<&str> = path.iter().rev().take(2).map(String::as_str).collect();
        let folded = matches!(last[..], ["fold", _] | ["pass", "bet"]);
        let shown = self.game.node(state) == Node::Terminal && !folded;
        let seats = [0, 1].map(|seat| Viewer::Seat(Seat::new(seat)));
        let viewers = [
            ("seat 1", seats[0]),
            ("seat 2", seats[1]),
            ("a spectator", Viewer::Public),
        ];
        for (who, viewer) in viewers {
            let mut view = SeatView::new();
            view.fill(self.game, state, viewer);
            let known = view.knowledge();
            let told = known.events().flat_map(|event| event.cards.shown);
            let told: Vec<String> = told.map(|&card| self.card(card)).collect();
            let lies = known.places().flat_map(|place| place.shown);
            let lies: Vec<String> = lies.map(|&card| self.card(card)).collect();
            for (i, hand) in path.iter().take(2).enumerate() {
                let sees = [told.contains(hand), lies.contains(hand)];
                let what = format!("{who} is told, and sees, the hand of seat {}", i + 1);
                let due = shown || viewer == seats[i];
                require!(sees == [due; 2], "{what}: {sees:?}, not {due}");
            }
        }
        Ok(())
    }

    /// What a seat has paid so far. A game does not say it, but it shows: it is
    /// the least that the seat can still lose, and also the least it can win if
    /// the other seat does not give up. A last pass in Kuhn's game can mean either,
    /// so a win after it does not count.
    fn paid(&self, state: &G::State, seat: usize) -> Checked<i64> {
        let (mut least, mut path) = (i64::MAX, Vec::new());
        self.walk(state, &mut path, &mut |path, state| {
            if self.game.node(state) == Node::Terminal {
                let won = self.returns(state)?[seat];
                let shown = !matches!(path.last().map(String::as_str), Some("fold" | "pass"));
                if won < 0 || (won > 0 && shown) {
                    least = least.min(won.abs());
                }
            }
            Ok(())
        })?;
        Ok(least)
    }

    fn key(&self, state: &G::State, seat: usize) -> Vec<u8> {
        let mut view = SeatView::new();
        view.fill(self.game, state, Viewer::Seat(Seat::new(seat - 1)));
        view.knowledge().key()
    }
}

fn same<T: PartialEq + Debug + ?Sized>(what: &str, game: &T, list: &T) -> Checked {
    require!(
        game == list,
        "{what}: {game:?} in the game, {list:?} in the list"
    );
    Ok(())
}

/// Compares as sets. The order of legal actions means nothing.
fn same_legal(legal: &[(String, Action)], listed: &[String]) -> Checked {
    let legal: Vec<&String> = legal.iter().map(|entry| &entry.0).collect();
    let mut listed: Vec<&String> = listed.iter().collect();
    listed.sort();
    same("the legal actions", &legal, &listed)
}

pub fn lines(file: &str) -> Vec<Value> {
    let parse = |line| serde_json::from_str(line).expect("a line of valid JSON");
    file.lines().map(parse).collect()
}

/// The private cards and the board, as far as the line names them.
fn cards(line: &Value) -> Vec<String> {
    let deal = line["deal"].as_array().into_iter().flatten();
    let cards = deal.chain(line.get("board"));
    cards.take_while(|card| !card.is_null()).map(text).collect()
}

/// The actions of a scenario. It says itself what must hold at the end.
fn steps(line: &Value) -> Vec<Step> {
    let step = |word| Step { word, listed: None };
    words(&line["actions"]).into_iter().map(step).collect()
}

fn array(value: &Value) -> &[Value] {
    value.as_array().expect("a list")
}

fn text(value: &Value) -> String {
    value.as_str().expect("a text").to_owned()
}

fn words(value: &Value) -> Vec<String> {
    array(value).iter().map(text).collect()
}

fn number(value: &Value) -> i64 {
    value.as_i64().expect("a whole number")
}

fn numbers(value: &Value) -> Vec<i64> {
    array(value).iter().map(number).collect()
}

/// A seat, counted from 1, or another small number.
fn small(value: &Value) -> usize {
    usize::try_from(number(value)).expect("a small number")
}

fn fraction(value: &Value) -> Ratio {
    let text = text(value);
    let (n, d) = text.split_once('/').unwrap_or((&text, "1"));
    ratio(n.parse().expect("a number"), d.parse().expect("a number"))
}

fn ratio(n: i64, d: i64) -> Ratio {
    let (mut a, mut b) = (n.abs(), d);
    while b > 0 {
        (a, b) = (b, a % b);
    }
    (n / a, d / a)
}

fn times(a: Ratio, b: Ratio) -> Ratio {
    ratio(a.0 * b.0, a.1 * b.1)
}
