"""Install a local wheel with each supported tool manager and exercise the CLI."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def check_cli(binary_dir, version, root, env):
    suffix = ".exe" if os.name == "nt" else ""
    ccp = binary_dir / f"ccp{suffix}"
    mangen = binary_dir / f"ccp-mangen{suffix}"

    def run(*args):
        return subprocess.check_output(
            [str(ccp), *args], cwd=root, env=env, text=True
        )

    assert run("--version").strip() == f"ccp {version}"
    assert "Usage:" in run("--help")

    sample = root / "sample"
    sample.mkdir()
    (sample / "auth.rs").write_text("pub fn verify_authentication() {}\n", encoding="utf-8")
    assert "auth.rs" in run(str(sample), "--structure")
    run("index", str(sample))
    result = json.loads(run("search", "authentication", "--root", str(sample), "--lexical-only", "--json"))
    assert result["results"][0]["path"] == "auth.rs", result

    manuals = root / "man"
    subprocess.run([str(mangen), "--output-dir", str(manuals)], cwd=root, env=env, check=True)
    assert (manuals / "ccp.1").is_file()
    assert not (Path(env["XDG_CACHE_HOME"]) / "ccp" / "models").exists()


def check_manager(manager, wheel, version):
    with tempfile.TemporaryDirectory(prefix=f"ccp-{manager}-") as temporary:
        root = Path(temporary)
        home = root / "home"
        home.mkdir()
        binary_dir = root / "bin"
        env = dict(os.environ, HOME=str(home), USERPROFILE=str(home),
                   XDG_CACHE_HOME=str(root / "cache"), XDG_CONFIG_HOME=str(root / "config"),
                   LOCALAPPDATA=str(root / "local"), APPDATA=str(root / "roaming"),
                   PIPX_HOME=str(root / "pipx"), PIPX_BIN_DIR=str(binary_dir),
                   PIPX_MAN_DIR=str(root / "pipx-man"), UV_TOOL_DIR=str(root / "uv-tools"),
                   UV_TOOL_BIN_DIR=str(binary_dir), UV_CACHE_DIR=str(root / "uv-cache"),
                   UV_PYTHON_DOWNLOADS="never")
        if manager == "pipx":
            command = [sys.executable, "-m", "pipx"]
            install = ["install", "--python", sys.executable, "--pip-args=--no-index", str(wheel)]
        else:
            command = [sys.executable, "-m", "uv", "tool"]
            install = ["install", "--no-index", "--python", sys.executable, str(wheel)]
        subprocess.run(command + install, cwd=root, env=env, check=True)
        check_cli(binary_dir, version, root, env)
        subprocess.run(command + ["uninstall", "ccp-tree"], cwd=root, env=env, check=True)
        suffix = ".exe" if os.name == "nt" else ""
        for name in ("ccp", "ccp-mangen"):
            executable = binary_dir / f"{name}{suffix}"
            assert not executable.exists() and not executable.is_symlink()
        assert (root / "sample" / "auth.rs").is_file()
        print(f"{manager}: installation, execution and removal passed", flush=True)


if __name__ == "__main__":
    wheel = Path(sys.argv[1]).resolve(strict=True)
    for manager in ("pipx", "uv"):
        check_manager(manager, wheel, sys.argv[2])
