//! Games are found by id and options, and set up with their concrete types.

use cardshark_core::game::{Action, Actor, Game, GameVisitor, Seat};
use cardshark_core::variant::Value;
use cardshark_core::view::Encoder;
use cardshark_games::{find, registry, visit_game};

/// What a game says about itself once it is set up: its deck, its seats and the
/// names of its actions.
struct Describe;

impl GameVisitor for Describe {
    type Out = ((String, u32), usize, Vec<String>);

    fn visit<G: Game, E: Encoder<G> + 'static>(self, game: G, encoder: E) -> Self::Out {
        assert!(encoder.version() > 0);
        let name = |action| {
            let mut name = String::new();
            let by = Actor::Seat(Seat::new(0));
            game.action_name(by, Action::new(action), &mut name);
            name
        };
        let deck = (game.deck().id().to_owned(), game.deck().version());
        let names = (0..game.action_count()).map(name).collect();
        (deck, game.seats(), names)
    }
}

/// Stored policies hold these numbers. If this test fails because a number has
/// another meaning, the game needs the next `action_version`.
#[test]
fn every_game_is_set_up_with_the_actions_of_its_version() {
    let poker = ["fold", "check", "call", "bet", "raise"];
    let expected = [("kuhn", 1, poker), ("leduc", 1, poker)];
    let ids: Vec<_> = registry().iter().map(|game| game.id()).collect();
    assert_eq!(ids, expected.map(|game| game.0));
    for (id, version, actions) in expected {
        let game = find(id).unwrap();
        let variant = game.schema().default_variant();
        assert_eq!(variant.game(), id);
        let metadata = game.metadata(&variant);
        assert_eq!(metadata.action_version, version);
        let (deck, seats, names) = visit_game(&variant, Describe);
        assert_eq!((deck, seats), (metadata.deck, metadata.seats));
        assert_eq!(names, actions);
    }
}

#[test]
fn an_unknown_id_or_option_is_refused_with_the_known_ones() {
    let error = find("Kuhn").unwrap_err();
    assert_eq!(
        error.to_string(),
        "there is no game \"Kuhn\"; there are: kuhn, leduc"
    );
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
