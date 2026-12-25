"""Exercise the control center's real Qt settings bridge without a display."""
import contextlib
import json
from pathlib import Path
import subprocess
import tempfile
from desktop import CLI, ROOT, cli, daemon, environment


def compile_bridge(base):
    source = ROOT / "ui/control-center/src"
    moc = subprocess.check_output(["pkg-config", "--variable=libexecdir", "Qt6Core"], text=True).strip()
    files = [ROOT / "scripts/checks/settings.cpp"]
    for name in ("DaemonClient", "SettingsBridge"):
        generated = base / ("moc_" + name + ".cpp")
        subprocess.run([Path(moc) / "moc", source / (name + ".h"), "-o", generated], check=True)
        files.extend([source / (name + ".cpp"), generated])
    flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Gui", "Qt6Network"], text=True)
    binary = base / "settings"
    subprocess.run(["c++", "-std=c++20", "-fPIC", "-I", source, *files, *flags.split(), "-o", binary], check=True)
    return binary


with tempfile.TemporaryDirectory(prefix="cc-") as folder:
    base = Path(folder)
    env = environment(base)
    env.update(CYIME_BIN=str(CLI), CYIME_SPEECH_BACKEND="fixture")
    binary = compile_bridge(base)
    defaults = json.loads(cli(env, "config", "defaults").stdout)
    for source in ("cli", "daemon"):
        changes = {"page_size": 4, "emoji_enabled": False, "keys.set.voice_trigger": ["F8"],
                   "punctuation.full_width_map": {".": "．"}, "keymap.voice_trigger": "F9"}
        cli(env, "config", "patch", json.dumps(changes))
        if source == "daemon":
            with daemon(env):
                subprocess.run([binary, source], env=env, timeout=20, check=True)
        else:
            subprocess.run([binary, source], env=env, timeout=20, check=True)
        for online in (False, True):
            with daemon(env) if online else contextlib.nullcontext():
                got = json.loads(cli(env, "config", "get").stdout)
                assert got == defaults, [k for k in got if defaults.get(k) != got[k]]
        print(source, "reset, apply, reload, restart OK")
