"""Validate the manifest, then assemble and verify the YaJarvis release asset."""
import hashlib
import json
import re
import struct
import tomllib
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
DIST = ROOT / "dist"
TARGET = ROOT / "target/aarch64-unknown-linux-musl/release"
ARCHIVE = DIST / "jarvis-plugin-arm64.zip"


def check_fields(fields):
    keys = [field["key"] for field in fields]
    assert len(set(keys)) == len(keys)
    for field in fields:
        assert re.fullmatch(r"[a-zA-Z0-9_.-]{1,64}", field["key"])
        assert field["label"]
        if field["type"] == "bool":
            assert field["default"] is False
        elif field["type"] == "select":
            assert field["default"] in field["options"]
            assert len(set(field["options"])) == len(field["options"])
        elif field["type"] == "table":
            assert field["default"] == [] and field["max_items"] == 16
            assert field["fields"]
            check_fields(field["fields"])
            assert {col["key"] for col in field["columns"]} <= {item["key"] for item in field["fields"]}
        else:
            assert field["type"] == "text"


def validate():
    manifest = json.loads((ROOT / "plugin.json").read_bytes())
    package = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]
    assert manifest["version"] == package["version"]
    assert manifest["id"] == manifest["main"] == package["name"] == "station2-light"
    assert manifest["kind"] == "rust" and manifest["arch"] == "arm64"
    assert manifest["category"] == "system" and manifest["api"] == 1
    assert manifest["min_core"] == "0.11.2"
    assert manifest["permissions"] == [] and manifest["provides"] == ["events"]
    actions = manifest["actions"]
    assert 1 <= len(actions) <= 16
    assert len({a["id"] for a in actions}) == len(actions)
    for action in actions:
        assert re.fullmatch(r"[a-z0-9][a-z0-9-]{1,31}", action["id"])
        assert 1 <= len(action["label"]) <= 120
    check_fields(manifest["settings"])
    assert manifest["icon"] == "light.svg" and (ROOT / manifest["icon"]).stat().st_size <= 16384
    assert (ROOT / "plugin.json").stat().st_size <= 256 * 1024
    elf = TARGET / manifest["main"]
    data = elf.read_bytes()
    assert data[:6] == b"\x7fELF\x02\x01" and struct.unpack_from("<H", data, 18)[0] == 183
    # Reject dynamic executables with an interpreter dependency (PT_INTERP).
    offset = struct.unpack_from("<Q", data, 32)[0]
    size, count = struct.unpack_from("<HH", data, 54)
    assert count > 0 and size >= 56 and offset + size * count <= len(data)
    assert all(struct.unpack_from("<I", data, offset + i * size)[0] != 3 for i in range(count))
    return elf


def package():
    if not __debug__:
        raise RuntimeError("Run without -O so validation is active.")
    elf = validate()
    files = [ROOT / f for f in ("plugin.json", "light.svg", "README.txt", "LICENSE", "THIRD-PARTY.txt")]
    files.append(elf)
    assert sum(p.stat().st_size for p in files) <= 48 * 1024 * 1024
    DIST.mkdir(exist_ok=True)
    with zipfile.ZipFile(ARCHIVE, "w") as archive:
        for path in files:
            assert not path.is_symlink() and path.is_file()
            info = zipfile.ZipInfo(path.name)
            info.create_system = 3
            info.external_attr = (0o100755 if path == elf else 0o100644) << 16
            archive.writestr(info, path.read_bytes(), compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    with zipfile.ZipFile(ARCHIVE) as archive:
        assert archive.testzip() is None
        assert archive.namelist() == [p.name for p in files]
        assert all(archive.read(p.name) == p.read_bytes() for p in files)
    assert ARCHIVE.stat().st_size <= 24 * 1024 * 1024
    digest = hashlib.sha256(ARCHIVE.read_bytes()).hexdigest()
    (DIST / "SHA256SUMS.txt").write_text(f"{digest}  {ARCHIVE.name}\n", encoding="ascii")
    print(digest, ARCHIVE.name)


if __name__ == "__main__":
    package()
