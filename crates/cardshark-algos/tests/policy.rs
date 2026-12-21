//! Task 07a: the policy types. A policy belongs to one tree (clash 4) and holds
//! a distribution over the legal actions of each information state.

use cardshark_algos::policy::{Algorithm, PolicyError, TabularPolicy};
use cardshark_core::tree::{InfoStateIndex, TreeHandle};
use cardshark_core::variant::Value;
use cardshark_games::small_poker::{kuhn, leduc, metadata, SmallPoker};

fn tree(game: &str) -> TreeHandle {
    let variant = match game {
        "kuhn3" => kuhn()
            .variant(&[("players", Value::Number(3)), ("ranks", Value::Number(4))])
            .unwrap(),
        "kuhn" => kuhn().default_variant(),
        _ => leduc().default_variant(),
    };
    let game = SmallPoker::new(&variant);
    TreeHandle::build(&game, variant.clone(), metadata(&variant), &[], 1_000_000).unwrap()
}

/// Essential for clash 4: a policy refuses another tree. Nice-to-have, in one
/// test: uniform rows pass the constructor's checks and are equal where legal;
/// the shape and three kinds of bad row are refused; the names of the page.
#[test]
fn policies_belong_to_one_tree_and_hold_distributions() {
    for game in ["kuhn", "kuhn3", "leduc"] {
        let (tree, other) = (
            tree(game),
            tree(if game == "leduc" { "kuhn" } else { "leduc" }),
        );
        let uniform = TabularPolicy::uniform(&tree);
        assert_eq!(uniform.check(&other), Err(PolicyError::OtherTree), "{game}");
        assert_eq!(uniform.check(&tree), Ok(()), "{game}");
        assert_eq!(
            TabularPolicy::new(&tree, uniform.probs().to_vec()),
            Ok(uniform.clone())
        );
        for i in 0..tree.info_state_count() as InfoStateIndex {
            let share = 1.0 / tree.info_state_actions(i).len() as f64;
            assert!(
                uniform.row(i).iter().all(|&p| p == 0.0 || p == share),
                "{game}, row {i}"
            );
        }
    }
    let kuhn = tree("kuhn");
    let good = TabularPolicy::uniform(&kuhn).probs().to_vec();
    let (expected, given) = (good.len(), good.len() - 1);
    assert_eq!(
        TabularPolicy::new(&kuhn, good[1..].to_vec()),
        Err(PolicyError::Shape { expected, given })
    );
    let legal = kuhn.info_state_actions(0)[0].index();
    let illegal = (0..kuhn.action_count())
        .find(|&a| !kuhn.info_state_actions(0).iter().any(|l| l.index() == a))
        .unwrap();
    let cases: [(&str, &dyn Fn(&mut Vec<f64>)); 3] = [
        ("illegal", &|p| (p[illegal], p[legal]) = (p[legal], 0.0)),
        ("sum", &|p| p[legal] += 0.1),
        ("nan", &|p| p[legal] = f64::NAN),
    ];
    for (what, change) in cases {
        let mut probs = good.clone();
        change(&mut probs);
        let result = TabularPolicy::new(&kuhn, probs);
        assert!(
            matches!(result, Err(PolicyError::Row { index: 0, .. })),
            "{what}: {result:?}"
        );
    }
    let names: Vec<&str> = Algorithm::ALL.iter().map(|a| a.as_str()).collect();
    assert_eq!(names, ["cfr+", "dcfr", "pcfr+", "hs-dcfr-30", "es-mccfr"]);
}
