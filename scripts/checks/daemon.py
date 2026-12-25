"""Measure cold initialization and control latency with the bundled recognizer."""
import json
from pathlib import Path
import socket
import struct
import tempfile
import time
from desktop import ROOT, cli, daemon, environment


def request(base, payload):
    def exchange(stream, obj):
        data = json.dumps(obj).encode()
        stream.write(struct.pack(">I", len(data)) + data)
        stream.flush()
        length, = struct.unpack(">I", stream.read(4))
        return json.loads(stream.read(length))

    with socket.socket(socket.AF_UNIX) as sock:
        sock.settimeout(10)
        sock.connect(str(base / "run/cyime/control.sock"))
        with sock.makefile("rwb") as stream:
            welcome = exchange(stream, dict(protocol_version=5, component="desktop-check",
                                            version="1", capabilities=["control"]))
            assert welcome["accepted"]
            return exchange(stream, payload)


def measure(base, env):
    def patch(**changes):
        return cli(env, "config", "patch", json.dumps(changes))

    def ping():
        start = time.monotonic()
        cli(env, "ping")
        return round(1000 * (time.monotonic() - start), 2)

    patch(**{"speech.enabled": False})
    with daemon(env) as proc:
        def rss():
            for line in Path(f"/proc/{proc.pid}/status").read_text().splitlines():
                if line.startswith("VmRSS:"):
                    return round(int(line.split()[1]) / 1024, 2)
            raise RuntimeError("missing RSS")
        time.sleep(1.1)
        idle = rss()
        before = ping()
        rev = request(base, dict(type="get_snapshot"))["payload"]["revision"]
        start = time.monotonic()
        reply = request(base, dict(type="send_command", envelope=dict(
            revision=rev, command=dict(type="key", code="n"))))
        elapsed = round(1000 * (time.monotonic() - start), 2)
        assert reply["payload"]["accepted"] and reply["payload"]["snapshot"]["input_code"] == "n"
        loaded = rss()
        assert loaded > idle + 100
        patch(**{"speech.enabled": True})
        time.sleep(.1)
        enabling = ping()
        # Make sure this build really loaded X-ASR before switching its path.
        start_request = dict(type="dictation_start", mode="dictation")
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            reply = request(base, start_request)
            if reply["type"] == "ok":
                break
            assert reply["code"] == "busy", reply
            time.sleep(.1)
        sid = reply["payload"]["session_id"]
        assert request(base, dict(type="dictation_cancel", session_id=sid))["type"] == "ok"
        model = ROOT / "data/models/speech-vinput-xasr/v1"
        patch(**{"speech.model_dir": str(model)})
        time.sleep(.1)
        switching = ping()
        patch(**{"speech.enabled": False})
        assert request(base, start_request)["message"] == "speech_disabled"
        assert cli(env, "dictate", "--seconds", "1", check=False).returncode != 0
        time.sleep(2)
        assert request(base, start_request)["message"] == "speech_disabled"
        print(dict(idle_MiB=idle, first_input_ms=elapsed, after_input_MiB=loaded,
                   ping_ms=before, enabling_ms=enabling, switching_ms=switching), flush=True)
        assert max(enabling, switching) < 500


if __name__ == "__main__":
    for _ in range(3):
        with tempfile.TemporaryDirectory(prefix="dm-") as folder:
            base = Path(folder)
            measure(base, environment(base))
