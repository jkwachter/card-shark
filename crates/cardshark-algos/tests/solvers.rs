//! CFR+, DCFR, PCFR+ and HS-DCFR(30) against OpenSpiel 2.0.2's CFR+ iterates
//! (9a's file, within 1e-6), against Kuhn's value −1/18, against a brute-force
//! NashConv on a Kuhn with unequal chance weights, DCFR against OpenSpiel's
//! values at t = 10, PCFR+ against its definition at t = 10, HS-DCFR(30)
//! against a second implementation, and against itself.

use std::collections::HashMap;
use std::sync::OnceLock;

use cardshark_algos::best_response::exploitability;
use cardshark_algos::cfr::{solve, Solver};
use cardshark_algos::policy::{Algorithm, TabularPolicy};
use cardshark_core::game::*;
use cardshark_core::tree::{InfoStateIndex, NodeId, NodeKind, TreeHandle};
use cardshark_games::small_poker::{kuhn, metadata, SmallPoker};
use serde_json::Value as Json;

mod common;
use common::{letters, tree, Walk, Weighted};

const LIMIT: f64 = 1e-6;

/// The solvers that walk the whole tree.
const WHOLE_TREE: [Algorithm; 4] = [
    Algorithm::CfrPlus,
    Algorithm::Dcfr,
    Algorithm::PcfrPlus,
    Algorithm::HsDcfr30,
];

/// The key of each information state in 9a's form "seat|own|board|moves".
fn keys(game: &str, tree: &TreeHandle) -> Vec<String> {
    Walk::new(game, tree)
        .sets
        .into_iter()
        .map(|(key, _)| key)
        .collect()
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

/// Essential (Lead, after AUD-12): on Kuhn with unequal chance weights, every
/// solver comes within 1e-3 chips of equilibrium by a brute-force
/// NashConv, so their value is the game's within that much.
#[test]
fn every_solver_weighs_chance_by_its_weights() {
    let tree = weighted();
    assert!(tree.weights(0).windows(2).any(|w| w[0] != w[1]));
    for algorithm in WHOLE_TREE {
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

/// Essential (RL B, review round 1): what the solver refuses (es-mccfr, which
/// samples, 0 iterations, an iteration beyond the planned end), in one table.
#[test]
fn a_solver_refuses_what_it_cannot_do() {
    let tree = tree("kuhn");
    use Algorithm::{CfrPlus, EsMccfr, HsDcfr30};
    let cases = [
        (EsMccfr, 10, 0),
        (CfrPlus, 0, 0),
        (CfrPlus, 1, 2),
        (HsDcfr30, 10, 11),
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

/// Essential (charter: the four pins). HS-DCFR(30)'s exploitability after some
/// of 1,000 planned iterations, by a solver that RL B wrote apart from this one;
/// t = 1,000 lies past the weight's peak near 780. Each pin has its own limit,
/// because DCFR amplifies rounding on Leduc: payoffs larger by a few 2^-52 move
/// the figure by up to 4e-11 at t = 25 and 3e-8 at t = 50. A γ that ends at 25.1
/// moves them by 3.8e-5 and 9e-5. Last, the charter's "better than DCFR".
#[test]
fn hs_dcfr_equals_a_second_implementation() {
    let pins: [(&str, &[(u64, f64, f64)]); 2] = [
        (
            "kuhn",
            &[
                (100, 9.129052734881e-3, 1e-12),
                (1_000, 4.352889157735e-5, 1e-12),
            ],
        ),
        (
            "leduc",
            &[(25, 2.369340808591e-1, 1e-9), (50, 1.749767469315e-1, 1e-6)],
        ),
    ];
    let gap = |tree: &TreeHandle, policy| exploitability(tree, &policy).unwrap().value;
    for (game, pins) in pins {
        let tree = tree(game);
        let mut solver = Solver::new(&tree, Algorithm::HsDcfr30, 1_000);
        for &(t, pin, limit) in pins {
            while solver.done() < t {
                solver.iterate();
            }
            let ours = gap(&tree, solver.average_policy());
            assert!(
                (ours - pin).abs() <= limit,
                "{game}, t = {t}: {ours:e}, pin {pin:e}"
            );
        }
    }
    let kuhn = tree("kuhn");
    let [hs, dcfr] =
        [Algorithm::HsDcfr30, Algorithm::Dcfr].map(|a| gap(&kuhn, solve(&kuhn, a, 1_000)));
    assert!(hs < dcfr, "HS-DCFR(30) {hs:e}, DCFR {dcfr:e}");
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
    for algorithm in WHOLE_TREE {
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
