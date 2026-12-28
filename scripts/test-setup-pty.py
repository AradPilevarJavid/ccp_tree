#!/usr/bin/env python3
"""Drive the real interactive setup CLI through an isolated Unix terminal."""

import errno
import fcntl
import http.server
import json
import os
import pathlib
import pty
import re
import select
import socket
import struct
import subprocess
import sys
import tempfile
import multiprocessing
import termios
import time
import tomllib


DOWN = b"\x1b[B"
ENTER = b"\r"
ESCAPE = b"\x1b"
CTRL_C = b"\x03"
AUTO_SETUP = "Set up automatically (Recommended)"
MANUAL_SETUP = "Configure manually"
SKIP_SETUP = "Skip for now"


class Terminal:
    def __init__(self, binary, directory, args, columns=64):
        self.master, self.slave = pty.openpty()
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, columns, 0, 0))
        self.original = termios.tcgetattr(self.slave)
        self.output = bytearray()
        self.offset = 0
        home = directory / "home"
        home.mkdir(exist_ok=True)
        self.config = home / ".ccprc"
        self.cache = directory / "cache"
        environment = {
            **os.environ,
            "HOME": str(home),
            "USERPROFILE": str(home),
            "XDG_CACHE_HOME": str(self.cache),
            "TERM": "xterm-256color",
            "NO_COLOR": "1",
            "LANG": "C.UTF-8",
        }

        def controlling_terminal():
            os.setsid()
            fcntl.ioctl(0, termios.TIOCSCTTY, 0)

        self.environment = environment
        self.process = subprocess.Popen(
            [str(binary), *args], cwd=directory, env=environment,
            stdin=self.slave, stdout=self.slave, stderr=self.slave,
            preexec_fn=controlling_terminal,
        )

    def read(self, timeout):
        if not select.select([self.master], [], [], timeout)[0]:
            return False
        try:
            chunk = os.read(self.master, 65536)
        except OSError as error:
            if error.errno != errno.EIO:
                raise
            return False
        self.output.extend(chunk)
        return bool(chunk)

    def expect(self, label):
        deadline = time.monotonic() + 25
        while time.monotonic() < deadline:
            match = self.output.find(label.encode(), self.offset)
            if match >= 0:
                self.offset = match + len(label.encode())
                return
            if self.process.poll() is not None and not self.read(0):
                break
            self.read(0.2)
        raise AssertionError(f"Expected {label!r}, got {self.output[-5000:]!r}")

    def send(self, keys):
        os.write(self.master, keys)

    def answer(self, label, keys=ENTER):
        self.expect(label)
        self.send(keys)

    def finish(self, check_cache=True):
        deadline = time.monotonic() + 25
        while self.process.poll() is None and time.monotonic() < deadline:
            self.read(0.2)
        assert self.process.poll() == 0, self.output[-5000:]
        while self.read(0):
            pass
        assert termios.tcgetattr(self.slave) == self.original, "terminal attributes were not restored"
        cursor = re.findall(rb"\x1b\[\?25[hl]", self.output)
        assert not cursor or cursor[-1].endswith(b"h"), "cursor left hidden"
        colors = re.findall(rb"\x1b\[([0-9;]*)m", self.output)
        assert all(not any(30 <= int(part) <= 38 or 40 <= int(part) <= 48 or 90 <= int(part) <= 107 for part in value.split(b";") if part) for value in colors), colors
        if check_cache:
            assert not self.cache.exists(), "setup unexpectedly created a search cache"

    def close_input(self):
        os.close(self.master)
        self.master = None
        self.process.wait(timeout=10)
        assert not self.config.exists()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait(timeout=10)
        if self.master is not None:
            os.close(self.master)
        os.close(self.slave)


def remote(binary, directory):
    with Terminal(binary, directory, ["setup", "llm"]) as terminal:
        terminal.answer("Choose a provider")
        endpoint = "https://example.invalid/" + "long-path/" * 12 + "v1"
        terminal.answer("Base endpoint URL", endpoint.encode() + ENTER)
        terminal.answer("Credential source")
        terminal.answer("API key environment variable name")
        terminal.answer("Request model list")
        terminal.answer("Model name", "m\u00f8del-example".encode() + ENTER)
        terminal.answer("Send a fixed model test prompt")
        terminal.answer("Save these settings?", DOWN + ENTER)
        terminal.finish()
        if b"Build: lexical-only" in terminal.output:
            terminal.expect("Semantic search: unavailable")
        else:
            terminal.expect("Next: ccp setup search")
        assert b"Next: ccp index --embeddings" not in terminal.output
        with terminal.config.open("rb") as config:
            llm = tomllib.load(config)["llm"]
        assert llm == {"provider": "openai-compatible", "endpoint": endpoint, "model": "m\u00f8del-example", "api_key_env": "OPENAI_API_KEY"}, llm


def local_after_failed_connection(binary, directory):
    # A bound but non-listening loopback socket guarantees connection refusal.
    with socket.socket() as port:
        port.bind(("127.0.0.1", 0))
        endpoint = f"http://127.0.0.1:{port.getsockname()[1]}"
        with Terminal(binary, directory, ["setup"]) as terminal:
            terminal.answer(MANUAL_SETUP, DOWN + ENTER)
            terminal.answer("Connect a model (not configured)")
            terminal.answer("Choose a provider", DOWN + ENTER)
            terminal.answer("Base endpoint URL", ESCAPE)
            terminal.answer("Choose a provider", DOWN + ENTER)
            terminal.answer("Base endpoint URL", b"\x7f" * len("http://127.0.0.1:11434") + endpoint.encode() + ENTER)
            terminal.answer("Request model list", b"y" + ENTER)
            terminal.expect("Cannot reach the LLM provider")
            terminal.answer("Model name", b"local-model" + ENTER)
            terminal.answer("Send a fixed model test prompt")
            terminal.answer("Save these settings?", DOWN + ENTER)
            terminal.finish()
            with terminal.config.open("rb") as config:
                llm = tomllib.load(config)["llm"]
            assert llm == {"provider": "ollama", "endpoint": endpoint, "model": "local-model"}, llm


def cancel(binary, directory):
    with Terminal(binary, directory, ["setup", "llm"]) as terminal:
        terminal.answer("Choose a provider")
        terminal.answer("Base endpoint URL", CTRL_C)
        terminal.finish()
        assert not terminal.config.exists()


def advanced(binary, directory):
    home = directory / "home"
    home.mkdir()
    config = home / ".ccprc"
    original = (
        "# Keep this comment\n"
        "llm = { provider = 'ollama', model = 'fixture-model', "
        "timeout_secs = 30, limit = 5 }\n"
    )
    config.write_text(original, encoding="utf-8")
    for save in (False, True):
        with Terminal(binary, directory, ["setup", "llm"]) as terminal:
            terminal.answer("Choose a provider", DOWN + ENTER)
            terminal.answer("Base endpoint URL")
            terminal.answer("Request model list")
            terminal.answer("Model name")
            terminal.answer("Send a fixed model test prompt")
            terminal.answer("Save these settings?", DOWN * 2 + ENTER)
            terminal.answer("Timeout in seconds", b"\x7f" * 2 + b"0" + ENTER)
            terminal.expect("LLM timeout must be between 1 and 600 seconds")
            terminal.answer("Timeout in seconds", b"\x7f" + b"45" + ENTER)
            terminal.answer("Maximum retrieved chunks", b"\x7f" + ENTER)
            terminal.answer("Context token budget", b"1024" + ENTER)
            terminal.expect("Timeout (seconds): 45")
            terminal.expect("Retrieved chunks: inherit")
            terminal.expect("Context budget (tokens): 1024")
            terminal.answer("Save these settings?", DOWN + ENTER if save else CTRL_C)
            terminal.finish()
        if not save:
            assert config.read_text(encoding="utf-8") == original
    content = config.read_text(encoding="utf-8")
    assert content.startswith("# Keep this comment\n")
    llm = tomllib.loads(content)["llm"]
    assert llm["timeout_secs"] == 45 and llm["context_tokens"] == 1024, llm
    assert "limit" not in llm, llm


def search_paths(binary, directory):
    with Terminal(binary, directory, ["setup"]) as terminal:
        terminal.answer(MANUAL_SETUP, DOWN + ENTER)
        terminal.expect("Connect a model (not configured)")
        probe = directory / "probe"
        probe.mkdir()
        status = subprocess.run(
            [str(binary), "doctor"], cwd=probe, env=terminal.environment,
            capture_output=True, check=True, timeout=15,
        ).stdout
        if b"Build: lexical-only" in status:
            terminal.answer("Set up local search (lexical only)", DOWN + ENTER)
            terminal.finish()
            terminal.expect("Semantic search: unavailable")
            assert not terminal.config.exists()
            return
        terminal.answer("Set up local search (runtime path needed)", DOWN + ENTER)
        default = terminal.cache / "ccp/models/jina-embeddings-v2-base-code/516f4baf13dec4ddddda8631e019b5737c8bc250"
        terminal.answer("Pinned model directory", b"\x7f" * len(str(default)) + b"models" + ENTER)
        terminal.answer("ONNX Runtime library path", b"runtime.so" + ENTER)
        terminal.expect(f"Model directory: {directory / 'models'}")
        terminal.expect(f"ONNX Runtime: {directory / 'runtime.so'}")
        assert not terminal.config.exists()
        terminal.answer("Save these search paths?", b"y" + ENTER)
        terminal.finish()
        with terminal.config.open("rb") as config:
            search = tomllib.load(config)["search"]
        assert search == {
            "model_dir": str(directory / "models"),
            "runtime": str(directory / "runtime.so"),
        }, search


def skip_from_main_menu(binary, directory):
    home = directory / "home"
    home.mkdir()
    config = home / ".ccprc"
    config.write_text("[malformed\n", encoding="utf-8")
    with Terminal(binary, directory, ["setup"]) as terminal:
        terminal.expect(AUTO_SETUP)
        terminal.expect(MANUAL_SETUP)
        terminal.answer(SKIP_SETUP, DOWN * 2 + ENTER)
        terminal.finish()
    assert config.read_text(encoding="utf-8") == "[malformed\n"


def back_from_manual_menu(binary, directory):
    with Terminal(binary, directory, ["setup"]) as terminal:
        terminal.answer(MANUAL_SETUP, DOWN + ENTER)
        terminal.expect("Connect a model")
        terminal.answer("Set up local search", ESCAPE)
        terminal.answer(SKIP_SETUP, DOWN * 2 + ENTER)
        terminal.finish()
        assert not terminal.config.exists()


def automatic_setup(binary, directory):
    fixture_address = ("127.0.0.1", 11434)
    with socket.socket() as unavailable:
        try:
            unavailable.bind(fixture_address)
        except OSError as error:
            if error.errno != errno.EADDRINUSE:
                raise
            print("automatic_setup: fixture port occupied, skipping local service checks", flush=True)
            return False
        with Terminal(binary, directory, ["setup"]) as terminal:
            terminal.answer(SKIP_SETUP)  # Enter chooses the highlighted default.
            terminal.expect("Could not list local Ollama models")
            terminal.answer(SKIP_SETUP, DOWN * 2 + ENTER)
            terminal.finish()
            assert not terminal.config.exists()

    class ModelLists(FixtureOllama):
        def do_GET(self):
            assert self.path == "/api/tags"
            self.respond({"models": [{"name": model} for model in next(self.server.model_lists)]})

    with http.server.HTTPServer(fixture_address, ModelLists) as server:
        server.model_lists = iter([[], ["fixture-model"], ["another-model", "fixture-model"]])
        process = multiprocessing.get_context("fork").Process(target=server.serve_forever)
        process.start()
        try:
            with Terminal(binary, directory, ["setup"]) as terminal:
                terminal.answer(AUTO_SETUP)
                terminal.expect("Ollama has no installed models")
                terminal.answer(SKIP_SETUP, DOWN * 2 + ENTER)
                terminal.finish()
                assert not terminal.config.exists()

            with Terminal(binary, directory, ["setup"]) as terminal:
                terminal.answer(AUTO_SETUP)
                terminal.expect("Model: fixture-model")
                terminal.answer("Save these settings?")
                terminal.answer(SKIP_SETUP, DOWN * 2 + ENTER)
                terminal.finish()
                assert not terminal.config.exists()

            with Terminal(binary, directory, ["setup"]) as terminal:
                terminal.answer(AUTO_SETUP)
                terminal.answer("Choose an installed Ollama model", DOWN + ENTER)
                terminal.expect("Model: fixture-model")
                terminal.answer("Save these settings?", b"y" + ENTER)
                terminal.finish()
                with terminal.config.open("rb") as config:
                    assert tomllib.load(config)["llm"] == {
                        "provider": "ollama",
                        "endpoint": "http://127.0.0.1:11434",
                        "model": "fixture-model",
                    }

            with Terminal(binary, directory, ["setup"]) as terminal:
                terminal.answer(AUTO_SETUP)
                terminal.expect("Provider already configured: Local Ollama")
                terminal.answer(SKIP_SETUP, DOWN * 2 + ENTER)
                terminal.finish()
        finally:
            process.terminate()
            process.join(timeout=10)


def masked_cancel(binary, directory):
    with Terminal(binary, directory, ["setup", "llm"]) as terminal:
        terminal.answer("Choose a provider")
        terminal.answer("Base endpoint URL", b"https://example.invalid/v1" + ENTER)
        terminal.answer("Credential source", DOWN + ENTER)
        secret = b"fixture-secret-123"
        terminal.answer("API key", secret + ENTER)
        terminal.answer("Request model list", CTRL_C)
        terminal.finish()
        assert secret not in terminal.output
        assert not terminal.config.exists()


def eof(binary, directory):
    with Terminal(binary, directory, ["setup", "llm"]) as terminal:
        terminal.expect("Choose a provider")
        terminal.close_input()



class FixtureOllama(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path != "/api/tags":
            self.send_error(404)
            return
        self.respond({"models": [{"name": "fixture-model"}]})

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path == "/api/show":
            assert body["model"] == "fixture-model"
            response = {"model_info": {"general.architecture": "llama"}}
        elif self.path == "/api/chat":
            assert body["model"] == "fixture-model"
            user_message = body["messages"][1]["content"]
            if user_message == 'Return {"ok":true}.':
                response = {"message": {"content": '{"ok":true}'}}
            else:
                evidence = json.loads(user_message)["evidence"]
                assert evidence[0]["source"] == "fn check_token() {}", evidence
                response = {"message": {"content": json.dumps({"insufficient_evidence": False, "claims": [{"text": "The function is empty.", "evidence": [1]}]})}}
        else:
            self.send_error(404)
            return
        self.respond(response)

    def respond(self, response):
        payload = json.dumps(response).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def log_message(self, *_):
        pass


def full_workflow(binary, directory, model_dir, runtime):
    """Optional release gate using real pinned assets and a fixture-only LLM."""
    with http.server.HTTPServer(("127.0.0.1", 0), FixtureOllama) as server:
        endpoint = f"http://127.0.0.1:{server.server_port}"
        process = multiprocessing.get_context("fork").Process(target=server.serve_forever)
        process.start()
        try:
            with Terminal(binary, directory, ["setup", "llm"]) as terminal:
                terminal.answer("Choose a provider", DOWN + ENTER)
                terminal.answer("Base endpoint URL", b"\x7f" * len("http://127.0.0.1:11434") + endpoint.encode() + ENTER)
                terminal.answer("Request model list", b"y" + ENTER)
                terminal.answer("Choose model", DOWN + ENTER)
                terminal.answer("Send a fixed model test prompt", b"y" + ENTER)
                terminal.expect("Verification: verified")
                terminal.answer("Save these settings?", DOWN + ENTER)
                terminal.finish()
            with Terminal(binary, directory, ["setup", "search"]) as terminal:
                default = terminal.cache / "ccp/models/jina-embeddings-v2-base-code/516f4baf13dec4ddddda8631e019b5737c8bc250"
                terminal.answer("Pinned model directory", b"\x7f" * len(str(default)) + str(model_dir).encode() + ENTER)
                terminal.answer("ONNX Runtime library path", str(runtime).encode() + ENTER)
                terminal.answer("Save these search paths?", b"y" + ENTER)
                terminal.finish()
                environment = terminal.environment
            repo = directory / "repo"
            repo.mkdir()
            (repo / "auth.rs").write_text("fn check_token() {}\n", encoding="utf-8")

            def run(*args):
                result = subprocess.run([str(binary), *args], cwd=repo, env=environment, text=True, capture_output=True, timeout=120)
                assert result.returncode == 0, (args, result.stdout, result.stderr)
                return result.stdout

            run("index", "--embeddings")
            status = run("doctor")
            assert "Vectors: complete and valid" in status, status
            answer = run("explain", "check token")
            assert "The function is empty." in answer and "auth.rs:1-1" in answer, answer
        finally:
            process.terminate()
            process.join(timeout=10)
        print("full_workflow: passed", flush=True)


def main():
    binary = pathlib.Path(sys.argv[1]).resolve(strict=True)
    for scenario in (
        remote, local_after_failed_connection, cancel, advanced, search_paths,
        skip_from_main_menu, back_from_manual_menu, automatic_setup, masked_cancel, eof,
    ):
        with tempfile.TemporaryDirectory(prefix="ccp-setup-pty-") as directory:
            if scenario(binary, pathlib.Path(directory)) is not False:
                print(f"{scenario.__name__}: passed", flush=True)
    if len(sys.argv) == 4:
        with tempfile.TemporaryDirectory(prefix="ccp-setup-full-") as directory:
            full_workflow(binary, pathlib.Path(directory), pathlib.Path(sys.argv[2]).resolve(strict=True), pathlib.Path(sys.argv[3]).resolve(strict=True))
    elif len(sys.argv) != 2:
        raise SystemExit("Usage: test-setup-pty.py CCP [MODEL_DIR RUNTIME_LIBRARY]")


if __name__ == "__main__":
    main()
