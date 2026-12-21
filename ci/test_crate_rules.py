"""The crate rules must refuse what they are there to refuse."""

import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
from crate_rules import ALLOWED, problems

CORE = 'cardshark-core = { path = "../cardshark-core" }'
GAMES = 'cardshark-games = { path = "../cardshark-games" }'


CHECKED = "[profile.release]\noverflow-checks = true\n"


def check(crates: dict[str, str], lock: str = "", workspace: str = "", profile: str = CHECKED, config: str = "",
          files: dict[str, str] | None = None) -> list[str]:
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        (root / "Cargo.toml").write_text(f'[workspace]\nmembers = ["crates/*"]\n{workspace}\n{profile}')
        if config:
            (root / ".cargo").mkdir()
            (root / ".cargo/config.toml").write_text(config)
        (root / "Cargo.lock").write_text(lock)
        for name, tables in crates.items():
            (root / "crates" / name).mkdir(parents=True)
            (root / "crates" / name / "Cargo.toml").write_text(f'[package]\nname = "{name}"\n{tables}')
        for name, text in (files or {}).items():
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            (root / name).write_text(text)
        return problems(root)


class CrateRules(unittest.TestCase):
    def refused(self, *words: str, **given) -> None:
        found = check(**given)
        self.assertEqual(len(found), 1, found)
        for word in words:
            self.assertIn(word, found[0])

    def test_the_planned_graph_passes(self):
        self.assertEqual([], check({
            "cardshark-core": "",
            "cardshark-games": f"[dependencies]\n{CORE}",
            "cardshark-batch": f"[dependencies]\n{CORE}\n[dev-dependencies]\n{GAMES}",
            "cardshark-py": f'[dependencies]\n{CORE}\npyo3 = "1"',
            "cardshark-bench": f'[dev-dependencies]\n{CORE}\n{GAMES}\ncardshark-batch.path = "x"\ncardshark-algos.path = "x"',
        }))

    def test_python_in_the_core(self):
        for table in ("dependencies", "dev-dependencies", "build-dependencies", "target.'cfg(windows)'.dependencies"):
            with self.subTest(table):
                self.refused("cardshark-core -> pyo3", crates={"cardshark-core": f'[{table}]\npyo3 = "1"'})

    def test_python_under_another_name(self):
        self.refused("pyo3-ffi", crates={"cardshark-core": '[dependencies]\nharmless = { version = "1", package = "pyo3-ffi" }'})
        self.refused("pyo3", crates={"cardshark-core": "[dependencies]\nharmless.workspace = true"},
                     workspace='[workspace.dependencies]\nharmless = { version = "1", package = "pyo3" }')

    def test_python_behind_another_package(self):
        self.refused("cardshark-games -> helper -> numpy", crates={"cardshark-games": '[dependencies]\nhelper = "1"'},
                     lock='[[package]]\nname = "helper"\nsource = "registry"\ndependencies = ["numpy 0.30.0"]\n')

    def test_edges_between_our_crates(self):
        self.refused("cardshark-batch depends on cardshark-games", crates={"cardshark-batch": f"[dependencies]\n{GAMES}"})
        self.refused("cardshark-core depends on cardshark-games", crates={"cardshark-core": f"[dev-dependencies]\n{GAMES}"})
        for crate, other in (("games", "batch"), ("algos", "games"), ("algos", "py"), ("batch", "algos"), ("bench", "algos")):
            with self.subTest(f"{crate} uses {other}"):
                self.refused(f"cardshark-{crate} depends on cardshark-{other}", crates={f"cardshark-{crate}": f'[dependencies]\ncardshark-{other}.path = "x"'})

    def test_python_above_the_core(self):
        for crate in ("games", "batch", "algos"):
            for package in ("pyo3", "numpy", "cpython"):
                with self.subTest(f"{crate} uses {package}"):
                    self.refused(f"cardshark-{crate} -> {package}", crates={f"cardshark-{crate}": f'[dependencies]\n{package} = "1"'})

    def test_a_crate_in_between_that_no_list_names(self):
        """Cargo builds a crate into ours because a path points to it."""
        self.refused("testkit is new", crates={"cardshark-batch": '[dependencies]\ntestkit = { path = "../../testkit" }'},
                     lock='[[package]]\nname = "testkit"\ndependencies = ["cardshark-games"]\n[[package]]\nname = "cardshark-games"\n')

    def test_a_planned_helper_needs_permission_at_both_ends(self):
        with mock.patch.dict(ALLOWED, {"dealkit": ({"cardshark-games"}, set())}):
            self.refused("cardshark-batch depends on dealkit", crates={"cardshark-batch": '[dependencies]\ndealkit = { path = "../dealkit" }'})

    def test_the_table_leaves_no_way_round(self):
        """What a crate may use must not bring in more than the crate itself may use."""
        for crate, (normal, for_tests) in ALLOWED.items():
            for used in normal:
                self.assertLessEqual(ALLOWED[used][0], normal, f"{crate} gets these through {used}")
            for used in for_tests:
                self.assertLessEqual(ALLOWED[used][0], normal | for_tests, f"tests of {crate} get these through {used}")

    def test_the_old_spelling_of_a_table(self):
        self.refused("[dev_dependencies]", crates={"cardshark-core": f"[dev_dependencies]\n{GAMES}"})
        self.refused("[build_dependencies]", crates={"cardshark-batch": f"[target.'cfg(windows)'.build_dependencies]\n{GAMES}"})

    def test_the_checks_of_a_build_cannot_be_switched_off(self):
        self.refused("must set overflow-checks", crates={}, profile="")
        self.refused("must set overflow-checks", crates={}, profile="[profile.release]\noverflow-checks = false")
        for place in ("profile.release.package.cardshark-core", 'profile.release.package."*"', "profile.release.build-override", "profile.dev"):
            with self.subTest(place):
                self.refused("switches overflow-checks off", crates={}, profile=f"{CHECKED}[{place}]\noverflow-checks = false")
        for place in ("profile.dev", "profile.test", "profile.test.package.cardshark-core"):
            with self.subTest(place):
                self.refused("switches debug-assertions off", crates={}, profile=f"{CHECKED}[{place}]\ndebug-assertions = false")
        self.refused("[profile.bench]", crates={}, profile=f"{CHECKED}[profile.bench]\nlto = false")
        self.refused(".cargo/config.toml", crates={}, config='[build]\nrustflags = ["-C", "overflow-checks=off"]')

    def test_a_file_that_nobody_builds(self):
        files = {
            "crates/cardshark-core/src/lib.rs": "mod game;\n// mod old;\n",
            "crates/cardshark-core/src/game.rs": "#[cfg(test)]\nmod tests;\n",
            "crates/cardshark-core/src/game/tests.rs": "",
            "crates/cardshark-core/tests/alone.rs": "",
            "crates/cardshark-core/tests/all/main.rs": 'mod cards;\n#[path = "../decks/mod.rs"]\npub mod decks;\n',
            "crates/cardshark-core/tests/all/cards.rs": "",
            "crates/cardshark-core/tests/decks/mod.rs": "mod foreign;\n",
            "crates/cardshark-core/tests/decks/foreign.rs": "",
            "tests/profile/main.rs": "mod plan;\n",
            "tests/profile/plan.rs": "",
        }
        crate = {"cardshark-core": '[[test]]\nname = "profile"\npath = "../../tests/profile/main.rs"\n'}
        self.assertEqual([], check(crate, files=files))
        for place in ("crates/cardshark-core/src/old.rs", "crates/cardshark-core/tests/all/new.rs", "crates/cardshark-core/tests/decks/new.rs", "tests/new.rs"):
            with self.subTest(place):
                self.refused(place, "belongs to no program", crates=crate, files={**files, place: ""})

    def test_a_rust_test_in_the_binding(self):
        self.refused("cardshark-py/src/lib.rs has a Rust test", crates={"cardshark-py": ""},
                     files={"crates/cardshark-py/src/lib.rs": "mod tests {\n    #[test]\n    fn works() {}\n}\n"})

    def test_an_invalid_manifest_is_named(self):
        self.refused("cardshark-core", "Cargo.toml", "not valid", crates={"cardshark-core": "[dependencies"})

    def test_a_crate_nobody_planned(self):
        self.refused("cardshark-extra is new", crates={"cardshark-extra": ""})


if __name__ == "__main__":
    unittest.main()
