"""For every test of the check. The tests in python/close do without it."""

import os

import pytest


@pytest.fixture(scope="module", autouse=True)  # not the session: one call may also name files of python/close
def no_wait_for_the_disk():
    """While another program writes, one flush can take over a second, and a test may take two. It helps only if
    the power fails, which no test here can see. That a save asks for it, test_checkpoint.py sees."""
    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(os, "fsync", lambda _file: None)
        yield
