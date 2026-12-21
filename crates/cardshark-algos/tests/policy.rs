//! Task 07a: the policy types. A policy belongs to one tree (clash 4) and holds
//! a distribution over the legal actions of each information state.

use cardshark_algos::policy::{Algorithm, PolicyError, TabularPolicy};
use cardshark_core::cards::Deck;
use cardshark_core::game::*;
use cardshark_core::tree::TreeHandle;
use cardshark_core::variant::Value;
use cardshark_core::view::{Knowledge, SeatView, ViewWriter, Viewer};
use cardshark_games::small_poker::{kuhn, leduc, metadata, SmallPoker, State};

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
            tree(match game {
                "kuhn" => "kuhn3",
                "kuhn3" => "leduc",
                _ => "kuhn",
            }),
        );
        let uniform = TabularPolicy::uniform(&tree);
        assert_eq!(uniform.check(&other), Err(PolicyError::OtherTree), "{game}");
        assert_eq!(uniform.check(&tree), Ok(()), "{game}");
        assert_eq!(
            TabularPolicy::new(&tree, uniform.probs().to_vec()),
            Ok(uniform.clone())
        );
        for i in (0..).take(tree.info_state_count()) {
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
    for what in ["illegal", "sum", "nan"] {
        let mut probs = good.clone();
        match what {
            "illegal" => (probs[illegal], probs[legal]) = (probs[legal], 0.0),
            "sum" => probs[legal] += 0.1,
            _ => probs[legal] = f64::NAN,
        }
        let result = TabularPolicy::new(&kuhn, probs);
        assert!(
            matches!(result, Err(PolicyError::Row { index: 0, .. })),
            "{what}: {result:?}"
        );
    }
    let names: Vec<&str> = Algorithm::ALL.iter().map(|a| a.as_str()).collect();
    assert_eq!(names, ["cfr+", "dcfr", "pcfr+", "hs-dcfr-30", "es-mccfr"]);
}

/// Kuhn with one carried-in number written into every view, so the keys hold
/// it: two tags give trees of the same shape with other keys.
struct Tagged(SmallPoker, Names, i64);

impl Game for Tagged {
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
        &self.1
    }
    fn start(&self, carried: &[i64]) -> Result<State, CarriedInError> {
        assert_eq!(carried, [self.2]);
        self.0.start(&[])
    }
    fn node(&self, state: &State) -> Node {
        self.0.node(state)
    }
    fn outcomes(&self, state: &State, each: impl FnMut(Action, u32)) {
        self.0.outcomes(state, each);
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
        out.carried_in(&[self.2]);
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

/// Essential for clash 4 (RL B, review round 1): two trees of the same size and
/// width whose keys differ are told apart by the digest alone.
#[test]
fn the_digest_tells_apart_trees_of_one_shape() {
    let variant = kuhn().default_variant();
    let trees = [1, 2].map(|tag| {
        let game = SmallPoker::new(&variant);
        let mut names = game.names().clone();
        names.carried_in = vec!["tag".into()];
        let tagged = Tagged(game, names, tag);
        TreeHandle::build(
            &tagged,
            variant.clone(),
            metadata(&variant),
            &[tag],
            1_000_000,
        )
        .unwrap()
    });
    let [one, two] = &trees;
    assert_eq!(
        (one.info_state_count(), one.action_count()),
        (two.info_state_count(), two.action_count())
    );
    assert_ne!(one.info_state_key(0), two.info_state_key(0));
    let policy = TabularPolicy::uniform(one);
    assert_eq!(policy.check(one), Ok(()));
    assert_eq!(policy.check(two), Err(PolicyError::OtherTree));
}
