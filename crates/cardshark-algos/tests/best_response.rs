//! Task 6 (exact best response, NashConv, exploitability) against figures
//! written without OpenSpiel's best-response code (Data's exact fractions;
//! three-player Kuhn in fractions from the conformance lists alone), against
//! 9a's OpenSpiel figures, and against all pure strategies on a Kuhn with
//! unequal chance weights.

use cardshark_algos::best_response::*;
use cardshark_algos::cfr::solve;
use cardshark_algos::policy::{Algorithm, PolicyError, TabularPolicy};
use cardshark_core::cards::Deck;
use cardshark_core::game::*;
use cardshark_core::tree::{NodeId, NodeKind, TreeHandle};
use cardshark_core::variant::{Value, Variant};
use cardshark_core::view::{Knowledge, SeatView, ViewWriter, Viewer};
use cardshark_games::small_poker::{kuhn, leduc, metadata, SmallPoker, State};
use serde_json::Value as Json;

fn variant(game: &str) -> Variant {
    match game {
        "kuhn3" => kuhn()
            .variant(&[("players", Value::Number(3)), ("ranks", Value::Number(4))])
            .unwrap(),
        "kuhn" => kuhn().default_variant(),
        _ => leduc().default_variant(),
    }
}

fn tree(game: &str) -> TreeHandle {
    let variant = variant(game);
    let game = SmallPoker::new(&variant);
    TreeHandle::build(&game, variant.clone(), metadata(&variant), &[], 1_000_000).unwrap()
}

/// One action at every information state, chosen from its legal actions.
fn pure(tree: &TreeHandle, pick: impl Fn(&[Action]) -> Action) -> TabularPolicy {
    let width = tree.action_count();
    let mut probs = vec![0.0; tree.info_state_count() * width];
    for i in 0..tree.info_state_count() {
        let action = pick(tree.info_state_actions(u32::try_from(i).unwrap()));
        probs[i * width + action.index()] = 1.0;
    }
    TabularPolicy::new(tree, probs).unwrap()
}

/// Uniform, "always fold" (OpenSpiel's first action: fold, else check) and
/// "always bet" (the last action: raise or bet, else call).
fn policies(tree: &TreeHandle) -> [(&'static str, TabularPolicy); 3] {
    let first = |legal: &[Action]| *legal.iter().min().unwrap();
    let last = |legal: &[Action]| *legal.iter().max().unwrap();
    [
        ("uniform", TabularPolicy::uniform(tree)),
        ("first_action", pure(tree, first)),
        ("last_action", pure(tree, last)),
    ]
}

/// Within 1e-9: Data's and RL B's fractions are exact, 9a's figures carry 12
/// significant digits (its limit is 1e-6).
fn near(ours: f64, theirs: f64, what: &str) {
    assert!(
        (ours - theirs).abs() <= 1e-9,
        "{what}: ours {ours}, reference {theirs}"
    );
}

/// 9a's fixed policies of `game` (`kuhn`, `kuhn3` or `leduc`).
fn openspiel(game: &str) -> Json {
    let file: Json = serde_json::from_str(include_str!("data/openspiel-2.0.2.json")).unwrap();
    file["games"][game]["policies"].clone()
}

/// Essential (charter: the reference values). Data's exact fractions
/// (`data-analyst/shared/2026-12-21_data04-reference-values.md`, JSON sha256
/// `c687a14c…`): seat 0's policy value, each seat's response value, NashConv
/// and exploitability. 9a's OpenSpiel 2.0.2 NashConv and exploitability for
/// the same policies. Only it catches: exploitability not halved; the seat's
/// own reach in the weights (it matters only where that reach is 0, as in Leduc).
#[test]
fn values_equal_data_and_openspiel() {
    let data: [(&str, [f64; 4]); 6] = [
        ("kuhn uniform", [1. / 8., 1. / 2., 5. / 12., 11. / 12.]),
        ("kuhn first_action", [0., 1., 1., 2.]),
        ("kuhn last_action", [0., 1. / 3., 1. / 3., 2. / 3.]),
        (
            "leduc uniform",
            [-5. / 64., 167. / 80., 383. / 144., 1709. / 360.],
        ),
        ("leduc first_action", [0., 1., 1., 2.]),
        ("leduc last_action", [0., 71. / 30., 71. / 30., 71. / 15.]),
    ];
    for game in ["kuhn", "leduc"] {
        let tree = tree(game);
        for (name, policy) in policies(&tree) {
            let what = format!("{game} {name}");
            let conv = nash_conv(&tree, &policy).unwrap();
            let theirs = &openspiel(game)[name];
            near(conv.value, theirs["nash_conv"].as_f64().unwrap(), &what);
            let (_, [value, br0, br1, nc]) = data.iter().find(|(w, _)| *w == what).unwrap();
            let exploit = exploitability(&tree, &policy).unwrap().value;
            near(exploit, theirs["exploitability"].as_f64().unwrap(), &what);
            near(
                policy_values(&tree, &policy).unwrap()[0].value,
                *value,
                &what,
            );
            for (seat, br) in [(0, br0), (1, br1)] {
                let response = best_response(&tree, &policy, Seat::new(seat)).unwrap();
                near(response.response_value.value, *br, &what);
            }
            near(conv.value, *nc, &what);
            near(exploit, nc / 2.0, &what);
        }
    }
}

/// Each information state's seat, own card (J, Q, K, A by card type) and
/// actions so far in the conformance lists' letters: K check, B bet, F fold, C call.
fn situations(tree: &TreeHandle) -> Vec<(usize, char, String)> {
    let mut out = vec![(0, ' ', String::new()); tree.info_state_count()];
    let mut stack = vec![(0, String::new(), String::new())];
    while let Some((node, cards, seen)) = stack.pop() {
        let edges = tree.children(node).iter().zip(tree.actions(node));
        let NodeKind::Decision(seat) = tree.kind(node) else {
            let deal = |a: &Action| format!("{cards}{}", &"JQKA"[a.index()..=a.index()]);
            stack.extend(edges.map(|(&c, a)| (c, deal(a), seen.clone())));
            continue;
        };
        let i = tree.info_state_index(node, seat).unwrap() as usize;
        out[i] = (
            seat.index(),
            cards.as_bytes()[seat.index()] as char,
            seen.clone(),
        );
        let next = |a: &Action| format!("{seen}{}", ['F', 'K', 'C', 'B', 'B'][a.index()]);
        stack.extend(edges.map(|(&c, a)| (c, cards.clone(), next(a))));
    }
    out
}

fn fraction(text: &str) -> f64 {
    match text.split_once('/') {
        Some((n, d)) => n.parse::<f64>().unwrap() / d.parse::<f64>().unwrap(),
        None => text.parse().unwrap(),
    }
}

/// Essential (charter: three-player Kuhn, the exact NashConv of uniform play
/// and of `every_action`; Szafron's equilibrium at 0). The profiles and policy
/// values are the conformance lists' (`kuhn3_values.jsonl`); the NashConvs were
/// computed in fractions from `kuhn3_histories.jsonl` alone over all 2^16 pure
/// strategies of each seat (RL B's script, to be confirmed by the Auditor):
/// 33/16 (9a's 2.0625), 49904725/34588806 and 0. Also 9a's always-fold and
/// always-bet. Only it catches NashConv summed over two seats.
#[test]
fn three_player_kuhn_has_its_exact_nash_conv() {
    let lines = include_str!("../../cardshark-games/tests/conformance/data/kuhn3_values.jsonl");
    let tree = tree("kuhn3");
    let at = situations(&tree);
    for (name, policy) in policies(&tree) {
        let theirs = openspiel("kuhn3")[name]["nash_conv"].as_f64().unwrap();
        near(nash_conv(&tree, &policy).unwrap().value, theirs, name);
    }
    for line in lines.lines() {
        let profile: Json = serde_json::from_str(line).unwrap();
        let mut probs = vec![0.0; tree.info_state_count() * 5];
        for (i, (seat, card, seen)) in at.iter().enumerate() {
            let seat = (seat + 1).to_string();
            let k = profile["situations"][&seat]
                .as_array()
                .unwrap()
                .iter()
                .position(|s| s == seen.as_str());
            let p = fraction(
                profile["bet_or_call"][&seat][card.to_string()][k.unwrap()]
                    .as_str()
                    .unwrap(),
            );
            let facing_bet = tree.info_state_actions(u32::try_from(i).unwrap())[0].index() == 0;
            let (no, yes) = if facing_bet { (0, 2) } else { (1, 3) };
            (probs[i * 5 + no], probs[i * 5 + yes]) = (1.0 - p, p);
        }
        let policy = TabularPolicy::new(&tree, probs).unwrap();
        let name = profile["profile"].as_str().unwrap();
        for (ours, theirs) in policy_values(&tree, &policy)
            .unwrap()
            .iter()
            .zip(profile["payoffs"].as_array().unwrap())
        {
            near(ours.value, fraction(theirs.as_str().unwrap()), name);
        }
        let conv = if name == "equilibrium" {
            0.0
        } else {
            49904725. / 34588806.
        };
        near(nash_conv(&tree, &policy).unwrap().value, conv, name);
    }
}

/// Kuhn whose chance outcomes come in reverse order, the i-th with its weight
/// times i (the Auditor's `Reordered`, AUD-12), as in task 7's tests.
struct Weighted(SmallPoker);

impl Game for Weighted {
    type State = State;
    type Undo = State;
    fn deck(&self) -> &Deck {
        self.0.deck()
    }
    fn seats(&self) -> usize {
        self.0.seats()
    }
    fn action_count(&self) -> usize {
        self.0.action_count()
    }
    fn names(&self) -> &Names {
        self.0.names()
    }
    fn start(&self, carried: &[i64]) -> Result<State, CarriedInError> {
        self.0.start(carried)
    }
    fn node(&self, state: &State) -> Node {
        self.0.node(state)
    }
    fn outcomes(&self, state: &State, mut each: impl FnMut(Action, u32)) {
        let mut all = vec![];
        self.0
            .outcomes(state, |action, weight| all.push((action, weight)));
        for (i, (action, weight)) in (1..).zip(all.into_iter().rev()) {
            each(action, weight * i);
        }
    }
    fn apply(&self, state: &mut State, by: Actor, action: Action) -> Result<State, Illegal> {
        self.0.apply(state, by, action)
    }
    fn undo(&self, state: &mut State, undo: State) {
        self.0.undo(state, undo);
    }
    fn returns(&self, state: &State, out: &mut [i64]) {
        self.0.returns(state, out);
    }
    fn view(&self, state: &State, viewer: Viewer, out: &mut ViewWriter<'_>) {
        self.0.view(state, viewer, out);
    }
    fn facts(&self, known: &Knowledge, out: &mut Vec<i64>) {
        self.0.facts(known, out);
    }
    fn mask(&self, view: &SeatView, out: &mut Mask) {
        self.0.mask(view, out);
    }
    fn action_name(&self, by: Actor, action: Action, out: &mut String) {
        self.0.action_name(by, action, out);
    }
}

/// The value of `probs` for `seat` by walking the whole tree.
fn value(tree: &TreeHandle, probs: &[f64], node: NodeId, seat: usize) -> f64 {
    let kids = tree.children(node).iter();
    match tree.kind(node) {
        NodeKind::Terminal => {
            tree.returns(node)[seat] as f64 / f64::from(tree.metadata().return_scale)
        }
        NodeKind::Chance => {
            let total = tree.total_weight(node) as f64;
            kids.zip(tree.weights(node))
                .map(|(&c, &w)| f64::from(w) / total * value(tree, probs, c, seat))
                .sum()
        }
        NodeKind::Decision(actor) => {
            let base = tree.info_state_index(node, actor).unwrap() as usize * tree.action_count();
            kids.zip(tree.actions(node))
                .map(|(&c, a)| probs[base + a.index()] * value(tree, probs, c, seat))
                .sum()
        }
    }
}

/// `probs` with the rows of `seat` replaced by the pure strategy `choice`.
fn with(tree: &TreeHandle, probs: &[f64], seat: usize, choice: impl Fn(u32) -> Action) -> Vec<f64> {
    let (mut probs, width) = (probs.to_vec(), tree.action_count());
    for i in tree.info_states_of(Seat::new(seat)) {
        let row = &mut probs[i as usize * width..(i as usize + 1) * width];
        row.fill(0.0);
        row[choice(i).index()] = 1.0;
    }
    probs
}

/// Essential (charter: one game with unequal chance weights; the Auditor's
/// certificate). On Kuhn with unequal chance weights and two units to a chip,
/// for each seat and policy: the response value is the best of all 64 pure
/// strategies; the returned actions, played, give that value; the gain is it
/// less the policy's value. Where nobody else can lead (seat 1 facing a bet that
/// always-fold never makes) every action is worth 0, and the lowest, fold, is
/// taken. Only it
/// catches: chance as 1/(number of outcomes); returns not divided by
/// `return_scale`; ties not to the lowest action; no action where the response
/// never goes.
#[test]
fn response_is_the_best_pure_strategy_under_unequal_weights() {
    let variant = kuhn().default_variant();
    let mut chips = metadata(&variant);
    chips.return_scale = 2; // the returns count half chips, so values halve
    let game = Weighted(SmallPoker::new(&variant));
    let tree = TreeHandle::build(&game, variant.clone(), chips, &[], 1_000_000).unwrap();
    assert!(tree.weights(0).windows(2).any(|w| w[0] != w[1]));
    for (name, policy) in policies(&tree) {
        for seat in 0..2 {
            let states = tree.info_states_of(Seat::new(seat));
            let mut best = f64::NEG_INFINITY;
            for code in 0..64_u32 {
                let pick =
                    |i: u32| tree.info_state_actions(i)[(code >> (i - states.start)) as usize & 1];
                best = best.max(value(
                    &tree,
                    &with(&tree, policy.probs(), seat, pick),
                    0,
                    seat,
                ));
            }
            let response = best_response(&tree, &policy, Seat::new(seat)).unwrap();
            let actions = &response.actions;
            assert!(actions
                .iter()
                .enumerate()
                .all(|(i, a)| a.is_some() == states.contains(&(i as u32))));
            let played = with(&tree, policy.probs(), seat, |i| {
                actions[i as usize].unwrap()
            });
            for v in [best, value(&tree, &played, 0, seat)] {
                near(response.response_value.value, v, name);
            }
            let gain = best - value(&tree, policy.probs(), 0, seat);
            near(response.gain.value, gain, name);
            if (name, seat) == ("first_action", 1) {
                let facing = states.filter(|&i| tree.info_state_actions(i)[0].index() == 0);
                assert!(facing
                    .into_iter()
                    .all(|i| actions[i as usize] == Some(Action::new(0))));
            }
        }
    }
}

/// Essential: every figure carries its unit, measure, seat, exactness and the
/// policy's maker (page of names v3); refusals of another tree, a seat out of
/// range and exploitability with three seats. Only it catches a figure without
/// its maker, a wrong measure name, and a missing tree or seat check.
#[test]
fn figures_carry_their_maker_and_refusals_are_named() {
    let (kuhn, kuhn3) = (tree("kuhn"), tree("kuhn3"));
    let solved = solve(&kuhn, Algorithm::CfrPlus, 10);
    let response = best_response(&kuhn, &solved, Seat::new(1)).unwrap();
    let conv = nash_conv(&kuhn, &solved).unwrap();
    for (figure, measure, seat) in [
        (response.response_value, "response_value", Some(1)),
        (response.policy_value, "policy_value", Some(1)),
        (response.gain, "gain", Some(1)),
        (conv, "nash_conv", None),
        (
            exploitability(&kuhn, &solved).unwrap(),
            "exploitability",
            None,
        ),
    ] {
        assert_eq!(figure.measure.as_str(), measure);
        assert_eq!(figure.seat, seat.map(Seat::new));
        assert_eq!(
            (figure.unit.as_str(), figure.exact),
            ("chips_per_game", true)
        );
        assert_eq!(
            (figure.algorithm, figure.iterations),
            (Some(Algorithm::CfrPlus), Some(10))
        );
    }
    let uniform = TabularPolicy::uniform(&kuhn3);
    let refusals = [
        (
            nash_conv(&kuhn, &uniform).unwrap_err(),
            EvaluationError::Policy(PolicyError::OtherTree),
        ),
        (
            best_response(&kuhn, &solved, Seat::new(2)).unwrap_err(),
            EvaluationError::Seat {
                seat: 2,
                seats: 2,
                game: "kuhn",
            },
        ),
        (
            exploitability(&kuhn3, &uniform).unwrap_err(),
            EvaluationError::NotTwoPlayerZeroSum {
                seats: 3,
                game: "kuhn",
            },
        ),
    ];
    for (error, expected) in refusals {
        assert_eq!(error, expected, "{error}");
    }
}
