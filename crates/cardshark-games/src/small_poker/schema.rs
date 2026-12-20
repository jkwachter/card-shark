use std::sync::LazyLock;

use cardshark_core::variant::{
    Allowed, Citation, Definition, OptionDefinition, Rule, Schema, Source, Value, Variant,
};

use super::number;

pub const KUHN: &str = "kuhn";
pub const LEDUC: &str = "leduc";

const KUHN_1950: Source = Source {
    key: "Kuhn",
    title: "H. W. Kuhn, \"A Simplified Two-Person Poker\", Contributions to the Theory of \
            Games I, Princeton University Press, 1950, pp. 97-103",
    address: None,
    accessed: "2026-12-19",
};

const SOUTHEY_2005: Source = Source {
    key: "Southey",
    title: "F. Southey et al., \"Bayes' Bluff: Opponent Modelling in Poker\", UAI 2005",
    address: Some("https://arxiv.org/abs/1207.1411"),
    accessed: "2026-12-19",
};

const SZAFRON_2013: Source = Source {
    key: "Szafron",
    title: "D. Szafron, R. Gibson and N. Sturtevant, \"A Parameterized Family of Equilibrium \
            Profiles for Three-Player Kuhn Poker\", AAMAS 2013",
    address: Some("https://poker.cs.ualberta.ca/publications/AAMAS13-3pkuhn.pdf"),
    accessed: "2026-12-20",
};

/// The options and rules of Kuhn poker. The defaults are the game of its paper.
/// Three players with four ranks are the game of Szafron et al. Nothing else
/// can be played yet.
pub fn kuhn() -> &'static Schema {
    static SCHEMA: LazyLock<Schema> = LazyLock::new(|| {
        let rules = "p. 97, third paragraph";
        let defaults = [
            (one(2), kuhn_at("p. 97, second paragraph")),
            (one(3), kuhn_at(rules)),
            (one(1), kuhn_at(rules)),
            (one(1), kuhn_at(rules)),
            (list(&[1]), kuhn_at(rules)),
            (list(&[1]), kuhn_at(rules)),
        ];
        let mut options = options(defaults);
        for (option, most) in options.iter_mut().zip([3, 4]) {
            option.allowed = Allowed::Number(2..=most);
            option.only_default_yet = false;
        }
        checked(Definition {
            id: KUHN,
            name: "Kuhn poker",
            sources: vec![KUHN_1950, SZAFRON_2013],
            options,
            misfits: kuhn_misfits,
            rules: vec![
                rule(
                    "Each player gets one card, which nobody else sees.",
                    kuhn_at("p. 97, third paragraph, and p. 98, coding of the strategies"),
                ),
                rule(
                    "There are more cards than players, so that nobody can work out the cards of \
                     the others from the own one.",
                    our_choice("In both papers, one card stays unseen."),
                ),
                rule(
                    "The cards are called jack, queen, king and, if there are four, ace, in \
                     rising order.",
                    our_choice("Kuhn numbers them 1 to 3, and Szafron et al. 1 to 4."),
                ),
                rule(
                    "The first player begins, and the players take turns. Without a bet to \
                     answer, a player checks, which costs nothing, or bets. A bet is answered \
                     with a call, which pays the same, or with a fold, which gives up. With two \
                     players, two checks, a call or a fold end the betting.",
                    kuhn_at("p. 97, third paragraph, and p. 98, diagram"),
                ),
                rule(
                    "With three players, each of the other two answers a bet once, in turn. The \
                     second answer or three checks end the betting.",
                    szafron_at("section 2"),
                ),
                rule(
                    "\"Pass\" is called \"check\" when there is no bet and \"fold\" after one. \
                     A bet that answers a bet is called \"call\".",
                    our_choice(
                        "An action has the same name in every game. The moves themselves are \
                         those of Kuhn, p. 97, third paragraph.",
                    ),
                ),
                rule(
                    "With two players, one who folds loses the ante to the other. Otherwise the \
                     higher card wins what the other player has paid.",
                    kuhn_at(rules),
                ),
                rule(
                    "With three players, the highest card that has not folded wins all that the \
                     others have paid. If both others fold, the player who bet wins it.",
                    szafron_at("section 2"),
                ),
                rule(
                    "If two or more players have not folded at the end, they show their cards. A \
                     folded card is never shown.",
                    our_choice(
                        "Kuhn says only that the higher card wins, and Szafron et al. do not \
                         mention showing cards.",
                    ),
                ),
            ],
        })
    });
    &SCHEMA
}

/// The options and rules of Leduc hold'em. Only the defaults, which are the
/// game of the paper, can be played yet.
pub fn leduc() -> &'static Schema {
    static SCHEMA: LazyLock<Schema> =
        LazyLock::new(|| {
            let rules = "p. 2, \"Leduc Hold 'Em\"";
            let betting = "p. 2, section 2, on betting and the showdown";
            let defaults = [
                (one(2), southey_at("p. 1, section 2, first paragraph")),
                (one(3), southey_at(rules)),
                (one(2), southey_at(rules)),
                (one(1), southey_at(rules)),
                (list(&[2, 4]), southey_at(rules)),
                (
                    list(&[2, 2]),
                    southey_at("p. 2, \"Leduc Hold 'Em\" and Figure 1"),
                ),
            ];
            checked(Definition {
                id: LEDUC,
                name: "Leduc hold'em",
                sources: vec![SOUTHEY_2005],
                options: options(defaults),
                misfits: |_| vec![],
                rules: vec![
                rule(
                    "Each player gets one card, which nobody else sees. Before the second \
                     betting round, one card is laid open for all.",
                    southey_at(rules),
                ),
                rule(
                    "The cards are called jack, queen and king, in rising order, of hearts and \
                     spades.",
                    our_choice("Southey et al. name neither the cards nor the suits."),
                ),
                rule(
                    "There are two betting rounds, in which the players take turns. Without a \
                     bet to answer, a player checks, which costs nothing, or bets. A bet or \
                     raise is answered with a fold, which gives up, with a call, which adds what \
                     is missing to match the other player, or, while the limit allows, with a \
                     raise, which matches and adds more.",
                    southey_at(
                        "p. 2, section 2, on betting, where a check is a call of nothing, and \
                         \"Leduc Hold 'Em\"",
                    ),
                ),
                rule(
                    "Two checks or a call end the round. A fold ends the deal.",
                    southey_at("p. 2, section 2, on betting, and Figure 1"),
                ),
                rule("The first player begins the first round.", southey_at("p. 2, Figure 1")),
                rule(
                    "The first player begins the second round, too.",
                    our_choice("The text does not say it. Figure 1 shows one round only."),
                ),
                rule(
                    "A player may not fold when there is nothing to call.",
                    our_choice(
                        "Southey et al., p. 2, allow it in the text, but call it dominated and \
                         leave it out of Figure 1.",
                    ),
                ),
                rule(
                    "A player who folds loses the pot to the other. If nobody folds, both show \
                     their cards and the strongest hand wins the pot.",
                    southey_at(betting),
                ),
                rule(
                    "A card of the same rank as the open card beats any other. Otherwise the \
                     higher rank wins. Suits do not count.",
                    our_choice("Southey et al. say only \"the strongest poker hand\", p. 2."),
                ),
                rule(
                    "Equal hands share the pot equally.",
                    our_choice("Southey et al. do not mention equal hands."),
                ),
            ],
            })
        });
    &SCHEMA
}

/// The options of the family, with the default and its citation for each, in
/// this order.
fn options(defaults: [(Value, Citation); 6]) -> Vec<OptionDefinition> {
    let texts = [
        (
            "players",
            "How many players take part.",
            Allowed::Number(2..=6),
        ),
        (
            "ranks",
            "How many different ranks the deck has, such as jack, queen and king.",
            Allowed::Number(2..=13),
        ),
        (
            "suits",
            "How many cards of each rank the deck has. With 1, the cards show no suit.",
            Allowed::Number(1..=4),
        ),
        (
            "ante",
            "How many chips each player pays before the cards are dealt.",
            Allowed::Number(1..=1_000),
        ),
        (
            "raise_sizes",
            "How many chips a bet or raise adds, one number for each betting round.",
            Allowed::Numbers {
                each: 1..=1_000,
                count: 1..=4,
            },
        ),
        (
            "raise_caps",
            "How many bets and raises all players together may make, one number for each \
             betting round. The opening bet counts.",
            Allowed::Numbers {
                each: 1..=4,
                count: 1..=4,
            },
        ),
    ];
    let options = texts.into_iter().zip(defaults);
    options
        .map(
            |((name, description, allowed), (default, citation))| OptionDefinition {
                name,
                description,
                allowed,
                default,
                citation,
                only_default_yet: true,
            },
        )
        .collect()
}

/// The names stand as a user writes them, since this is what to change.
fn kuhn_misfits(variant: &Variant) -> Vec<String> {
    let [players, ranks, suits] = ["players", "ranks", "suits"].map(|name| number(variant, name));
    let cards = ranks * suits;
    if cards <= players {
        let needed = players / suits + 1;
        return vec![format!(
            "{players} players need at least {} cards, so that one stays unseen, but there \
             are only {cards} (\"ranks\" is {ranks}); add \"ranks\": {needed}",
            players + 1
        )];
    }
    if (players, ranks) == (2, 4) {
        return vec![
            "2 players with \"ranks\": 4 are not supported yet; leave \"ranks\" at 3 or add \
             \"players\": 3"
                .to_owned(),
        ];
    }
    vec![]
}

fn checked(definition: Definition) -> Schema {
    Schema::new(definition).expect("the definition is constant and tested")
}

fn one(n: i64) -> Value {
    Value::Number(n)
}

fn list(numbers: &[i64]) -> Value {
    Value::Numbers(numbers.to_vec())
}

fn rule(text: &'static str, citation: Citation) -> Rule {
    Rule { text, citation }
}

fn kuhn_at(place: &'static str) -> Citation {
    Citation::Source { key: "Kuhn", place }
}

fn szafron_at(place: &'static str) -> Citation {
    Citation::Source {
        key: "Szafron",
        place,
    }
}

fn southey_at(place: &'static str) -> Citation {
    Citation::Source {
        key: "Southey",
        place,
    }
}

fn our_choice(reason: &'static str) -> Citation {
    Citation::OurChoice { reason }
}
