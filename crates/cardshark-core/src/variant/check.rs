use super::{Citation, Definition};

/// One sentence for everything that is wrong with a definition.
pub(super) fn problems(game: &Definition) -> Vec<String> {
    let mut found = Vec::new();
    let mut filled = |what: String, text: &str| {
        if text.trim().is_empty() {
            found.push(format!("{what} is empty"));
        }
    };
    filled("the id".into(), game.id);
    filled("the name".into(), game.name);
    for source in &game.sources {
        let key = source.key;
        filled("the key of a source".into(), key);
        filled(format!("the title of source {key:?}"), source.title);
        filled(
            format!("the access date of source {key:?}"),
            source.accessed,
        );
        if let Some(address) = source.address {
            filled(format!("the address of source {key:?}"), address);
        }
    }
    let options = game.options.iter().map(|option| {
        let what = format!("option {:?}", option.name);
        (what, &option.citation)
    });
    let rules = game.rules.iter().enumerate().map(|(i, rule)| {
        let what = format!("rule {}", i + 1);
        (what, &rule.citation)
    });
    let cited: Vec<_> = options.chain(rules).collect();
    for option in &game.options {
        filled("the name of an option".into(), option.name);
        let what = format!("the description of option {:?}", option.name);
        filled(what, option.description);
    }
    for (i, rule) in game.rules.iter().enumerate() {
        filled(format!("the text of rule {}", i + 1), rule.text);
    }
    for (what, citation) in &cited {
        match citation {
            Citation::Source { place, .. } => {
                filled(format!("the place in the citation of {what}"), place);
            }
            Citation::OurChoice { reason } => {
                filled(format!("the reason for our choice in {what}"), reason);
            }
        }
    }

    for (what, citation) in &cited {
        if let Citation::Source { key, .. } = citation {
            if !game.sources.iter().any(|source| source.key == *key) {
                found.push(format!("{what} cites {key:?}, which is not a source"));
            }
        }
    }
    for option in &game.options {
        let (name, default, allowed) = (option.name, &option.default, &option.allowed);
        if !allowed.contains(default) {
            found.push(format!(
                "the default of option {name:?} is {default}, but must be {allowed}"
            ));
        }
    }
    let sources: Vec<_> = game.sources.iter().map(|source| source.key).collect();
    let options: Vec<_> = game.options.iter().map(|option| option.name).collect();
    for (what, names) in [("source", sources), ("option", options)] {
        for (i, name) in names.iter().enumerate() {
            if names[..i].contains(name) {
                found.push(format!("{what} {name:?} occurs twice"));
            }
        }
    }
    found
}
