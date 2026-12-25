//! Stage a runnable distribution tree in `target/dist/cyime-<edition>/` from whatever artifacts
//! currently exist. Missing binaries/libraries are recorded in the manifest rather than failing,
//! so the layout can be inspected before the native addons are built.

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::util::{now_rfc3339, sha256_hex, target_dir, workspace_root};

const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn run(args: &[String]) -> Result<(), String> {
    let mut edition = String::from("lite");
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--edition" {
            edition = args
                .get(i + 1)
                .cloned()
                .ok_or_else(|| "--edition requires a value".to_string())?;
            i += 2;
        } else {
            i += 1;
        }
    }
    if !matches!(edition.as_str(), "lite" | "full" | "offline") {
        return Err(format!("unknown edition {edition:?} (lite|full|offline)"));
    }

    let root = workspace_root();
    let stage = target_dir().join("dist").join(format!("cyime-{edition}"));
    if stage.exists() {
        fs::remove_dir_all(&stage).map_err(|e| format!("clean {}: {e}", stage.display()))?;
    }
    fs::create_dir_all(&stage).map_err(|e| e.to_string())?;

    let mut copied: Vec<String> = Vec::new();
    let mut missing: Vec<String> = Vec::new();

    // Keep the same runtime data set as the distribution packages.
    let assets = Command::new("bash")
        .arg(root.join("packaging/check-layout.sh"))
        .arg("--list-data")
        .output()
        .map_err(|e| format!("list runtime data: {e}"))?;
    if !assets.status.success() {
        return Err(String::from_utf8_lossy(&assets.stderr).into_owned());
    }
    for path in String::from_utf8(assets.stdout).map_err(|e| e.to_string())?.lines() {
        let from = root.join("data").join(path);
        let to = stage.join("share/cyime").join(path);
        copy_file(&from, &to, &mut copied, &stage)?;
    }
    for (src, dst) in [
        ("packaging/fcitx5/cyime.conf", "share/fcitx5/addon/cyime.conf"),
        ("packaging/fcitx5/cyime-ui.conf", "share/fcitx5/addon/cyime-ui.conf"),
        ("packaging/fcitx5/cyime.im.conf", "share/fcitx5/inputmethod/cyime.conf"),
        ("packaging/systemd/cyime-daemon.service", "lib/systemd/user/cyime-daemon.service"),
        ("packaging/desktop/cyime-control-center.desktop", "share/applications/cyime-control-center.desktop"),
        ("third_party/sherpa-onnx/lib/libonnxruntime.so", "lib/cyime/libonnxruntime.so"),
        ("third_party/sherpa-onnx/lib/libsherpa-onnx-c-api.so", "lib/cyime/libsherpa-onnx-c-api.so"),
        ("NOTICE.md", "share/licenses/cyime/NOTICE.md"),
        ("LICENSE", "share/licenses/cyime/LICENSE"),
    ] {
        let from = root.join(src);
        let to = stage.join(dst);
        if from.is_file() {
            copy_file(&from, &to, &mut copied, &stage)?;
        } else {
            missing.push(src.to_string());
        }
    }

    let release = target_dir().join("release");
    for (src, dst) in [
        (release.join("cyime"), "bin/cyime"),
        (root.join("ui/control-center/build/cyime-control-center"), "bin/cyime-control-center"),
        (root.join("addon/fcitx5-cyime/build/libcyime.so"), "lib/fcitx5/libcyime.so"),
        (root.join("addon/fcitx5-cyime-ui/build/libcyime-ui.so"), "lib/fcitx5/libcyime-ui.so"),
    ] {
        if src.is_file() {
            copy_file(&src, &stage.join(dst), &mut copied, &stage)?;
        } else {
            missing.push(src.strip_prefix(&root).unwrap_or(&src).to_string_lossy().to_string());
        }
    }

    let manifest = serde_json::json!({
        "name": "cyime",
        "version": VERSION,
        "edition": edition,
        "offline": edition == "offline",
        "generated_at": now_rfc3339(),
        "files": copied,
        "missing_optional": missing,
    });
    let manifest_path = stage.join("manifest.json");
    fs::write(&manifest_path, serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    println!(
        "dist: staged {} ({} files, {} optional artifacts not built yet)",
        stage.display(),
        copied.len(),
        manifest["missing_optional"].as_array().map(|a| a.len()).unwrap_or(0)
    );
    Ok(())
}

fn copy_file(from: &Path, to: &Path, copied: &mut Vec<String>, stage: &Path) -> Result<(), String> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    fs::copy(from, to)
        .map_err(|e| format!("copy {} -> {}: {e}", from.display(), to.display()))?;
    let bytes = fs::read(to).map_err(|e| format!("read {}: {e}", to.display()))?;
    let rel = to
        .strip_prefix(stage)
        .unwrap_or(to)
        .to_string_lossy()
        .replace('\\', "/");
    copied.push(format!("{rel}:{}:{}", bytes.len(), sha256_hex(&bytes)));
    Ok(())
}
