"""The tests must run against the installed file. The source folder would hide what is missing in it."""

import importlib.metadata
from pathlib import Path

import cardshark


def test_the_installed_package_is_tested():
    assert "site-packages" in Path(cardshark.__file__).parts


def test_no_other_environment_shares_an_installed_file():
    files = [file for file in Path(cardshark.__file__).parent.rglob("*") if file.is_file()]
    shared = [file.name for file in files if file.stat().st_nlink != 1]
    assert files and not shared, "a change in one environment would reach the others; install with uv pip install --no-cache --link-mode copy"


def test_the_binding_and_the_package_have_one_version():
    assert cardshark.__version__ == importlib.metadata.version("cardshark")
