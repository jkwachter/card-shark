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
CHECK = ["ci/check.py", "ci/container.py", "ci/python_tests.py", "ci/wheel.py", "ci/Dockerfile", "ci/python.txt", "pyproject.toml"]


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
        files = [ROOT / name for name in CHECK] + sorted((ROOT / "python/cardshark").rglob("*.py"))
        for file in files:
            self.assertIsNone(re.search(r"open_?spiel|pyspiel", file.read_text(encoding="utf-8"), re.I), file)


if __name__ == "__main__":
    unittest.main()
