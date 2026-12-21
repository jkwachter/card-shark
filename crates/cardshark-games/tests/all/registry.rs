//! Games are found by id and options, and set up with their concrete types.

use cardshark_core::game::{Action, Actor, Game, GameVisitor, Seat};
use cardshark_core::variant::Value;
use cardshark_core::view::Encoder;
use cardshark_games::{find, registry, visit_game};

use crate::small_poker::kuhn_for_three;

/// What a game says about itself once it is set up: its deck, its seats, the
/// version and shape of its observations, and the names of its actions.
struct Describe;

impl GameVisitor for Describe {
    type Out = ((String, u32), usize, (u32, Vec<usize>), Vec<String>);

    fn visit<G: Game, E: Encoder<G> + 'static>(self, game: G, encoder: E) -> Self::Out {
        let name = |action| {
            let mut name = String::new();
            let by = Actor::Seat(Seat::new(0));
            game.action_name(by, Action::new(action), &mut name);
            name
        };
        let deck = (game.deck().id().to_owned(), game.deck().version());
        let names = (0..game.action_count()).map(name).collect();
        let observation = (encoder.version(), encoder.shape().to_vec());
        (deck, game.seats(), observation, names)
    }
}

/// Stored policies hold these numbers. If this test fails because a number has
/// another meaning, the game needs the next `action_version`. Both games have
/// the same type of encoder, so only the sizes tell a mix-up.
#[test]
fn every_game_is_set_up_with_its_own_actions_and_observations() {
    let poker = ["fold", "check", "call", "bet", "raise"];
    let expected = [
        ("kuhn", 1, poker, (1, vec![25])),
        ("leduc", 1, poker, (1, vec![62])),
    ];
    let ids: Vec<_> = registry().iter().map(|game| game.id()).collect();
    assert_eq!(ids, expected.each_ref().map(|game| game.0));
    for (id, version, actions, observation) in expected {
        let game = find(id).unwrap();
        let variant = game.schema().default_variant();
        assert_eq!(variant.game(), id);
        let metadata = game.metadata(&variant);
        assert_eq!(metadata.action_version, version);
        let (deck, seats, encoded, names) = visit_game(&variant, Describe);
        assert_eq!((deck, seats), (metadata.deck, metadata.seats));
        assert_eq!(names, actions);
        assert_eq!(encoded, observation, "{id}");
    }
}

#[test]
fn the_options_reach_the_rules() {
    let (deck, seats, observation, names) = visit_game(&kuhn_for_three(), Describe);
    assert_eq!(observation, (1, vec![43]));
    assert_eq!((deck, seats), (("kuhn-4".to_owned(), 1), 3));
    assert_eq!(names.len(), 5);
}

#[test]
fn an_unknown_id_or_option_is_refused_with_the_known_ones() {
    let error = find("Kuhn").unwrap_err();
    assert_eq!(
        error.to_string(),
        "there is no game \"Kuhn\"; there are: kuhn, leduc"
    );
    assert!(["", "kuh", "kuhn "].iter().all(|id| find(id).is_err()));
    let kuhn = find("kuhn").unwrap().schema();
    let error = kuhn.variant(&[("sed", Value::Number(7))]).unwrap_err();
    assert_eq!(
        error.to_string(),
        "\"kuhn\" cannot be played like this:\n\
         - there is no option \"sed\"; there are: players, ranks, suits, ante, raise_sizes, raise_caps"
    );
}

#[test]
#[should_panic(expected = "a variant of another game")]
fn a_game_says_nothing_about_variants_of_another() {
    let leduc = find("leduc").unwrap().schema().default_variant();
    find("kuhn").unwrap().metadata(&leduc);
}

/// Python may one day take options beside its own arguments. A published option
/// can never be renamed, so none may bear such a name.
#[test]
fn no_option_is_called_like_an_argument_of_python() {
    let taken = "game_id num_envs variant seed origin first_env first_game carried_in match \
                 episodes final_observation observations num_threads backend name options";
    for game in registry() {
        for option in &game.schema().definition().options {
            let name = option.name;
            assert!(taken.split(' ').all(|word| word != name), "{name:?}");
        }
    }
}
