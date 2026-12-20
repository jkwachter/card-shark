"""The example of the README runs as it stands, against the installed package."""

import re
from pathlib import Path

README = Path(__file__).resolve().parents[2] / "README.md"


def test_the_example_of_the_readme_runs(capsys):
    examples = re.findall(r"```python\n(.*?)```", README.read_text(encoding="utf-8"), re.S)
    assert len(examples) == 1, "the README shows exactly one example"
    exec(compile(examples[0], str(README), "exec"), {})
    lines = capsys.readouterr().out.splitlines()
    assert lines[0].startswith("Seat 0 plays ")
    assert lines[-1].startswith("Chips won or lost by each seat: [")
