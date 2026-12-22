"""Breaks every rule of ci/wheel_check.py once. Run by ci/wheel.py."""

import contextlib
import re
import sys
import tempfile
import unittest
import unittest.mock
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.dont_write_bytecode = True
import wheel  # noqa: E402
import wheel_check  # noqa: E402
from python_tests import Stop  # noqa: E402

INFO = "cardshark-0.1.0.dist-info"
GOOD = {
    "cardshark/__init__.py": "",
    "cardshark/_native.pyd": "binary",
    f"{INFO}/METADATA": "Name: cardshark\nRequires-Dist: numpy>=1.26\n",
    f"{INFO}/licenses/LICENSE": "text",
    f"{INFO}/licenses/NOTICE": "text",
    f"{INFO}/licenses/licenses/pyo3-0.30.1_LICENSE-MIT": "text",
    f"{INFO}/licenses/licenses/rust-library_COPYRIGHT.html": "text",
}


class Content(unittest.TestCase):
    def check(self, changes: dict[str, str | None], name: str = "cardshark-0.1.0-cp311-abi3-win_amd64.whl") -> None:
        with tempfile.TemporaryDirectory() as folder:
            with zipfile.ZipFile(Path(folder) / name, "w") as file:
                for inside, text in {**GOOD, **changes}.items():
                    if text is not None:
                        file.writestr(inside, text)
            wheel_check.check_content(Path(folder) / name, ["pyo3-0.30.1"], Path("C:/Users/somebody"))

    def test_a_good_file_passes(self):
        self.check({})

    def test_each_fault_is_named(self):
        for word, changes in (
            ("contains tests/test_native.py", {"tests/test_native.py": ""}),
            ("contains cardshark/notes.txt", {"cardshark/notes.txt": ""}),
            ("no licence text of LICENSE", {f"{INFO}/licenses/LICENSE": None}),
            ("no licence text of NOTICE", {f"{INFO}/licenses/NOTICE": None}),
            ("no licence text of pyo3-0.30.1", {f"{INFO}/licenses/licenses/pyo3-0.30.1_LICENSE-MIT": None}),
            ("no licence text of pyo3-0.30.1", {f"{INFO}/licenses/licenses/pyo3-0.30.1_LICENSE-MIT": None, f"{INFO}/licenses/licenses/pyo3-0.30.1_COPYRIGHT": "see LICENSE"}),
            ("no licence text of rust-library", {f"{INFO}/licenses/licenses/rust-library_COPYRIGHT.html": None}),
            ("folder of this computer in cardshark/_native.pyd", {"cardshark/_native.pyd": r"at c:\users\Somebody\x.rs"}),
            (f"folder of this computer in {INFO}/sbom.json", {f"{INFO}/sbom.json": "file:///C:/Users/somebody/x"}),
            ("need only RUNTIME", {f"{INFO}/METADATA": "Requires-Dist: numpy>=1.26\nRequires-Dist: torch\n"}),
            ("need only RUNTIME", {f"{INFO}/METADATA": "Name: cardshark\n"}),
        ):
            with self.subTest(word), self.assertRaises(Stop) as caught:
                self.check(changes)
            self.assertIn(word, str(caught.exception))

    def test_one_file_for_every_python(self):
        with self.assertRaisesRegex(Stop, "every Python from 3.11"):
            self.check({}, "cardshark-0.1.0-cp311-cp311-win_amd64.whl")


class Import(unittest.TestCase):
    def probe(self, code: str) -> float:
        with tempfile.TemporaryDirectory() as folder:
            (Path(folder) / "cardshark.py").write_text(code, encoding="utf-8")
            start = f"import sys; sys.path.insert(0, {folder!r})\n"
            with unittest.mock.patch.object(wheel_check, "PROBE", start + wheel_check.PROBE):
                return wheel_check.probe([sys.executable, "-I", "-B"])

    def test_a_good_package_passes(self):
        self.assertLess(self.probe("import json, socket, subprocess"), 1)

    def test_each_fault_is_named(self):
        quiet = "import contextlib\nwith contextlib.suppress(Exception):\n    "
        for word, code in (
            ("socket.connect", quiet + "import socket; socket.socket().connect(('127.0.0.1', 9))"),
            ("socket.getaddrinfo", quiet + "import socket; socket.getaddrinfo('localhost', 80)"),
            ("subprocess.Popen", quiet + "import subprocess, sys; subprocess.run([sys.executable, '-c', ''])"),
            ("os.system", quiet + "import os; os.system('')"),
            ("import torch", quiet + "import torch"),
            ("import jax", quiet + "import jax.numpy"),
            ("import pyspiel", quiet + "import pyspiel"),
            ("No module named 'forgotten'", "import forgotten"),
            ("takes 1.", "import time; time.sleep(1.05)"),
        ):
            with self.subTest(word), self.assertRaises(Stop) as caught:
                self.probe(code)
            self.assertIn(word, str(caught.exception))


class Licences(unittest.TestCase):
    def tree(self, text: str):
        return unittest.mock.patch.object(wheel, "run", return_value=unittest.mock.Mock(stdout=text))

    def test_only_licences_that_fit_ours(self):
        with self.tree("cardshark-py v0.1.0 (C:/here)|Apache-2.0\nstrict v1.0.0|GPL-3.0-only\n"), self.assertRaisesRegex(Stop, "strict has the licence GPL-3.0-only"):
            wheel.shipped()

    def test_the_list_of_p29_and_how_expressions_combine(self):
        for expression in ("MIT", "(MIT OR Apache-2.0) AND Unicode-3.0", "Apache-2.0 WITH LLVM-exception", "BSD-3-Clause OR GPL-2.0", "Zlib"):
            self.assertTrue(wheel.permitted(expression), expression)
        for expression in ("GPL-3.0-only", "MIT AND GPL-3.0", "MPL-2.0", "(MIT OR Apache-2.0) AND LGPL-2.1", "", "__import__"):
            self.assertFalse(wheel.permitted(expression), expression)

    def test_a_licence_that_cannot_be_read_is_refused_by_name(self):
        for licence in ("MIT or Apache-2.0", "MIT AND", "(MIT", "MIT Apache-2.0", "MIT (Apache-2.0)", "MIT OR ()", "__import__('os')"):
            with self.tree(f"odd v1.0.0|{licence}\n"), self.assertRaisesRegex(Stop, f"odd has the licence {re.escape(repr(licence))}, which is no SPDX"):
                wheel.shipped()
        self.assertFalse(wheel.permitted("MIT/Apache-2.0"))

    def test_every_crate_needs_a_source(self):
        with self.tree("gone v9.9.9|MIT\n"), contextlib.suppress(ValueError):
            self.fail(wheel.shipped())


if __name__ == "__main__":
    unittest.main()
