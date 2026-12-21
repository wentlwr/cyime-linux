#include "DaemonClient.h"
#include "KeySpec.h"
#include "Paths.h"
#include "SettingsBridge.h"
#include "ThemeBridge.h"

#include <QCoreApplication>
#include <QDebug>
#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>
#include <QVariantMap>

int main(int argc, char **argv)
{
    QGuiApplication app(argc, argv);
    QCoreApplication::setOrganizationName(QStringLiteral("CyIME"));
    QCoreApplication::setApplicationName(QStringLiteral("cyime-control-center"));
    QCoreApplication::setApplicationVersion(QStringLiteral("1.16.13"));
    QQuickStyle::setStyle(QStringLiteral("Basic"));

    DaemonClient daemon;
    SettingsBridge settings(&daemon);
    ThemeBridge themes;
    KeySpec keySpec;

    QQmlApplicationEngine engine;
    engine.rootContext()->setContextProperty(QStringLiteral("daemon"), &daemon);
    engine.rootContext()->setContextProperty(QStringLiteral("settingsBridge"), &settings);
    engine.rootContext()->setContextProperty(QStringLiteral("themeBridge"), &themes);
    engine.rootContext()->setContextProperty(QStringLiteral("keySpec"), &keySpec);

    QVariantMap appInfo;
    appInfo.insert(QStringLiteral("version"), QStringLiteral("1.16.13"));
    appInfo.insert(QStringLiteral("qtVersion"), QString::fromLatin1(qVersion()));
    appInfo.insert(QStringLiteral("protocolVersion"), 4);
    appInfo.insert(QStringLiteral("sourceDataDir"), QStringLiteral(CYIME_SOURCE_DATA_DIR));
    appInfo.insert(QStringLiteral("mode"), QStringLiteral("daemon+cli"));
    engine.rootContext()->setContextProperty(QStringLiteral("appInfo"), appInfo);

    engine.loadFromModule(QStringLiteral("Cyime.ControlCenter"), QStringLiteral("Main"));
    if (engine.rootObjects().isEmpty()) {
        qCritical("[cyime-control-center] 无法加载 Main.qml");
        return 1;
    }
    return app.exec();
}
