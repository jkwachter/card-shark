//! Task 9b (TS-4, AUD-04): our engine against OpenSpiel 2.0.2, read from 9a's
//! committed file `../data/openspiel-2.0.2.json` (sha256 `e5ef45d7…f2dbde`), within
//! the file's own `limits`. No test builds or runs OpenSpiel. Tasks 6 and 7
//! compare the fixed policies' figures and CFR+'s averages and regrets with the
//! same file; this file adds the games themselves (terminal histories and
//! information sets, equal as sets), CFR+'s NashConv and exploitability at the
//! checkpoints, and Kuhn's value at an equilibrium.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use cardshark_algos::best_response::{exploitability, nash_conv, policy_values};
use cardshark_algos::cfr::Solver;
use cardshark_algos::policy::{Algorithm, TabularPolicy};
use serde_json::Value as Json;

use crate::common::{letters, tree, Walk};

fn root() -> &'static Json {
    static FILE: OnceLock<Json> = OnceLock::new();
    let json = include_str!("../data/openspiel-2.0.2.json");
    FILE.get_or_init(|| serde_json::from_str(json).unwrap())
}

fn file(game: &str) -> &'static Json {
    &root()["games"][game]
}

fn text(j: &Json) -> &str {
    j.as_str().unwrap()
}

fn number(j: &Json) -> f64 {
    j.as_f64().unwrap()
}

/// Within the file's limit `limit` ("chance", "cfr_plus", "kuhn_value", ...).
fn near(ours: f64, theirs: &Json, limit: &str, what: &str) {
    let (limit, theirs) = (number(&root()["limits"][limit]), number(theirs));
    let gap = (ours - theirs).abs();
    assert!(gap <= limit, "{what}: ours {ours}, OpenSpiel {theirs}");
}

/// Equal as sets of keys, naming up to ten on one side only (with `true` if
/// ours); then `check` on each pair of rows.
fn equal<A, B>(
    game: &str,
    ours: &BTreeMap<String, A>,
    theirs: &BTreeMap<String, B>,
    check: impl Fn(&str, &A, &B),
) {
    let keys: BTreeSet<_> = ours.keys().chain(theirs.keys()).collect();
    let both = |k: &&String| ours.contains_key(*k) && theirs.contains_key(*k);
    let odd = keys.into_iter().filter(|k| !both(k)).take(10);
    let odd: Vec<_> = odd.map(|k| (k, ours.contains_key(k))).collect();
    assert!(odd.is_empty(), "{game}: on one side only {odd:?}");
    theirs
        .iter()
        .for_each(|(key, row)| check(key, &ours[key], row));
}

/// Essential (charter 9b: terminal histories equal as sets, 936 information
/// sets). Each terminal history with its chance within 1e-12 and its returns
/// exact; each information set with its legal letters. The only test of our
/// rules against a second implementation.
#[test]
fn histories_and_information_sets_equal_openspiel_as_sets() {
    for (game, count, sets) in [("kuhn", 30, 12), ("kuhn3", 312, 48), ("leduc", 5_520, 936)] {
        let tree = tree(game);
        let walk = Walk::new(game, &tree);
        let rows = |field: &str| file(game)[field].as_array().unwrap().iter();
        let histories: BTreeMap<_, _> = rows("histories")
            .map(|h| (format!("{}|{}", text(&h[0]), text(&h[1])), h))
            .collect();
        let infosets: BTreeMap<_, _> = rows("information_sets")
            .map(|i| (text(&i[0]).to_owned(), text(&i[1])))
            .collect();
        let ours: BTreeMap<_, _> = walk.sets.into_iter().collect();
        let sizes = [histories.len(), infosets.len(), ours.len()];
        assert_eq!(sizes, [count, sets, sets], "{game}: sizes");
        equal(game, &walk.histories, &histories, |key, ours, h| {
            near(ours.0, &h[2], "chance", &format!("{game} {key}: chance"));
            let returns: Vec<f64> = h[3].as_array().unwrap().iter().map(number).collect();
            assert_eq!(ours.1, returns, "{game} {key}: returns");
        });
        equal(game, &ours, &infosets, |key, ours, theirs| {
            let what = format!("{game} {key}: legal ours {ours}, OpenSpiel {theirs}");
            let set = |s: &str| s.chars().collect::<BTreeSet<_>>();
            assert_eq!(set(ours), set(theirs), "{what}");
            assert_eq!(ours, theirs, "{what}: order of legal letters");
        });
    }
}

/// Essential (charter 9b: exploitabilities within 1e-6). Our CFR+ average
/// policy, measured by task 6, at 9a's checkpoints up to 100. Past 100 the
/// limit cannot hold for any two implementations: two variants of our solver
/// that differ only in rounding (cf·(v−u) and cf·v − cf·u) differ in NashConv
/// by 6e-14 at 100 and 2e-4 at 200 (conventions, addendum 2, and its
/// `leduc-cfr-plus-rounding.csv`, measured 2026-12-21). Leduc at 1,000 is
/// compared loosely in the test for the close below.
#[test]
fn cfr_plus_nash_conv_and_exploitability_equal_openspiel() {
    for game in ["kuhn", "kuhn3", "leduc"] {
        let tree = tree(game);
        let mut solver = Solver::new(&tree, Algorithm::CfrPlus, 100);
        for point in file(game)["cfr_plus"].as_array().unwrap() {
            let t = point["iteration"].as_u64().unwrap();
            if t > 100 {
                continue;
            }
            while solver.done() < t {
                solver.iterate();
            }
            let policy = solver.average_policy();
            let what = format!("{game} cfr+ at {t}");
            let conv = nash_conv(&tree, &policy).unwrap().value;
            near(conv, &point["nash_conv"], "cfr_plus", &what);
            if let Some(theirs) = point.get("exploitability") {
                let ours = exploitability(&tree, &policy).unwrap().value;
                near(ours, theirs, "cfr_plus", &what);
            }
        }
    }
}

/// Essential (charter 9b: Kuhn's value within 1e-9). Kuhn's equilibrium with
/// alpha 0.2 (Kuhn 1950), as each information set's probability of 'b': seat
/// 0's value is OpenSpiel's, and its NashConv and exploitability are 0.
#[test]
fn kuhns_value_at_an_equilibrium_equals_openspiel() {
    let (tree, a) = (tree("kuhn"), 0.2);
    let width = tree.action_count();
    let mut probs = vec![0.0; tree.info_state_count() * width];
    for (i, (key, _)) in Walk::new("kuhn", &tree).sets.iter().enumerate() {
        let p = match key.as_str() {
            "1|J||" => a,
            "1|K||" => 3.0 * a,
            "1|Q||pb" => a + 1.0 / 3.0,
            "2|J||p" | "2|Q||b" => 1.0 / 3.0,
            "1|K||pb" | "2|K||p" | "2|K||b" => 1.0,
            "1|Q||" | "1|J||pb" | "2|Q||p" | "2|J||b" => 0.0,
            _ => panic!("{key} is not an information set of Kuhn"),
        };
        for action in tree.info_state_actions(u32::try_from(i).unwrap()) {
            let bet = letters("kuhn")[action.index()] == 'b';
            probs[i * width + action.index()] = if bet { p } else { 1.0 - p };
        }
    }
    let policy = TabularPolicy::new(&tree, probs).unwrap();
    let theirs = |field| &file("kuhn")["equilibrium_alpha_0.2"][field];
    let value = policy_values(&tree, &policy).unwrap()[0].value;
    near(value, theirs("value_seat_1"), "kuhn_value", "value");
    let conv = nash_conv(&tree, &policy).unwrap().value;
    near(conv, theirs("nash_conv"), "fixed_policies", "NashConv");
    let exploit = exploitability(&tree, &policy).unwrap().value;
    near(exploit, theirs("exploitability"), "fixed_policies", "");
}

/// For the close (the Lead's ruling on addendum 2, 2026-12-21): CFR+ on Leduc
/// past 100 iterations, against OpenSpiel's figures at 1,000. Both must be
/// below 1e-3 and agree within 25% relative. Rounding alone moves NashConv
/// by up to 10% between 100 and 1,000 iterations (addendum 2's csv: 9.9% at
/// 900, 4% at 1,000); we measured 3.3% (4.977e-4 against 5.143e-4). A real fault moves it by a factor of several: without the clip,
/// 0.133 against 0.0134 at 100.
#[test]
#[ignore = "1,000 Leduc iterations: python ci/check.py --close"]
fn cfr_plus_on_leduc_at_1000_stays_near_openspiel() {
    let tree = tree("leduc");
    let points = file("leduc")["cfr_plus"].as_array().unwrap();
    let point = points.iter().find(|p| p["iteration"] == 1_000).unwrap();
    let mut solver = Solver::new(&tree, Algorithm::CfrPlus, 1_000);
    while solver.done() < 1_000 {
        solver.iterate();
    }
    let policy = solver.average_policy();
    let conv = nash_conv(&tree, &policy).unwrap().value;
    let exploit = exploitability(&tree, &policy).unwrap().value;
    for (ours, field) in [(conv, "nash_conv"), (exploit, "exploitability")] {
        let theirs = number(&point[field]);
        let what = format!("leduc cfr+ at 1,000, {field}: ours {ours}, OpenSpiel {theirs}");
        assert!(ours < 1e-3 && theirs < 1e-3, "{what}: not below 1e-3");
        assert!(
            (ours - theirs).abs() <= 0.25 * theirs,
            "{what}: more than 25% apart"
        );
    }
}
