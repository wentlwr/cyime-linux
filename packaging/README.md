# CyIME Linux 打包与安装

版本：`1.16.13`（`CYIME_VERSION`）。所有发行版打包脚本都收敛到同一份安装布局，
统一由 [`packaging/debian/install.sh`](debian/install.sh) 安装（PKGBUILD、RPM spec、
Nix 表达式均调用它），可用 [`packaging/check-layout.sh`](check-layout.sh) 做离线校验。

## 安装布局

| 路径 | 内容 |
| --- | --- |
| `/usr/bin/cyime` | 主程序（`cyime daemon`、配置/诊断/备份/模型/语音等子命令） |
| `/usr/bin/cyime-control-center` | Qt6/QML 控制中心 |
| `/usr/bin/cyimed` | 可选守护进程二进制；默认由 `cyime daemon` 启动守护进程，布局校验不强制要求 |
| `/usr/lib/fcitx5/libcyime.so` | Fcitx5 输入法 addon（唯一名 `cyime`）；发行版 addon 库目录，如 Arch `/usr/lib/fcitx5`、Fedora `/usr/lib64/fcitx5`、Debian `/usr/lib/<arch>/fcitx5` |
| `/usr/lib/fcitx5/libcyime-ui.so` | Fcitx5 UI addon（唯一名 `cyime-ui`，Qt6/QML 候选面板） |
| `/usr/share/cyime/themes/` | 主题 JSON：`index.json`、`aurora.json`（默认）、`paper.json`、`midnight.json`、`README.md` |
| `/usr/share/cyime/models/`（及可选 `schemas/`） | 模型数据（`install.sh` 复制整个目录）：`catalog.json` 与内置只读语音模型 `speech-vinput-xasr/v1`（Vinput X-ASR，安装后默认自动启用）；源码存在 `data/schemas/` 时一并安装 |
| `/usr/share/fcitx5/addon/cyime.conf` | Fcitx5 addon 描述：`Library=libcyime`、`Type=SharedLibrary`、`UniqueName=cyime` |
| `/usr/share/fcitx5/addon/cyime-ui.conf` | UI addon 描述：`Library=libcyime-ui`、`Category=UI`、`UniqueName=cyime-ui` |
| `/usr/share/fcitx5/inputmethod/cyime.conf` | 输入法定义（文件名主干即唯一名）：`Addon=cyime`、`Addon=cyime`、`Layout=us`、`Lang=zh_CN` |
| `/usr/share/applications/cyime-control-center.desktop` | 控制中心桌面项（`Exec=cyime-control-center`） |
| `/usr/lib/systemd/user/cyime-daemon.service` | 用户级 systemd 单元：`ExecStart=/usr/bin/cyime daemon`、`Restart=on-failure`，含 `NoNewPrivileges`、`PrivateTmp`、`ProtectSystem=strict` 等加固 |

> addon 库目录因发行版而异：Arch 为 `/usr/lib/fcitx5`，Fedora 为 `/usr/lib64/fcitx5`，
> Debian 为 `/usr/lib/<arch>/fcitx5`。`install.sh` 默认自动探测 `${prefix}` 下已存在的
> `fcitx5` 库目录，也可用 `CYIME_LIBDIR`（如 `lib`、`lib64`，库装到 `<libdir>/fcitx5`）
> 或 `CYIME_FCITX_LIBDIR` 显式指定；`check-layout.sh` 以相同规则探测。

`cyime` 二进制由 Rust 工作区构建（`cargo build --release`）产出；Fcitx5 addon 与
Qt6/QML UI 若由 CMake 构建，产物也放入同一构建目录，`install.sh` 通过
`CYIME_BUILD_DIR` 读取。符号/表情面板数据（5234 条符号、emoji、颜文字）
随 `cyime-core` 编入二进制（源码 `crates/cyime-core/resources/symbols.tsv`），无需运行时数据目录。

## 构建

```bash
# 在仓库根目录
cargo build --release                 # 产出 target/release/cyime、cyime-speech-worker 等
# 若 UI/addon 通过 CMake 构建：
cmake -G Ninja -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build
# 把 libcyime.so / libcyime-ui.so / cyime 放进同一目录后：
CYIME_BUILD_DIR=build ./packaging/debian/install.sh
```

## 打包

### Debian / Ubuntu

```bash
# 准备源码暂存树（含 debian/ 的安装脚本与 control）
packaging/debian/install.sh --root /tmp/cyime-stage
dpkg-deb --build /tmp/cyime-stage cyime_1.16.13-1_amd64.deb
```

`packaging/debian/control` 中包名 `cyime`，版本 `1.16.13-1`，依赖 `fcitx5 (>= 5.1)`、
`libfcitx5core7`、Qt6 6.5+ 运行库与 `qml6-module-qtquick*` 模块；推荐安装
`fcitx5-frontend-*` 与 `librime1`。`postinst` 负责刷新 desktop 数据库并提示启用
用户服务，`prerm` 清理停用的 autostart/服务链接。

### Arch Linux

```bash
# 仓库根生成源码包
git archive --format=tar.gz --prefix=cyime-1.16.13/ -o cyime-1.16.13.tar.gz HEAD
cp cyime-1.16.13.tar.gz packaging/arch/
cd packaging/arch && makepkg -si
```

`packaging/arch/PKGBUILD` 依赖 `fcitx5`、`qt6-declarative`、`hicolor-icon-theme`，
可选依赖 `librime`、`fcitx5-qt`、`fcitx5-gtk`；安装时以 `CYIME_LIBDIR=lib` 调用
`install.sh`。PKGBUILD 显式设置 `PKGEXT='.pkg.tar'`，发布产物只保留源码 `cyime-1.16.13.tar.gz`
和未压缩的 Arch 包 `cyime-1.16.13-1-x86_64.pkg.tar`，不再生成 `.pkg.tar.zst`。

### 自动发布（GitHub Actions）

推送到 `main`（或手动触发 `Release` workflow）时，`.github/workflows/release.yml` 会在
Arch Linux 容器中构建并发布新的 GitHub Release，产物与上面的 Arch 打包一致：

- `cyime-<version>.tar.gz`：源码包（包含 LFS 模型文件的真实内容）
- `cyime-<version>-<pkgrel>-x86_64.pkg.tar`：Arch 安装包
- `SHA256SUMS`：以上两个文件的校验和

本地可以用同一个脚本手动出包（需要 Arch 构建环境、普通用户运行，`makepkg` 拒绝 root）：

```bash
CYIME_PKGREL=1 ./scripts/release-arch.sh
# 产物默认输出到 release/，也可用 --out-dir DIR 指定
```

发布版本号取 `Cargo.toml` 的 `[workspace.package].version`，`pkgrel` 按
“现有同版本 Release 最大后缀 + GitHub run number”递增，确保每次推送都生成唯一 tag 和包名。
发布此前请确认仓库 Settings → Actions → General 的 Workflow permissions 允许读写
（workflow 已声明 `contents: write`）。

### Fedora / RHEL

```bash
rpmbuild -ba packaging/fedora/cyime.spec
```

`packaging/fedora/cyime.spec` 使用 `CYIME_LIBDIR=lib64` 调用 `install.sh`，依赖
`fcitx5 >= 5.1` 与 `qt6-qtdeclarative`，文件清单与 Debian 布局一致。

### Nix

```bash
nix-build packaging/nix/default.nix -A cyime
```

`packaging/nix/default.nix` 设置 `CYIME_PREFIX=$out`、`CYIME_LIBDIR=$out/lib`
调用 `install.sh`，可选 `librime`；cargo 依赖需网络或自行配置 `cargoDeps`/vendor。

## 安装与启用

```bash
sudo ./packaging/debian/install.sh                 # 或 make install / 上述包管理器
fcitx5-remote -r                                   # 重新加载 Fcitx5
# 在 Fcitx5 配置工具中添加 CyIME（UniqueName=cyime），或加入 ~/.config/fcitx5/profile
systemctl --user enable --now cyime-daemon.service # 可选：由 systemd 管理守护进程
# 否则 Fcitx5 会按需拉起 `cyime daemon`
cyime-control-center                               # 打开控制中心（主题/备份/模型等）
```

`inputmethod/cyime.conf` 激活后，Fcitx5 通过 `Addon=cyime` 加载 `libcyime.so`；候选面板由
`libcyime-ui.so` 提供，主题从 `/usr/share/cyime/themes/index.json` 读取，默认
`appearance.theme = "aurora"`。

## 卸载

```bash
# Debian/Ubuntu
sudo apt remove cyime        # 或 sudo dpkg -r cyime
# Arch
sudo pacman -R cyime
# Fedora
sudo dnf remove cyime
# 手工安装
sudo rm -f /usr/bin/cyime /usr/bin/cyimed /usr/bin/cyime-control-center
sudo rm -f /usr/lib/fcitx5/libcyime.so /usr/lib/fcitx5/libcyime-ui.so   # 或发行版对应的 lib/<arch>/fcitx5
sudo rm -rf /usr/share/cyime
sudo rm -f /usr/share/fcitx5/addon/cyime.conf /usr/share/fcitx5/addon/cyime-ui.conf \
           /usr/share/fcitx5/inputmethod/cyime.conf \
           /usr/share/applications/cyime-control-center.desktop \
           /usr/lib/systemd/user/cyime-daemon.service
systemctl --user disable --now cyime-daemon.service 2>/dev/null || true
```

用户数据（`$XDG_DATA_HOME/cyime`、`$XDG_CONFIG_HOME/cyime`）不被包管理器删除；
如需彻底清除自行删除即可。

## 各发行版依赖

| 组件 | Debian/Ubuntu | Arch | Fedora | Nix |
| --- | --- | --- | --- | --- |
| Fcitx5 5.1+ | `fcitx5`, `libfcitx5core7`, `fcitx5-modules` | `fcitx5` | `fcitx5 >= 5.1`, `fcitx5-devel` | `fcitx5` |
| Qt6 6.5+ | `libqt6core6`, `libqt6gui6`, `libqt6qml6`, `libqt6quick6`, `qml6-module-qtquick*` | `qt6-base`, `qt6-declarative` | `qt6-qtdeclarative`, `qt6-qtdeclarative-devel` | `qt6.qtbase`, `qt6.qtdeclarative` |
| 构建工具 | `cargo`, `rustc`, `cmake`, `ninja-build`, `pkg-config`, `clang` | `cargo`, `cmake`, `ninja`, `pkgconf`, `clang` | `rust`, `cargo`, `cmake`, `ninja-build`, `pkgconf` | `cargo`, `rustc`, `cmake`, `ninja`, `pkg-config`, `clang` |
| librime（可选） | `librime1`（Recommends） | `librime`（optdepend） | `librime`（Recommends） | `librime` |
| 输入法前端（可选） | `fcitx5-frontend-gtk3/gtk4/qt5/qt6` | `fcitx5-qt`, `fcitx5-gtk` | `fcitx5-gtk`, `fcitx5-qt` | 按需启用 |
| systemd 用户单元 | `systemd`（基础系统自带） | `systemd` | `systemd` | `systemd` |

## 发布前校验

```bash
# 源码树完整度（CI 可用）
./packaging/check-layout.sh --source
# 暂存根（DESTDIR）安装布局
DESTDIR=/tmp/cyime-stage ./packaging/check-layout.sh
# 查看期望文件清单
./packaging/check-layout.sh --list
```

脚本纯离线执行，任一文件缺失即以非零码退出。
