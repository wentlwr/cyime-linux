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
#include <QQmlError>
#include <QQuickStyle>
#include <QTimer>
#include <QVariantMap>

#include <cstdio>

namespace {

int g_qmlWarningCount = 0;

void smokeMessageHandler(QtMsgType type, const QMessageLogContext &context, const QString &msg)
{
    Q_UNUSED(type)
    Q_UNUSED(context)
    static const char *const markers[] = {
        "ReferenceError", "TypeError", "is not a type", "is not defined",
        "Unable to assign", "Cannot assign", "Cannot read property",
        "Unable to determine", "Unable to load component",
    };
    for (const char *marker : markers) {
        if (msg.contains(QLatin1String(marker))) {
            ++g_qmlWarningCount;
            break;
        }
    }
    std::fprintf(stderr, "%s\n", qPrintable(msg));
    std::fflush(stderr);
}

} // namespace

int main(int argc, char **argv)
{
    QGuiApplication app(argc, argv);
    QCoreApplication::setOrganizationName(QStringLiteral("CyIME"));
    QCoreApplication::setApplicationName(QStringLiteral("cyime-control-center"));
    QCoreApplication::setApplicationVersion(QStringLiteral("1.16.12"));
    QQuickStyle::setStyle(QStringLiteral("Basic"));

    bool smoke = false;
    const QStringList args = QCoreApplication::arguments();
    for (const QString &a : args) {
        if (a == QLatin1String("--smoke")) {
            smoke = true;
        }
    }
    if (smoke) {
        qInstallMessageHandler(smokeMessageHandler);
    }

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
    appInfo.insert(QStringLiteral("version"), QStringLiteral("1.16.12"));
    appInfo.insert(QStringLiteral("qtVersion"), QString::fromLatin1(qVersion()));
    appInfo.insert(QStringLiteral("protocolVersion"), 4);
    appInfo.insert(QStringLiteral("sourceDataDir"), QStringLiteral(CYIME_SOURCE_DATA_DIR));
    appInfo.insert(QStringLiteral("mode"), QStringLiteral("daemon+cli"));
    appInfo.insert(QStringLiteral("smoke"), smoke);
    engine.rootContext()->setContextProperty(QStringLiteral("appInfo"), appInfo);

    engine.loadFromModule(QStringLiteral("Cyime.ControlCenter"), QStringLiteral("Main"));
    if (engine.rootObjects().isEmpty()) {
        qCritical("[cyime-control-center] 无法加载 Main.qml");
        return 1;
    }
    QObject *root = engine.rootObjects().first();

    if (smoke) {
        int failures = 0;
        QObject::connect(&engine, &QQmlApplicationEngine::warnings, &app, [&failures](const QList<QQmlError> &warnings) {
            for (const QQmlError &w : warnings) {
                ++failures;
                qWarning().noquote() << "[smoke] QML 警告:" << w.toString();
            }
        });
        const int pageCount = qMax(1, root->property("pageCount").toInt());

        QTimer::singleShot(150, &app, [&]() {
            qInfo().noquote() << "[smoke] 守护进程模式:" << daemon.mode() << "|" << daemon.modeLabel();
            qInfo().noquote() << "[smoke] CLI:" << (daemon.cliAvailable() ? daemon.cliPath() : QStringLiteral("未找到"));
            qInfo().noquote() << "[smoke] socket:" << daemon.socketPath();
            qInfo().noquote() << "[smoke] 配置:" << settings.sourceLabel() << "字段数" << settings.fields().size();
            qInfo().noquote() << "[smoke] 主题:" << themes.themes().size() << "当前" << themes.activeId()
                              << "搜索目录:" << themes.searchDirs().join(QStringLiteral(" | "));
            qInfo().noquote() << "[smoke] 界面模式:" << (themes.dark() ? QStringLiteral("深色") : QStringLiteral("浅色"))
                              << "底色:" << themes.bg();
            qInfo().noquote() << "[smoke] KeySpec ctrl+space 校验:"
                              << keySpec.validate(QStringLiteral("ctrl+space")).value(QStringLiteral("canonical")).toString()
                              << "显示:" << keySpec.displayName(QStringLiteral("ctrl+space"));
            const QVariantMap ping = daemon.call(QStringLiteral("ping"), QVariantMap(), 3000);
            qInfo().noquote() << "[smoke] 控制面 ping:"
                              << (ping.value(QStringLiteral("ok")).toBool() ? QStringLiteral("ok") : QStringLiteral("降级"))
                              << ping.value(QStringLiteral("code")).toString()
                              << (ping.value(QStringLiteral("ok")).toBool()
                                      ? ping.value(QStringLiteral("payload")).toMap().value(QStringLiteral("type")).toString()
                                      : ping.value(QStringLiteral("message")).toString());
        });

        for (int i = 0; i < pageCount; ++i) {
            QTimer::singleShot(700 + i * 170, &app, [root, i]() {
                root->setProperty("currentPage", i);
                QCoreApplication::processEvents();
                qInfo().noquote() << "[smoke] 页面" << i << "->" << root->property("currentPageTitle").toString();
            });
        }

        const int exerciseAt = 800 + pageCount * 170;
        QTimer::singleShot(exerciseAt, &app, [&]() {
            for (const QVariant &v : themes.themes()) {
                const QString id = v.toMap().value(QStringLiteral("id")).toString();
                themes.setActiveTheme(id);
                QCoreApplication::processEvents();
            }
            if (!themes.themes().isEmpty()) {
                themes.setActiveTheme(themes.themes().first().toMap().value(QStringLiteral("id")).toString());
            }
            const bool beforeDark = themes.dark();
            const QString beforeBg = themes.bg();
            settings.set(QStringLiteral("appearance.dark_mode"), !beforeDark);
            QCoreApplication::processEvents();
            const bool toggled = themes.dark() == !beforeDark && themes.bg() != beforeBg;
            qInfo().noquote() << "[smoke] 明暗模式切换:"
                              << (toggled ? QStringLiteral("ok") : QStringLiteral("失败"))
                              << themes.bg();
            if (!toggled) {
                ++failures;
            }
            settings.set(QStringLiteral("appearance.dark_mode"), beforeDark);
            QCoreApplication::processEvents();
            if (themes.dark() != beforeDark) {
                qInfo().noquote() << "[smoke] 明暗模式恢复失败";
                ++failures;
            }
            const int before = settings.fields().size();
            settings.set(QStringLiteral("appearance.theme"), QStringLiteral("aurora"));
            settings.set(QStringLiteral("keymap.voice_trigger"), QStringLiteral("ctrl+space"));
            settings.set(QStringLiteral("keymap.voice_trigger_mode"), QStringLiteral("toggle"));
            QCoreApplication::processEvents();
            qInfo().noquote() << "[smoke] 草稿测试: 字段数" << before << "->" << settings.fields().size()
                              << "dirty=" << settings.dirty()
                              << "voice_trigger=" << settings.get(QStringLiteral("keymap.voice_trigger")).toString()
                              << "非法按键校验:"
                              << keySpec.validate(QStringLiteral("bogus_key")).value(QStringLiteral("ok")).toBool();
            settings.discard();
            QCoreApplication::processEvents();
            qInfo().noquote() << "[smoke] 放弃后 dirty=" << settings.dirty()
                              << "voice_trigger=" << (settings.get(QStringLiteral("keymap.voice_trigger")).isNull() ? QStringLiteral("<null>") : settings.get(QStringLiteral("keymap.voice_trigger")).toString());
        });

        const int exitAt = qMax(3000, exerciseAt + 300);
        QTimer::singleShot(exitAt, &app, [&app, &failures, pageCount]() {
            const int total = failures + g_qmlWarningCount;
            qInfo().noquote() << "[smoke] 完成: 页面数" << pageCount << "，QML 错误/警告" << total;
            app.exit(total == 0 ? 0 : 3);
        });
    }

    return app.exec();
}
