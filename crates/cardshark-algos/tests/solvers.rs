//! Tasks 7 and 7c (CFR+, DCFR, PCFR+) against OpenSpiel 2.0.2's CFR+ iterates
//! (9a's file, within 1e-6), against Kuhn's value −1/18, against a brute-force
//! NashConv on a Kuhn with unequal chance weights, DCFR against OpenSpiel's
//! values at t = 10, PCFR+ against its definition at t = 10, and against
//! itself. HS-DCFR(30) and es-mccfr come in iteration 04 (P35).

use std::collections::HashMap;
use std::sync::OnceLock;

use cardshark_algos::best_response::exploitability;
use cardshark_algos::cfr::{solve, Solver};
use cardshark_algos::policy::{Algorithm, TabularPolicy};
use cardshark_core::game::*;
use cardshark_core::tree::{InfoStateIndex, NodeId, NodeKind, TreeHandle};
use cardshark_core::variant::{Value, Variant};
use cardshark_games::small_poker::{kuhn, leduc, metadata, SmallPoker};
use serde_json::Value as Json;

mod common;
use common::Weighted;

const LIMIT: f64 = 1e-6;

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

/// The code of each card type, with 9a's suit letters (h → a, s → b).
fn codes(game: &str) -> Vec<String> {
    let game = SmallPoker::new(&variant(game));
    let deck = game.deck();
    let code = |i| {
        deck.label(deck.card_type(i).unwrap())
            .code()
            .replace('h', "a")
            .replace('s', "b")
    };
    (0..deck.type_count()).map(code).collect()
}

/// Our action numbers (fold 0, check 1, call 2, bet 3, raise 4) as 9a's
/// letters, mapped as in the conventions' D1.
fn letters(game: &str) -> [char; 5] {
    match game {
        "leduc" => ['f', 'c', 'c', 'r', 'r'],
        "kuhn" => ['p', 'p', 'b', 'b', 'b'],
        _ => ['f', 'k', 'c', 'b', 'b'],
    }
}

/// The key of each information state in 9a's form "seat|own|board|moves".
fn keys(game: &str, tree: &TreeHandle) -> Vec<String> {
    struct Walk<'a> {
        tree: &'a TreeHandle,
        codes: Vec<String>,
        letters: [char; 5],
        cards: Vec<String>,
        moves: String,
        out: Vec<String>,
    }
    impl Walk<'_> {
        fn go(&mut self, node: NodeId) {
            let t = self.tree;
            match t.kind(node) {
                NodeKind::Terminal => {}
                NodeKind::Chance => {
                    for (&child, action) in t.children(node).iter().zip(t.actions(node)) {
                        let board = self.cards.len() == t.seats();
                        self.cards.push(self.codes[action.index()].clone());
                        let before = self.moves.len();
                        self.moves.extend(board.then_some('/'));
                        self.go(child);
                        self.moves.truncate(before);
                        self.cards.pop();
                    }
                }
                NodeKind::Decision(seat) => {
                    let index = t.info_state_index(node, seat).unwrap() as usize;
                    let board = self.cards.get(t.seats()).cloned().unwrap_or_default();
                    self.out[index] = format!(
                        "{}|{}|{}|{}",
                        seat.index() + 1,
                        self.cards[seat.index()],
                        board,
                        self.moves
                    );
                    for (&child, action) in t.children(node).iter().zip(t.actions(node)) {
                        self.moves.push(self.letters[action.index()]);
                        self.go(child);
                        self.moves.pop();
                    }
                }
            }
        }
    }
    let (codes, letters, out) = (
        codes(game),
        letters(game),
        vec![String::new(); tree.info_state_count()],
    );
    let mut walk = Walk {
        tree,
        codes,
        letters,
        cards: Vec::new(),
        moves: String::new(),
        out,
    };
    walk.go(0);
    walk.out
}

fn reference() -> &'static Json {
    static FILE: OnceLock<Json> = OnceLock::new();
    FILE.get_or_init(|| serde_json::from_str(include_str!("data/openspiel-2.0.2.json")).unwrap())
}

/// Our row summed onto 9a's letters: in Leduc check and call are 'c', bet and
/// raise 'r'; in Kuhn check and fold are 'p', bet and call 'b'. Only one of each
/// pair is legal at a time.
fn folded(game: &str, row: &[f64]) -> HashMap<char, f64> {
    let mut out = HashMap::new();
    for (action, &p) in row.iter().enumerate() {
        *out.entry(letters(game)[action]).or_insert(0.0) += p;
    }
    out
}

/// Compares one table of 9a's file, `[key, {letter: value}]` rows, with ours.
fn compare(
    what: &str,
    rows: &Json,
    ours: impl Fn(InfoStateIndex) -> HashMap<char, f64>,
    keys: &[String],
) {
    let index: HashMap<&str, usize> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| (k.as_str(), i))
        .collect();
    let rows = rows.as_array().unwrap();
    assert_eq!(
        rows.len(),
        keys.len(),
        "{what}: the number of information states"
    );
    for row in rows {
        let key = row[0].as_str().unwrap();
        let values = ours(InfoStateIndex::try_from(index[key]).unwrap());
        for (letter, theirs) in row[1].as_object().unwrap() {
            let mine = values[&letter.chars().next().unwrap()];
            let gap = (mine - theirs.as_f64().unwrap()).abs();
            assert!(
                gap <= LIMIT,
                "{what}, {key}, {letter}: ours {mine}, OpenSpiel {theirs}"
            );
        }
    }
}

/// Essential (charter: CFR+ iterates equal to 9a's within 1e-6). Averages at
/// 10 and 100 for all three games; Kuhn's regrets at 1, 10 and 100 as well.
#[test]
fn cfr_plus_iterates_equal_openspiel() {
    for game in ["kuhn", "kuhn3", "leduc"] {
        let (tree, mut compared) = (tree(game), 0);
        let keys = keys(game, &tree);
        let mut solver = Solver::new(&tree, Algorithm::CfrPlus, 100);
        for checkpoint in reference()["games"][game]["cfr_plus"].as_array().unwrap() {
            let t = checkpoint["iteration"].as_u64().unwrap();
            while solver.done() < t.min(100) {
                solver.iterate();
            }
            if let (Some(rows), true) = (checkpoint.get("average_policy"), t <= 100) {
                let average = solver.average_policy();
                compare("average", rows, |i| folded(game, average.row(i)), &keys);
                compared += 1;
            }
            if let Some(rows) = checkpoint.get("cumulative_regret") {
                compare("regret", rows, |i| folded(game, solver.regret(i)), &keys);
                compared += 1;
            }
        }
        assert!(compared >= 2, "{game}: nothing compared");
    }
}

/// The value of a policy's rows `probs` for `seat`, in chips, by walking the
/// whole tree with chance as weight / total.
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

/// NashConv by brute force: for each seat, the best of all its pure
/// strategies against the others' rows, less what the policy gets.
fn nash_conv(tree: &TreeHandle, policy: &TabularPolicy) -> f64 {
    let width = tree.action_count();
    let mut total = 0.0;
    for seat in 0..tree.seats() {
        let states = tree.info_states_of(Seat::new(seat));
        let count = |i| tree.info_state_actions(i).len();
        let mut best = f64::NEG_INFINITY;
        for mut code in 0..states.clone().map(count).product::<usize>() {
            let mut probs = policy.probs().to_vec();
            for i in states.clone() {
                let row = &mut probs[i as usize * width..(i as usize + 1) * width];
                row.fill(0.0);
                row[tree.info_state_actions(i)[code % count(i)].index()] = 1.0;
                code /= count(i);
            }
            best = best.max(value(tree, &probs, 0, seat));
        }
        total += best - value(tree, policy.probs(), 0, seat);
    }
    total
}

fn weighted() -> TreeHandle {
    let variant = kuhn().default_variant();
    let game = Weighted(SmallPoker::new(&variant));
    TreeHandle::build(&game, variant.clone(), metadata(&variant), &[], 1_000_000).unwrap()
}

/// Essential (Lead, after AUD-12): on Kuhn with unequal chance weights, CFR+,
/// DCFR and PCFR+ come within 1e-3 chips of equilibrium by a brute-force
/// NashConv, so their value is the game's within that much.
#[test]
fn every_solver_weighs_chance_by_its_weights() {
    let tree = weighted();
    assert!(tree.weights(0).windows(2).any(|w| w[0] != w[1]));
    for algorithm in [Algorithm::CfrPlus, Algorithm::Dcfr, Algorithm::PcfrPlus] {
        let gap = nash_conv(&tree, &solve(&tree, algorithm, 1_000));
        assert!(gap <= 1e-3, "{}: NashConv {gap:.1e}", algorithm.as_str());
    }
}

/// Essential (charter: Kuhn within 1e-6 of -1/18). Also: the policy records
/// its maker and its tree, and a second solve gives the same bits (G-6).
#[test]
fn cfr_plus_and_dcfr_find_kuhns_value_the_same_way_twice() {
    let tree = tree("kuhn");
    for algorithm in [Algorithm::CfrPlus, Algorithm::Dcfr] {
        let (policy, name) = (solve(&tree, algorithm, 1_000), algorithm.as_str());
        let gap = (value(&tree, policy.probs(), 0, 0) + 1.0 / 18.0).abs();
        assert!(
            gap <= LIMIT,
            "{name}: the value of seat 0 is {gap:.1e} from -1/18"
        );
        assert_eq!(
            (policy.algorithm(), policy.iterations(), policy.seed()),
            (Some(algorithm), Some(1_000), None)
        );
        assert!(policy.check(&tree).is_ok());
        assert_eq!(
            policy,
            solve(&tree, algorithm, 1_000),
            "{name}: not the same twice"
        );
    }
}

/// OpenSpiel 2.0.2's `DCFRSolver` (α 1.5, β 0, γ 2) after 10 iterations: each
/// seat's value under the average policy. Copied from RL B's
/// `rl-researcher-b/shared/2026-12-21_dcfr-pins.md` (sha256 01984056…2f62c;
/// its `output.txt` e492c602…bdda3), made in the image cardshark-openspiel:ef2ee3e02c44.
const DCFR_PINS: [(&str, &[f64]); 3] = [
    ("kuhn", &[-0.0554312689729, 0.0554312689729]),
    (
        "kuhn3",
        &[-0.0495748975029, -0.0217415302214, 0.0713164277243],
    ),
    ("leduc", &[-0.349119712765, 0.349119712765]),
];

/// Essential (RL B, review round 1): DCFR's α, β and γ, pinned to OpenSpiel at
/// t = 10 within 1e-9; a fault in any of them moves a pin by 1.4e-3 or more.
#[test]
fn dcfr_iterates_equal_openspiel_at_ten() {
    for (game, pins) in DCFR_PINS {
        let tree = tree(game);
        let policy = solve(&tree, Algorithm::Dcfr, 10);
        for (seat, pin) in pins.iter().enumerate() {
            let ours = value(&tree, policy.probs(), 0, seat);
            let gap = (ours - pin).abs();
            assert!(gap <= 1e-9, "{game}, seat {seat}: {ours}, OpenSpiel {pin}");
        }
    }
}

/// Essential (RL B, review round 1): what the solver refuses (es-mccfr and
/// hs-dcfr-30, which come in iteration 04, 0 iterations, an iteration beyond
/// the planned end), in one table.
#[test]
fn a_solver_refuses_what_it_cannot_do() {
    let tree = tree("kuhn");
    use Algorithm::{CfrPlus, EsMccfr, HsDcfr30};
    let cases = [
        (EsMccfr, 10, 0),
        (HsDcfr30, 10, 0),
        (CfrPlus, 0, 0),
        (CfrPlus, 1, 2),
    ];
    for (algorithm, planned, run) in cases {
        let refused = std::panic::catch_unwind(|| {
            let mut solver = Solver::new(&tree, algorithm, planned);
            (0..run).for_each(|_| solver.iterate());
        });
        let name = algorithm.as_str();
        assert!(refused.is_err(), "{name}, planned {planned}, run {run}");
    }
}

/// Essential (task 7c): PCFR+ after 10 iterations, seat 0's value under the
/// average policy, from `pcfr_ref.py` (sha256 9c275cfb…15773) in
/// `rl-researcher-a/shared/2026-12-21_pcfr-pins/`, which evaluates every
/// prediction from scratch instead of bottom-up. A prediction made with the
/// old strategies below misses by 1.3e-3 or more.
#[test]
fn pcfr_plus_equals_its_definition_at_ten() {
    let pins = [
        (tree("kuhn"), -0.06124185236067636),
        (weighted(), -0.27522051248727963),
        (tree("leduc"), -0.20833439111077637),
    ];
    for (tree, pin) in pins {
        let ours = value(&tree, solve(&tree, Algorithm::PcfrPlus, 10).probs(), 0, 0);
        assert!((ours - pin).abs() <= 1e-9, "{ours}, by definition {pin}");
    }
}

/// Essential (charter: exploitability falls to the expected order; Lead: DCFR
/// on Leduc). On Leduc, by task 6's best response, each solver's exploitability
/// falls from 1 to 10 to 100 iterations and ends at most 3e-2: 1.7 times the
/// slowest measured (PCFR+, 1.80e-2), below the 0.068 of a uniform average and
/// the 0.133 of CFR+ without its clip (RL B, review of 7c).
#[test]
fn exploitability_falls_on_leduc() {
    let tree = tree("leduc");
    for algorithm in [Algorithm::CfrPlus, Algorithm::Dcfr, Algorithm::PcfrPlus] {
        let (mut solver, mut last) = (Solver::new(&tree, algorithm, 100), f64::INFINITY);
        for checkpoint in [1, 10, 100] {
            while solver.done() < checkpoint {
                solver.iterate();
            }
            let now = exploitability(&tree, &solver.average_policy())
                .unwrap()
                .value;
            let name = algorithm.as_str();
            assert!(
                now < last,
                "{name}: {now:.2e} at {checkpoint}, {last:.2e} before"
            );
            last = now;
        }
        assert!(last <= 3e-2, "{}: {last:.2e} at 100", algorithm.as_str());
    }
}

/// Essential (charter): CFR+ brings Leduc to an exploitability of at most
/// 1e-3 chips per game.
#[test]
#[ignore = "charter 03 runs the solve of Leduc to 1e-3 in --close"]
fn cfr_plus_solves_leduc_to_a_thousandth() {
    let tree = tree("leduc");
    let value = exploitability(&tree, &solve(&tree, Algorithm::CfrPlus, 1_000))
        .unwrap()
        .value;
    assert!(value <= 1e-3, "exploitability {value:.2e}");
}
