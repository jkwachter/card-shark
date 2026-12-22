"""What keeps OpenSpiel apart (P28): every file pinned by its hash, a new image for new pins,
and nothing of the check or of the package that names it. Run by ci/openspiel.py."""

import re
import sys
import tempfile
import unittest
import unittest.mock
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.dont_write_bytecode = True
import openspiel  # noqa: E402

ROOT = openspiel.ROOT
OWN = {"ci/openspiel.Dockerfile", "ci/openspiel.py", "ci/openspiel.txt", "ci/test_openspiel.py"}
# The only lines elsewhere that may name it, word for word: the import ban of the wheel and its test.
REFUSALS = {
    "ci/wheel_check.py": 'if event == "import" and words[0].split(".")[0] in {"torch", "jax", "jaxlib", "tensorflow", "onnxruntime", "flax", "keras", "pyspiel", "open_spiel"}:',
    "ci/test_wheel.py": '("import pyspiel", quiet + "import pyspiel"),'}


def naming(root: Path) -> list[str]:
    """Files of the check, the tests or the package with a line that names OpenSpiel, other than its refusal."""
    found = []
    for file in sorted((root / "ci").rglob("*")) + sorted((root / "python").rglob("*.py")) + [root / "pyproject.toml"]:
        name = file.relative_to(root).as_posix()
        if file.is_file() and "__pycache__" not in file.parts and name not in OWN:
            lines = [line.strip() for line in file.read_text(encoding="utf-8").splitlines() if re.search(r"open_?spiel|pyspiel", line, re.I)]
            if REFUSALS.get(name) in lines:
                lines.remove(REFUSALS[name])
            if lines:
                found.append(name)
    return found

class Apart(unittest.TestCase):
    def test_every_file_is_pinned_by_its_hash(self):
        lines = [line for line in openspiel.PINS.read_text().splitlines() if line and not line.startswith("#")]
        self.assertEqual(len(lines), 7)
        for line in lines:
            self.assertRegex(line, r"^[\w-]+==[\w.]+ --hash=sha256:[0-9a-f]{64}$")

    def test_other_pins_give_another_image(self):
        before = openspiel.image()
        with tempfile.TemporaryDirectory() as folder:
            (Path(folder) / "pins.txt").write_text("other")
            with unittest.mock.patch.object(openspiel, "PINS", Path(folder) / "pins.txt"):
                self.assertNotEqual(openspiel.image(), before)
        self.assertRegex(before, r"^cardshark-openspiel:[0-9a-f]{12}$")

    def test_neither_the_check_nor_the_package_names_it(self):
        self.assertEqual(naming(ROOT), [])

    def test_a_planted_import_anywhere_is_found(self):
        ban, case = REFUSALS["ci/wheel_check.py"], REFUSALS["ci/test_wheel.py"]
        planted = {"ci/crate_rules.py": "import openspiel\n", "ci/machine_lock.py": "import pyspiel\n", "python/tests/test_a.py": "import pyspiel\n",
                   "ci/wheel_check.py": f"    {ban}\n", "ci/test_wheel.py": f"{case}\n{case}\n", "ci/wheel.py": ban.replace("keras", "keras2") + "\n",
                   "ci/openspiel.py": "import pyspiel\n", "pyproject.toml": ""}
        with tempfile.TemporaryDirectory() as folder:
            for name, text in planted.items():
                (Path(folder) / name).parent.mkdir(parents=True, exist_ok=True)
                (Path(folder) / name).write_text(text)
            self.assertEqual(naming(Path(folder)), ["ci/crate_rules.py", "ci/machine_lock.py", "ci/test_wheel.py", "ci/wheel.py", "python/tests/test_a.py"])
            (Path(folder) / "ci/wheel_check.py").write_text(ban.replace("keras", "keras2"))
            self.assertIn("ci/wheel_check.py", naming(Path(folder)))


if __name__ == "__main__":
    unittest.main()
