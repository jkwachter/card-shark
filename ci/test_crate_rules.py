"""The crate rules must refuse what they are there to refuse."""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from crate_rules import problems

CORE = 'cardshark-core = { path = "../cardshark-core" }'
GAMES = 'cardshark-games = { path = "../cardshark-games" }'


def check(crates: dict[str, str], lock: str = "", workspace: str = "") -> list[str]:
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        (root / "Cargo.toml").write_text(f'[workspace]\nmembers = ["crates/*"]\n{workspace}')
        (root / "Cargo.lock").write_text(lock)
        for name, tables in crates.items():
            (root / "crates" / name).mkdir(parents=True)
            (root / "crates" / name / "Cargo.toml").write_text(f'[package]\nname = "{name}"\n{tables}')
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
                     lock='[[package]]\nname = "helper"\ndependencies = ["numpy 0.30.0"]\n')

    def test_edges_between_our_crates(self):
        self.refused("cardshark-batch depends on cardshark-games", crates={"cardshark-batch": f"[dependencies]\n{GAMES}"})
        self.refused("cardshark-core depends on cardshark-games", crates={"cardshark-core": f"[dev-dependencies]\n{GAMES}"})

    def test_a_crate_nobody_planned(self):
        self.refused("cardshark-extra is new", crates={"cardshark-extra": ""})


if __name__ == "__main__":
    unittest.main()
