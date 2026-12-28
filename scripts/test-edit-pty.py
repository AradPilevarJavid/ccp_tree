#!/usr/bin/env python3
"""Exercise edit confirmation, launcher fallback, and optional Thunar operations."""

import json
import os
from pathlib import Path
import re
import runpy
import subprocess
import sys
import tempfile
import time

setup_pty = runpy.run_path(str(Path(__file__).with_name("test-setup-pty.py")))
Terminal = setup_pty["Terminal"]
CTRL_C = setup_pty["CTRL_C"]
ENTER = setup_pty["ENTER"]
FIXTURE = Path(__file__).resolve().parent.parent / "tests/fixtures/shared-core/editor.tree"


def workspace(terminal):
    terminal.expect("Workspace: ")
    terminal.expect("\r\n")
    return Path(re.search(rb"Workspace: ([^\r\n]+)", terminal.output)[1].decode())


def wait_for(predicate):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(0.05)
    raise AssertionError("File manager operation did not complete")


def mock_launcher(binary, directory):
    source = directory / "project.tree"
    before = FIXTURE.read_bytes()
    source.write_bytes(before)
    launcher = directory / "xdg-open"
    launcher.write_text('#!/bin/sh\nprintf "%s\\n" "$@" > "$CCP_LAUNCH_RECORD"\nexit 1\n')
    launcher.chmod(0o700)
    record = directory / "launch"
    old_path = os.environ["PATH"]
    old_display = os.environ.get("DISPLAY")
    os.environ.update(PATH=f"{directory}:{old_path}", DISPLAY=":ccp-fixture", CCP_LAUNCH_RECORD=str(record))
    try:
        with Terminal(binary, directory, ["edit", str(source)]) as terminal:
            work = workspace(terminal)
            wait_for(record.is_file)
            assert record.read_text() == f"{work}\n"
            terminal.expect("Open the workspace path manually")
            terminal.answer("Choose preview", b"preview" + ENTER)
            terminal.expect("Preview: 0 path changes.")
            terminal.answer("Choose preview", CTRL_C)
            terminal.finish()
        assert not work.exists()
        assert source.read_bytes() == before
    finally:
        os.environ["PATH"] = old_path
        del os.environ["CCP_LAUNCH_RECORD"]
        if old_display is None:
            del os.environ["DISPLAY"]
        else:
            os.environ["DISPLAY"] = old_display


def thunar_call(method, *args):
    subprocess.run([
        "gdbus", "call", "--session", "--dest", "org.xfce.Thunar",
        "--object-path", "/org/xfce/FileManager", "--method", f"org.xfce.FileManager.{method}",
        *args, "", "",
    ], check=True, capture_output=True, timeout=10)


def live_thunar(binary, directory):
    source = directory / "project.tree"
    original = FIXTURE.read_bytes()
    source.write_bytes(original)
    with Terminal(binary, directory, ["edit", str(source)], columns=100) as terminal:
        work = workspace(terminal)
        subprocess.run(["gdbus", "wait", "--session", "--timeout", "10", "org.xfce.Thunar"], check=True)
        marker = (work / "src/main.rs").read_bytes()
        thunar_call("CopyTo", str(work), json.dumps(["src/main.rs"]), json.dumps(["copied.rs"]))
        wait_for((work / "copied.rs").is_file)
        thunar_call("MoveInto", str(work), json.dumps(["src/main.rs"]), str(work / "empty"))
        wait_for((work / "empty/main.rs").is_file)
        assert (work / "copied.rs").read_bytes() == marker
        assert (work / "empty/main.rs").read_bytes() == marker
        (work / "new.txt").write_text("new\n", encoding="utf-8")
        (work / "obsolete.md").unlink()
        terminal.answer("Choose preview", b"preview" + ENTER)
        terminal.expect("Preserve content from src/main.rs at copied.rs")
        terminal.expect("Preserve content from src/main.rs at empty/main.rs")
        terminal.expect("Missing placeholder for obsolete.md")
        terminal.answer("Choose preview", b"save" + ENTER)
        terminal.answer("Type remove to continue", b"remove" + ENTER)
        terminal.answer("Type yes to confirm", b"yes" + ENTER)
        terminal.finish(check_cache=False)
    assert not work.exists()
    exported = source.read_text()
    assert exported.count("// سلام 🦀") == 2
    assert "content omitted" in exported and "new.txt" in exported
    assert "obsolete.md" not in exported and "CCP-EDIT" not in exported
    print("Thunar move and copy, preview, save, and cleanup passed", flush=True)


if __name__ == "__main__":
    binary = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="ccp-edit-pty-") as directory:
        if sys.argv[2:] == ["--thunar"]:
            live_thunar(binary, Path(directory))
        else:
            assert not sys.argv[2:], "Usage: test-edit-pty.py CCP [--thunar]"
            mock_launcher(binary, Path(directory))
            print("Mock file manager launch, failure fallback, and cancellation passed", flush=True)
