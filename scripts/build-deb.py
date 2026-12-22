"""Build a Debian package from the same manylinux wheel published to PyPI."""

import argparse
import gzip
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib
import zipfile


def build_deb(source, wheel, output):
    with (source / "Cargo.toml").open("rb") as cargo:
        package = tomllib.load(cargo)["package"]
    version = package["version"]
    arch = subprocess.check_output(["dpkg", "--print-architecture"], text=True).strip()
    wheel_arch = {"amd64": "x86_64", "arm64": "aarch64"}[arch]
    if not wheel.name.startswith(f"ccp_tree-{version}-") or not wheel.name.endswith(f"_{wheel_arch}.whl"):
        raise ValueError(f"Wheel does not match Cargo version {version} and architecture {arch}")
    if "manylinux_2_28" not in wheel.name:
        raise ValueError("Debian packages require the portable manylinux_2_28 wheel")

    output.mkdir(parents=True, exist_ok=True)
    destination = output / f"ccp-tree_{version}_{arch}.deb"
    with tempfile.TemporaryDirectory(prefix="ccp-deb-") as temporary:
        work = Path(temporary)
        root = work / "package"
        binary_dir = root / "usr/bin"
        control_dir = root / "DEBIAN"
        doc_dir = root / "usr/share/doc/ccp-tree"
        manual_dir = root / "usr/share/man/man1"
        for directory in (binary_dir, control_dir, doc_dir, manual_dir):
            directory.mkdir(parents=True)

        with zipfile.ZipFile(wheel) as archive:
            for name, target in (("ccp", binary_dir / "ccp"), ("ccp-mangen", work / "ccp-mangen")):
                member = next(item for item in archive.namelist() if item.endswith(f".data/scripts/{name}"))
                target.write_bytes(archive.read(member))
                target.chmod(0o755)

        subprocess.run([str(work / "ccp-mangen"), "--output-dir", str(work / "man")], check=True)
        for manual in sorted((work / "man").glob("*.1")):
            (manual_dir / f"{manual.name}.gz").write_bytes(gzip.compress(manual.read_bytes(), mtime=0))

        shutil.copyfile(source / "LICENSE", doc_dir / "copyright")
        for name in ("README.md", "THIRD-PARTY-NOTICES.md"):
            if (source / name).is_file():
                shutil.copyfile(source / name, doc_dir / name)
        installed_size = sum((path.stat().st_size + 1023) // 1024 for path in root.rglob("*") if path.is_file())
        (control_dir / "control").write_text(
            f"Package: ccp-tree\n"
            f"Version: {version}\n"
            f"Architecture: {arch}\n"
            "Maintainer: Arad Pilevar Javid <AradPilevarJavid@users.noreply.github.com>\n"
            "Section: utils\n"
            "Priority: optional\n"
            f"Installed-Size: {installed_size}\n"
            "Depends: libc6 (>= 2.28), libgcc-s1\n"
            f"Homepage: {package['repository']}\n"
            "Description: Local-first project context and hybrid code search CLI\n"
            " Create snapshots, scaffold projects, and search indexed source code.\n",
            encoding="utf-8",
        )
        subprocess.run(["dpkg-deb", "--root-owner-group", "--build", str(root), str(destination)], check=True)
    print(destination)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--wheel", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    build_deb(args.source.resolve(), args.wheel.resolve(), args.out.resolve())
