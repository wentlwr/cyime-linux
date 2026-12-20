#include <QColor>
#include <QCoreApplication>
#include <QDebug>
#include <QEventLoop>
#include <QFile>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMetaObject>
#include <QObject>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QString>
#include <QStringList>
#include <QTimer>
#include <QUrl>
#include <QVariant>
#include <QVariantList>
#include <QVariantMap>

#include "../popup_geometry.h"

#include <cstdio>

namespace {

QStringList qmlWarnings;

void smokeMessageHandler(QtMsgType type, const QMessageLogContext &context,
                         const QString &message) {
    const bool isQml = message.contains(QStringLiteral("ReferenceError")) ||
                       message.contains(QStringLiteral("TypeError")) ||
                       message.contains(QStringLiteral("is not defined")) ||
                       message.contains(QStringLiteral("Unable to assign")) ||
                       message.contains(QStringLiteral("Cannot assign")) ||
                       message.contains(QStringLiteral("Cannot read")) ||
                       message.contains(QStringLiteral("Cannot call")) ||
                       message.contains(QStringLiteral("qrc:/cyime/ui/")) ||
                       message.contains(QStringLiteral("Theme.qml")) ||
                       message.contains(QStringLiteral("CandidateBar.qml")) ||
                       message.contains(QStringLiteral("CandidateList.qml")) ||
                       message.contains(QStringLiteral("ExtendedPanel.qml")) ||
                       message.contains(QStringLiteral("DictationOverlay.qml"));
    if (isQml &&
        (type == QtWarningMsg || type == QtCriticalMsg || type == QtFatalMsg)) {
        qmlWarnings << message;
    }
    if (qmlWarnings.size() < 50) {
        std::fprintf(stderr, "%s\n", message.toLocal8Bit().constData());
    }
    Q_UNUSED(context);
}

void pumpEvents(int ms = 60) {
    QEventLoop loop;
    QTimer::singleShot(ms, &loop, &QEventLoop::quit);
    loop.exec();
}

QVariantMap makeCandidate(int index, const QString &label, const QString &text,
                          const QString &comment) {
    QVariantMap map;
    map.insert(QStringLiteral("index"), index);
    map.insert(QStringLiteral("label"), label);
    map.insert(QStringLiteral("text"), text);
    map.insert(QStringLiteral("comment"), comment);
    return map;
}

class SmokeProbe : public QObject {
    Q_OBJECT
public:
    int candidateClicks = 0;
    int lastCandidate = -1;
    int pageRequests = 0;
    bool lastPageNext = false;
    int expandClicks = 0;
    int extendedCloseClicks = 0;
    int pressStarted = 0;
    int pressEnded = 0;
    int cancelled = 0;

public slots:
    void onCandidateClicked(int index) {
        ++candidateClicks;
        lastCandidate = index;
    }
    void onPageRequested(bool next) {
        ++pageRequests;
        lastPageNext = next;
    }
    void onExpandClicked() { ++expandClicks; }
    void onExtendedCloseRequested() { ++extendedCloseClicks; }
    void onDictationPressStarted() { ++pressStarted; }
    void onDictationPressEnded() { ++pressEnded; }
    void onDictationCancelled() { ++cancelled; }
};

int failures = 0;

void check(bool condition, const QString &message) {
    if (condition) {
        qInfo().noquote() << "ok  -" << message;
    } else {
        qCritical().noquote() << "FAIL -" << message;
        ++failures;
    }
}

QObject *createComponent(QQmlEngine &engine, const QString &file,
                         QString *errorOut = nullptr) {
    QQmlComponent component(&engine,
                            QUrl(QStringLiteral("qrc:/cyime/ui/") + file));
    if (component.status() != QQmlComponent::Ready) {
        const QString errors = component.errorString();
        if (errorOut) {
            *errorOut = errors;
        }
        qCritical().noquote() << "component not ready:" << file << errors;
        return nullptr;
    }
    QObject *obj = component.create();
    if (!obj) {
        const QString errors = component.errorString();
        if (errorOut) {
            *errorOut = errors;
        }
        qCritical().noquote() << "create failed:" << file << errors;
    }
    return obj;
}

} // namespace

int main(int argc, char **argv) {
    if (qEnvironmentVariableIsEmpty("QT_QPA_PLATFORM")) {
        qputenv("QT_QPA_PLATFORM", "offscreen");
    }
    QGuiApplication app(argc, argv);
    qInstallMessageHandler(smokeMessageHandler);

    const QString themeDir = QStringLiteral(CYIME_UI_SOURCE_THEME_DIR);
    QFile themeFile(themeDir + QStringLiteral("/aurora.json"));
    QVariantMap themeData;
    if (themeFile.open(QIODevice::ReadOnly)) {
        const QJsonDocument doc = QJsonDocument::fromJson(themeFile.readAll());
        if (doc.isObject()) {
            themeData = doc.object().toVariantMap();
        }
    }
    check(!themeData.isEmpty(), QStringLiteral("theme JSON loaded from ") +
                                    themeDir);
    {
        const QRect screen(0, 0, 1920, 1080);
        const QSize popup(300, 80);
        QPoint p = cyime_ui::placePopup(screen, QRect(400, 500, 0, 20),
                                        popup, true, 4, true);
        check(p == QPoint(400, 524),
              QStringLiteral("popup positions below the cursor rect"));
        p = cyime_ui::placePopup(screen, QRect(400, 1040, 0, 20), popup,
                                 true, 4, true);
        check(p == QPoint(400, 956),
              QStringLiteral("popup flips above when below screen edge"));
        p = cyime_ui::placePopup(screen, QRect(400, 10, 0, 20), popup, true,
                                 8, false);
        check(p == QPoint(400, 38),
              QStringLiteral("prefer-above popup flips below at top edge"));
        p = cyime_ui::placePopup(screen, QRect(1900, 500, 0, 20), popup, true,
                                 4, true);
        check(p == QPoint(1620, 524),
              QStringLiteral("popup clamps horizontally into the screen"));
        p = cyime_ui::placePopup(screen, QRect(), popup, false, 4, true);
        check(p == QPoint(screen.center().x() - 150, 976),
              QStringLiteral("popup falls back to bottom-center without cursor"));
        const QRect secondScreen(1440, 531, 2560, 1440);
        p = cyime_ui::placePopup(secondScreen, QRect(2000, 600, 0, 24), popup,
                                 true, 4, true);
        check(p == QPoint(2000, 628),
              QStringLiteral("popup uses the secondary screen coordinates"));
    }


    QQmlEngine engine;
    SmokeProbe probe;

    // --- Theme.qml ---------------------------------------------------------
    {
        QObject *theme = createComponent(engine, QStringLiteral("Theme.qml"));
        check(theme != nullptr, QStringLiteral("Theme.qml loads"));
        if (theme) {
            check(theme->property("themeId").toString() ==
                      QStringLiteral("aurora"),
                  QStringLiteral("Theme default id is aurora"));
            if (!themeData.isEmpty()) {
                QMetaObject::invokeMethod(theme, "applyTheme",
                                          Q_ARG(QVariant, themeData));
                check(theme->property("themeId").toString() ==
                              QStringLiteral("aurora") &&
                          theme->property("candidateFontSize").toInt() > 0,
                      QStringLiteral("Theme.applyTheme applies aurora JSON"));
                const QColor accent = theme->property("accent").value<QColor>();
                check(accent.isValid(), QStringLiteral("Theme accent parsed"));
            }
            delete theme;
        }
    }

    const QVariantList candidates{
        makeCandidate(0, QStringLiteral("1"), QStringLiteral("你"),
                      QStringLiteral("ni")),
        makeCandidate(1, QStringLiteral("2"), QStringLiteral("好"),
                      QStringLiteral("hao")),
        makeCandidate(2, QStringLiteral("3"), QStringLiteral("你好"),
                      QString()),
    };

    // --- CandidateBar.qml --------------------------------------------------
    {
        QObject *bar =
            createComponent(engine, QStringLiteral("CandidateBar.qml"));
        check(bar != nullptr, QStringLiteral("CandidateBar.qml loads"));
        if (bar) {
            check(bar->objectName() == QStringLiteral("candidateBar"),
                  QStringLiteral("CandidateBar objectName"));
            bar->setProperty("themeData", themeData);
            bar->setProperty("preedit", QStringLiteral("nihao"));
            bar->setProperty("preeditCursor", 5);
            bar->setProperty("auxLabel", QStringLiteral("1/2"));
            bar->setProperty("auxStatus", QStringLiteral("abc"));
            bar->setProperty("statusText", QStringLiteral("中"));
            bar->setProperty("candidates", candidates);
            bar->setProperty("cursorIndex", 1);
            bar->setProperty("hasPrev", false);
            bar->setProperty("hasNext", true);
            bar->setProperty("currentPage", 0);
            bar->setProperty("totalPages", 2);
            pumpEvents(120);

            QObject::connect(bar, SIGNAL(candidateClicked(int)), &probe,
                             SLOT(onCandidateClicked(int)));
            QObject::connect(bar, SIGNAL(pageRequested(bool)), &probe,
                             SLOT(onPageRequested(bool)));
            QObject::connect(bar, SIGNAL(expandClicked()), &probe,
                             SLOT(onExpandClicked()));

            const QVariantList summary =
                bar->property("candidates").toList();
            check(summary.size() == 3,
                  QStringLiteral("CandidateBar exposes 3 candidates"));
            check(bar->property("cursorBefore").toString() ==
                      QStringLiteral("nihao"),
                  QStringLiteral("Cursor split renders preedit cursor"));
            check(bar->property("width").toReal() > 0 ||
                      bar->property("implicitWidth").toReal() > 0,
                  QStringLiteral("CandidateBar has laid-out width"));

            QMetaObject::invokeMethod(bar, "activateCandidate",
                                      Q_ARG(QVariant, 2));
            check(probe.candidateClicks == 1 && probe.lastCandidate == 2,
                  QStringLiteral("activateCandidate emits candidateClicked(2)"));
            QMetaObject::invokeMethod(bar, "requestPage",
                                      Q_ARG(QVariant, true));
            check(probe.pageRequests == 1 && probe.lastPageNext,
                  QStringLiteral("requestPage emits pageRequested(true)"));
            QMetaObject::invokeMethod(bar, "requestPage",
                                      Q_ARG(QVariant, false));
            check(probe.pageRequests == 2 && !probe.lastPageNext,
                  QStringLiteral("requestPage(false) emits pageRequested(false)"));
            delete bar;
        }
    }

    // --- CandidateList.qml -------------------------------------------------
    {
        QObject *list =
            createComponent(engine, QStringLiteral("CandidateList.qml"));
        check(list != nullptr, QStringLiteral("CandidateList.qml loads"));
        if (list) {
            list->setProperty("themeData", themeData);
            list->setProperty("candidates", candidates);
            list->setProperty("cursorIndex", 0);
            list->setProperty("hasNext", true);
            list->setProperty("hasPrev", false);
            list->setProperty("currentPage", 0);
            list->setProperty("totalPages", 2);
            pumpEvents(100);

            SmokeProbe listProbe;
            QObject::connect(list, SIGNAL(candidateClicked(int)), &listProbe,
                             SLOT(onCandidateClicked(int)));
            QMetaObject::invokeMethod(list, "activate", Q_ARG(QVariant, 1));
            check(listProbe.candidateClicks == 1 &&
                      listProbe.lastCandidate == 1,
                  QStringLiteral("CandidateList.activate emits model index"));
            QMetaObject::invokeMethod(list, "hover", Q_ARG(QVariant, 2));
            delete list;
        }
    }

    // --- ExtendedPanel.qml -------------------------------------------------
    {
        QObject *panel =
            createComponent(engine, QStringLiteral("ExtendedPanel.qml"));
        check(panel != nullptr, QStringLiteral("ExtendedPanel.qml loads"));
        if (panel) {
            QVariantList all;
            for (int i = 0; i < 8; ++i) {
                all.append(makeCandidate(i, QString::number(i + 1),
                                         QStringLiteral("词%1").arg(i + 1),
                                         QStringLiteral("注释%1").arg(i + 1)));
            }
            panel->setProperty("themeData", themeData);
            panel->setProperty("allCandidates", all);
            panel->setProperty("detail", all.at(3));
            panel->setProperty("auxFilter", QStringLiteral("abc"));
            panel->setProperty("sentenceCandidates",
                               QVariantList{makeCandidate(0, QStringLiteral("1"),
                                                          QStringLiteral("整句一"),
                                                          QString())});
            panel->setProperty("spanCandidates",
                               QVariantList{makeCandidate(0, QStringLiteral("1"),
                                                          QStringLiteral("跨度"),
                                                          QString())});
            pumpEvents(120);

            QObject::connect(panel, SIGNAL(candidateClicked(int)), &probe,
                             SLOT(onCandidateClicked(int)));
            QObject::connect(panel, SIGNAL(closeRequested()), &probe,
                             SLOT(onExtendedCloseRequested()));

            check(panel->property("detailText").toString() ==
                      QStringLiteral("词4"),
                  QStringLiteral("ExtendedPanel detail renders"));
            check(panel->property("detailIndex").toInt() == 3 &&
                      panel->property("detailComment").toString() ==
                          QStringLiteral("注释4"),
                  QStringLiteral("ExtendedPanel detail index/comment"));
            probe.candidateClicks = 0;
            probe.lastCandidate = -1;
            QMetaObject::invokeMethod(panel, "activateAll",
                                      Q_ARG(QVariant, 5));
            check(probe.candidateClicks == 1 && probe.lastCandidate == 5,
                  QStringLiteral("activateAll emits candidate model index 5"));
            QMetaObject::invokeMethod(panel, "activateSentence",
                                      Q_ARG(QVariant, 0));
            QMetaObject::invokeMethod(panel, "activateSpan", Q_ARG(QVariant, 0));
            QMetaObject::invokeMethod(panel, "closeRequested");
            pumpEvents(60);
            check(probe.extendedCloseClicks == 1,
                  QStringLiteral("closeRequested signal emits once"));
            delete panel;
        }
    }

    // --- DictationOverlay.qml ----------------------------------------------
    {
        QObject *overlay =
            createComponent(engine, QStringLiteral("DictationOverlay.qml"));
        check(overlay != nullptr, QStringLiteral("DictationOverlay.qml loads"));
        if (overlay) {
            overlay->setProperty("themeData", themeData);
            QObject::connect(overlay, SIGNAL(pressStarted()), &probe,
                             SLOT(onDictationPressStarted()));
            QObject::connect(overlay, SIGNAL(pressEnded()), &probe,
                             SLOT(onDictationPressEnded()));
            QObject::connect(overlay, SIGNAL(cancelled()), &probe,
                             SLOT(onDictationCancelled()));

            QMetaObject::invokeMethod(overlay, "start");
            pumpEvents(150);
            check(overlay->property("pressed").toBool() &&
                      overlay->property("pulsing").toBool() &&
                      probe.pressStarted == 1,
                  QStringLiteral("Dictation start() enters recording state"));
            pumpEvents(1300);
            check(overlay->property("pressed").toBool() &&
                      overlay->property("state").toString() ==
                          QStringLiteral("recording") &&
                      overlay->property("elapsedMs").toInt() >= 1000,
                  QStringLiteral("Dictation keeps recording past 1s without auto-stop"));
            QMetaObject::invokeMethod(overlay, "updatePartial",
                                      Q_ARG(QVariant, QStringLiteral("你好世")));
            check(overlay->property("partialText").toString() ==
                      QStringLiteral("你好世"),
                  QStringLiteral("updatePartial updates partialText"));
            QMetaObject::invokeMethod(overlay, "setError",
                                      Q_ARG(QVariant, QStringLiteral("麦克风错误")));
            check(overlay->property("state").toString() ==
                          QStringLiteral("error") &&
                      overlay->property("errorText").toString() ==
                          QStringLiteral("麦克风错误"),
                  QStringLiteral("setError enters error state"));
            QMetaObject::invokeMethod(overlay, "cancel");
            check(probe.cancelled == 1,
                  QStringLiteral("cancel emits cancelled"));
            QMetaObject::invokeMethod(overlay, "start");
            QMetaObject::invokeMethod(overlay, "stop");
            check(probe.pressEnded == 1,
                  QStringLiteral("stop emits pressEnded"));
            pumpEvents(60);
            delete overlay;
        }
    }

    check(qmlWarnings.isEmpty(),
          QStringLiteral("no QML warnings/reference errors (got %1)")
              .arg(qmlWarnings.size()));
    for (const QString &warning : qmlWarnings) {
        qCritical().noquote() << "QML WARNING:" << warning;
    }

    if (failures == 0) {
        qInfo().noquote() << "qml_smoke: PASS";
        return 0;
    }
    qCritical().noquote() << "qml_smoke: FAIL (" << failures << "checks)";
    return 1;
}

#include "qml_smoke.moc"
