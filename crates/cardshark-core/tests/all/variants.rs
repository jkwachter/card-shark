//! Options, variants and what is refused, with a game that does not exist.

use cardshark_core::variant::*;

fn definition() -> Definition {
    Definition {
        id: "war",
        name: "War",
        sources: vec![Source {
            key: "book",
            title: "A Book of Games",
            address: Some("https://example.org/book"),
            accessed: "2026-12-19",
        }],
        options: vec![
            OptionDefinition {
                name: "seats",
                description: "How many players take part.",
                allowed: Allowed::Number(2..=6),
                default: Value::Number(2),
                citation: Citation::Source {
                    key: "book",
                    place: "p. 3",
                },
                only_default_yet: true,
            },
            OptionDefinition {
                name: "stakes",
                description: "Chips for each round.",
                allowed: Allowed::Numbers {
                    each: 1..=9,
                    count: 1..=3,
                },
                default: Value::Numbers(vec![2, 4]),
                citation: Citation::OurChoice {
                    reason: "The book names no stakes.",
                },
                only_default_yet: false,
            },
        ],
        misfits: |_| vec![],
        rules: vec![Rule {
            text: "The higher card wins.",
            citation: Citation::Source {
                key: "book",
                place: "p. 4",
            },
        }],
    }
}

#[test]
fn every_gap_in_a_definition_is_refused() {
    assert!(Schema::new(definition()).is_ok());
    type Spoil = fn(&mut Definition);
    let cases: [(Spoil, &str); 18] = [
        (|d| d.id = "", "the id is empty"),
        (|d| d.name = " ", "the name is empty"),
        (
            |d| d.sources[0].title = "",
            "the title of source \"book\" is empty",
        ),
        (
            |d| d.sources[0].accessed = "",
            "the access date of source \"book\" is empty",
        ),
        (
            |d| d.sources[0].address = Some(""),
            "the address of source \"book\" is empty",
        ),
        (
            |d| d.sources.push(d.sources[0].clone()),
            "source \"book\" occurs twice",
        ),
        (
            |d| {
                d.sources.push(d.sources[0].clone());
                d.sources[1].key = "";
            },
            "the key of a source is empty",
        ),
        (|d| d.options[0].name = "", "the name of an option is empty"),
        (
            |d| d.options[0].name = "stakes",
            "option \"stakes\" occurs twice",
        ),
        (
            |d| d.options[1].description = "\n",
            "the description of option \"stakes\" is empty",
        ),
        (
            |d| d.options[0].default = Value::Number(7),
            "the default of option \"seats\" is 7, but must be a whole number from 2 to 6",
        ),
        (
            |d| d.options[0].default = Value::Numbers(vec![2]),
            "the default of option \"seats\" is [2], but must be a whole number from 2 to 6",
        ),
        (
            |d| {
                d.options[0].citation = Citation::Source {
                    key: "book",
                    place: "",
                }
            },
            "the place in the citation of option \"seats\" is empty",
        ),
        (
            |d| {
                d.options[0].citation = Citation::Source {
                    key: "web",
                    place: "p. 1",
                }
            },
            "option \"seats\" cites \"web\", which is not a source",
        ),
        (
            |d| d.options[1].citation = Citation::OurChoice { reason: "" },
            "the reason for our choice in option \"stakes\" is empty",
        ),
        (|d| d.rules[0].text = "", "the text of rule 1 is empty"),
        (
            |d| d.rules[0].citation = Citation::OurChoice { reason: " " },
            "the reason for our choice in rule 1 is empty",
        ),
        (
            |d| {
                d.rules[0].citation = Citation::Source {
                    key: "",
                    place: "p. 1",
                }
            },
            "rule 1 cites \"\", which is not a source",
        ),
    ];
    for (spoil, message) in cases {
        let mut spoiled = definition();
        spoil(&mut spoiled);
        let error = Schema::new(spoiled).unwrap_err();
        assert!(error.to_string().starts_with("the definition of "));
        assert_eq!(error.problems, [message]);
    }
}

/// Games cite several sources, and one without any must not cite at all.
#[test]
fn every_citation_names_one_of_the_sources() {
    let mut game = definition();
    game.sources.push(Source {
        key: "web",
        ..game.sources[0].clone()
    });
    assert!(Schema::new(game.clone()).is_ok());
    game.sources.clear();
    assert_eq!(
        Schema::new(game).unwrap_err().problems,
        [
            "option \"seats\" cites \"book\", which is not a source",
            "rule 1 cites \"book\", which is not a source"
        ]
    );
}

#[test]
fn values_that_do_not_fit_together_are_refused() {
    let mut war = definition();
    war.options[0].only_default_yet = false;
    war.misfits = |variant| {
        let both = (variant.get("seats"), variant.get("stakes"));
        let wrong = both == (Some(&Value::Number(3)), Some(&Value::Numbers(vec![2, 4])));
        wrong
            .then(|| "three need other stakes".to_owned())
            .into_iter()
            .collect()
    };
    let schema = Schema::new(war.clone()).unwrap();
    let seats = |n| ("seats", Value::Number(n));
    assert!(schema.variant(&[seats(4)]).is_ok());
    assert!(schema
        .variant(&[seats(3), ("stakes", Value::Numbers(vec![1]))])
        .is_ok());
    let error = schema.variant(&[seats(3)]).unwrap_err();
    assert_eq!(error.problems, ["three need other stakes"]);
    // The defaults must fit together, too.
    war.options[0].default = Value::Number(3);
    let error = Schema::new(war).unwrap_err();
    assert_eq!(error.problems, ["three need other stakes"]);
}

#[test]
fn a_variant_holds_the_values_and_refuses_others() {
    let schema = Schema::new(definition()).unwrap();
    let default = schema.default_variant();
    assert_eq!(default.game(), "war");
    assert_eq!(default.get("seats"), Some(&Value::Number(2)));
    assert_eq!(default.get("chairs"), None);

    let stakes = |list: &[i64]| ("stakes", Value::Numbers(list.to_vec()));
    let higher = schema.variant(&[stakes(&[3])]).unwrap();
    assert_eq!(higher.get("stakes"), Some(&Value::Numbers(vec![3])));
    assert_ne!(higher, default);
    let same = [stakes(&[2, 4]), ("seats", Value::Number(2))];
    assert_eq!(schema.variant(&same), Ok(default));

    let range = "must be a list of 1 to 3 whole numbers, each from 1 to 9";
    let refused = [
        (
            vec![("seats", Value::Number(3))],
            "option \"seats\" = 3 is not supported yet; leave it at 2".to_owned(),
        ),
        (
            vec![("seats", Value::Number(7))],
            "option \"seats\" is 7, but must be a whole number from 2 to 6; \
             for now, only 2 is supported"
                .into(),
        ),
        (
            vec![stakes(&[])],
            format!("option \"stakes\" is [], but {range}"),
        ),
        (
            vec![stakes(&[0])],
            format!("option \"stakes\" is [0], but {range}"),
        ),
        (
            vec![stakes(&[1; 4])],
            format!("option \"stakes\" is [1, 1, 1, 1], but {range}"),
        ),
        (
            vec![("stakes", Value::Number(2))],
            format!("option \"stakes\" is 2, but {range}"),
        ),
        (
            vec![stakes(&[1]), stakes(&[1])],
            "option \"stakes\" is given twice".into(),
        ),
        (
            vec![("chairs", Value::Number(2))],
            "there is no option \"chairs\"; there are: seats, stakes".into(),
        ),
    ];
    for (changes, message) in refused {
        assert_eq!(schema.variant(&changes).unwrap_err().problems, [message]);
    }
    let error = schema.variant(&[stakes(&[0]), ("seats", Value::Number(3))]);
    println!("{}", error.unwrap_err());
}

#[test]
fn better_texts_leave_the_variant_as_it_is() {
    let mut other = definition();
    other.name = "Battle";
    other.sources[0].key = "page";
    for option in &mut other.options {
        option.description = "Better.";
        option.citation = Citation::OurChoice { reason: "Other." };
    }
    other.rules.clear();
    let variants = [definition(), other].map(|d| Schema::new(d).unwrap().default_variant());
    assert_eq!(variants[0], variants[1]);
}
