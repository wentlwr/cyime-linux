// Exercise the same reset and apply slots as GeneralPage.qml.
#include "DaemonClient.h"
#include "SettingsBridge.h"
#include <QGuiApplication>
#include <QDebug>
#include <cassert>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    DaemonClient daemon;
    SettingsBridge settings(&daemon);
    auto before = settings.refresh();
    assert(before.value("ok").toBool());
    assert(before.value("source").toString() == QString::fromUtf8(argv[1]));
    assert(settings.get("page_size").toInt() == 4);
    assert(settings.resetDefault());
    assert(settings.get("version").toInt() == 4);
    assert(settings.get("page_size").toInt() == 6);
    assert(settings.get("emoji_enabled").toBool());
    const auto applied = settings.apply();
    if (!applied.value("ok").toBool()) qCritical() << applied.value("message");
    assert(applied.value("ok").toBool());
    assert(settings.refresh().value("ok").toBool());
    assert(settings.get("page_size").toInt() == 6);
    assert(settings.get("candidate.page_size").toInt() == 6);
}
