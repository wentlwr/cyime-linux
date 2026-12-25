Name:           cyime
Version:        1.16.13
Release:        1%{?dist}
Summary:        CyIME input method (Fcitx5 + Qt6/QML + Rust core)
License:        GPL-3.0-only
URL:            https://github.com/wentlwr/cyime-linux
ExclusiveArch:  x86_64
Source0:        %{name}-%{version}.tar.gz
BuildRequires:  gcc
BuildRequires:  gcc-c++
BuildRequires:  rust
BuildRequires:  cargo
BuildRequires:  cmake
BuildRequires:  ninja-build
BuildRequires:  pkgconfig(Qt6Core)
BuildRequires:  pkgconfig(Qt6Gui)
BuildRequires:  pkgconfig(Qt6Qml)
BuildRequires:  pkgconfig(Qt6Quick)
BuildRequires:  pkgconfig(Fcitx5Core)
BuildRequires:  pkgconfig(wayland-client)
BuildRequires:  /usr/bin/wayland-scanner
BuildRequires:  pkgconfig(json-c)
BuildRequires:  pkgconfig(icu-i18n)
BuildRequires:  pkgconfig(libzip)
BuildRequires:  fcitx5-devel
BuildRequires:  qt6-qtdeclarative-devel
Requires:       fcitx5 >= 5.1
Requires:       qt6-qtdeclarative
Recommends:     librime
Recommends:     fcitx5-gtk
Recommends:     fcitx5-qt

%description
CyIME 是从 Android 移植到 Linux 桌面的中文输入法：Fcitx5 输入法 addon（Rust
core，libcyime.so）+ Qt6/QML 候选面板（libcyime-ui.so）+ 内置符号/表情面板 +
主题 + 控制中心。

%prep
%autosetup -n %{name}-%{version}

%build
export CYIME_PACKAGED=1
export CARGO_TARGET_DIR=%{_builddir}/cyime-target
cargo build --release --locked -p cyime-cli -p cyime-core --features cyime-core/ffi
cmake -S addon/fcitx5-cyime -B addon/fcitx5-cyime/build -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build addon/fcitx5-cyime/build
cmake -S addon/fcitx5-cyime-ui -B addon/fcitx5-cyime-ui/build -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build addon/fcitx5-cyime-ui/build
cmake -S ui/control-center -B ui/control-center/build -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build ui/control-center/build

%install
export CYIME_BUILD_DIR=%{_builddir}/cyime-target/release
DESTDIR=%{buildroot} CYIME_LIBDIR=%{_libdir} ./packaging/debian/install.sh

%check
CYIME_LIBDIR=%{_libdir} ./packaging/check-layout.sh --root %{buildroot}
env -u LD_LIBRARY_PATH %{buildroot}%{_bindir}/cyime --version

%files
%license LICENSE
%{_bindir}/cyime
%{_bindir}/cyime-control-center
%{_libdir}/fcitx5/libcyime.so
%{_libdir}/fcitx5/libcyime-ui.so
%{_prefix}/lib/cyime/
%{_datadir}/cyime/
%{_datadir}/fcitx5/addon/cyime.conf
%{_datadir}/fcitx5/addon/cyime-ui.conf
%{_datadir}/fcitx5/inputmethod/cyime.conf
%{_datadir}/applications/cyime-control-center.desktop
%{_prefix}/lib/systemd/user/cyime-daemon.service

%changelog
* Mon Dec 21 2026 CyIME Linux Port <cyime@localhost> - 1.16.13-1
- Speech dictation startup/long-audio improvements and upstream attribution.

* Fri Dec 18 2026 CyIME Linux Port <cyime@localhost> - 1.16.12-1
- Initial Linux desktop port packaging (Fcitx5 + Qt6/QML + Rust core).
