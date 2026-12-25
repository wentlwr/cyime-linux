"""Run against a real CyIME plugin with private XDG paths and synthetic PCM only."""
import contextlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve()
CLI = Path(os.environ.get("CYIME_BIN", TARGET / "release/cyime")).resolve()


def environment(base):
    env = {k: v for k, v in os.environ.items() if not k.startswith(
        ("CYIME_", "XDG_", "DBUS_", "FCITX_", "WAYLAND_", "DISPLAY", "LANGUAGE"))}
    runtime = base / "run"
    runtime.mkdir(mode=0o700)
    env.update(HOME=str(base), CYIME_HOME=str(base), XDG_RUNTIME_DIR=str(runtime),
               XDG_CONFIG_HOME=str(base / "config"), XDG_DATA_HOME=str(base / "share"),
               XDG_CACHE_HOME=str(base / "cache"), XDG_STATE_HOME=str(base / "state"),
               CYIME_MODEL_CATALOG=str(ROOT / "data/models/catalog.json"),
               QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    return env


def cli(env, *args, check=True):
    return subprocess.run([CLI, "--json", *args], text=True, env=env, check=check,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=20)


@contextlib.contextmanager
def daemon(env):
    with subprocess.Popen([CLI, "--offline", "daemon", "--foreground"], env=env) as proc:
        try:
            for _ in range(200):
                if proc.poll() is not None:
                    raise RuntimeError(f"daemon exited with {proc.returncode}")
                if not cli(env, "ping", check=False).returncode:
                    break
                time.sleep(0.02)
            else:
                raise RuntimeError("daemon did not answer ping")
            yield proc
        finally:
            proc.terminate()
            try:
                proc.wait(5)
            except subprocess.TimeoutExpired:
                proc.kill()


def fcitx(base, env, library):
    assert library.is_file(), library
    addon = base / "share/fcitx5/addon"
    addon.mkdir(parents=True)
    conf = (ROOT / "packaging/fcitx5/cyime.conf").read_text()
    (addon / "cyime.conf").write_text(conf.replace("Library=libcyime",
                                      "Library=" + str(library.with_suffix(""))))
    im = addon.parent / "inputmethod"
    im.mkdir()
    shutil.copy(ROOT / "packaging/fcitx5/cyime.im.conf", im / "cyime.conf")
    profile = base / "config/fcitx5/profile"
    profile.parent.mkdir(parents=True)
    profile.write_text("""[Groups/0]
Name=Default
Default Layout=us
DefaultIM=cyime

[Groups/0/Items/0]
Name=keyboard-us

[Groups/0/Items/1]
Name=cyime

[GroupOrder]
0=Default
""")
    binary = base / "frontend"
    flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Fcitx5Core"], text=True)
    subprocess.run(["c++", "-std=c++20", str(ROOT / "scripts/checks/fcitx.cpp"),
                    *flags.split(), "-o", binary], check=True)

    # No fallback to system capture programs, even if the stub cannot launch.
    fake = base / "commands"
    fake.mkdir()
    recorder = fake / "pw-record"
    recorder.write_text(f"""#!{sys.executable}
import os, time
with open(os.environ["PCM_LOG"], "a", buffering=1) as log:
    print("start", file=log)
    for _ in range(85):
        print(time.monotonic(), file=log)
        os.write(1, b"\\xb0\\x04"*1600)
        time.sleep(.1)
""")
    recorder.chmod(0o700)
    capture = base / "pcm"
    env.update(CYIME_SPEECH_BACKEND="fixture", CYIME_FIXTURE_TEXT="测试听写",
               PCM_LOG=str(capture), PATH=str(fake))
    common = {"simplified_chinese": True, "show_code_in_bar": True,
              "candidate.show_comment": True, "speech.partial_results": False,
              "speech.max_seconds": 5}
    with daemon(env):
        def run(case, trigger="", mode="hold", enabled=True, calls=0, **options):
            capture.write_text("")
            patch = dict(common, **options)
            patch.update({"speech.enabled": enabled, "keymap.voice_trigger": trigger or None,
                          "keymap.voice_trigger_mode": mode})
            result = cli(env, "config", "patch", json.dumps(patch), check=False)
            assert not result.returncode, result.stdout + result.stderr
            print("checking", case, trigger, mode, flush=True)
            check = subprocess.run([binary, "--disable=all", "--enable=keyboard,cyime"],
                                   env=dict(env, CASE=case), text=True, timeout=14,
                                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            assert "测试听写" not in check.stdout, "dictation text leaked"
            assert not check.returncode, check.stdout
            lines = capture.read_text().splitlines()
            assert lines.count("start") == calls, (case, len(lines), check.stdout)
            if case == "timeout":
                duration = float(lines[-1]) - float(lines[1])
                assert 4.5 <= duration <= 5.3 and len(lines) <= 54, duration
                print("capture span %.2f s" % duration)
        run("edit")
        run("hidden", **{"show_code_in_bar": False, "candidate.show_comment": False})
        run("disabled", "F8", "toggle", False)
        run("disabled", "ctrl+F12", enabled=False)
        run("short", "ctrl+F12")
        run("toggle", "F8", "toggle", calls=1)
        run("hold", "ctrl+alt+v", calls=1)
        run("upper", "ctrl+alt+v", calls=1)
        run("shift", "ctrl+shift+v", calls=1)
        run("timeout", "F8", "toggle", calls=1)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="im-") as folder:
        base = Path(folder)
        fcitx(base, environment(base), Path(sys.argv[1]).resolve())
