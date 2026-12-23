"""Run the actual ZIP on a Linux build host without a framebuffer, using QEMU."""
import json
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path


def rpc(process, method, params=None):
    raw = json.dumps(dict(method=method, params=params), ensure_ascii=False).encode()
    data = struct.pack("<I", len(raw)) + raw
    for part in (data[:2], data[2:5], data[5:]):
        process.stdin.write(part)
        process.stdin.flush()
    if method == "shutdown":
        return
    prefix = process.stdout.read(4)
    assert len(prefix) == 4
    length = struct.unpack("<I", prefix)[0]
    assert 0 < length < 4096
    reply = json.loads(process.stdout.read(length))
    assert set(reply) in ({"result"}, {"error"})
    return reply


def smoke(archive_path):
    if not __debug__ or Path("/dev/fb0").exists():
        raise RuntimeError("Use a build host without fb0 and run without -O.")
    qemu = shutil.which("qemu-aarch64")
    assert qemu, "Install qemu-user"
    with tempfile.TemporaryDirectory() as directory:
        with zipfile.ZipFile(archive_path) as archive:
            assert sorted(archive.namelist()) == [
                "LICENSE", "README.txt", "THIRD-PARTY.txt", "light.svg", "plugin.json", "station2-light"
            ]
            manifest = json.loads(archive.read("plugin.json"))
            exe = Path(directory) / "station2-light"
            exe.write_bytes(archive.read(exe.name))
            exe.chmod(0o700)

        def run():
            return subprocess.Popen([qemu, str(exe)], cwd=directory, env={},
                                    stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)

        with run() as p:
            assert "error" in rpc(p, "init", dict(api=1, info={"model": "midi"}, settings={}))
            assert p.wait(timeout=3) == 0

        cfg = {s["key"]: s["default"] for s in manifest["settings"]}
        with run() as p:
            assert rpc(p, "init", dict(api=1, info={"model": "station2"}, settings=cfg)) == {
                "result": {"api": 1, "tools": []}
            }
            for action in manifest["actions"]:
                name = action["id"]
                reply = rpc(p, "panel.action", dict(action=name, step="", value=""))
                if name in ("status", "off", "profile-code"):
                    assert reply["result"]["message"]
                else:
                    assert "fb0" in reply["error"]
            assert rpc(p, "configure", dict(cfg, automatic=True)) == {"result": None}
            for profile, source in (("x", "алиса"), ("hello", "слово")):
                for kind in ("listening", "thinking", "speaking_start", "speaking_end", "ended"):
                    reply = rpc(p, "event", {"type": "dialog." + kind, "profile": profile,
                                             "source": source if kind == "listening" else ""})
                    assert reply == {"result": None}
            assert "fb0" in rpc(p, "panel.action", dict(action="status"))["result"]["message"]
            code = rpc(p, "panel.action", dict(action="profile-code"))["result"]["message"]
            assert code.startswith("4F9F-2CAB") and "hello" not in code
            cfg.update(automatic=True, profiles=[dict(code="4F9F-2CAB", tone="Зелёный")])
            assert rpc(p, "configure", cfg) == {"result": None}
            assert "уже есть" in rpc(p, "panel.action", dict(action="profile-code"))["result"]["message"]
            rpc(p, "shutdown")
            assert p.wait(timeout=3) == 0
            assert not p.stdout.read() and not p.stderr.read()
        assert list(Path(directory).iterdir()) == [exe]
        print("ARM64 ZIP (QEMU): handshake, model gate, 8 actions, missing driver, 10 events, profile settings, shutdown OK")


if __name__ == "__main__":
    signal.alarm(40)
    smoke(sys.argv[1] if len(sys.argv) > 1 else "dist/jarvis-plugin-arm64.zip")
