#include "cyime_ui.h"
#include "popup_geometry.h"
#include "theme_config.h"
#include "symbol_data.h"
#include "wayland_window_tracker.h"

#include <fcitx-utils/key.h>
#include <fcitx-utils/keysym.h>
#include <fcitx-utils/log.h>
#include <fcitx/action.h>
#include <fcitx/addonfactory.h>
#include <fcitx/event.h>
#include <fcitx/inputcontext.h>
#include <fcitx/inputcontextmanager.h>
#include <fcitx/inputpanel.h>
#include <fcitx/statusarea.h>
#include <fcitx/text.h>

#include <QCoreApplication>
#include <QDir>
#include <QEvent>
#include <QEventLoop>
#include <QFile>
#include <QFileInfo>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonParseError>
#include <QMetaObject>
#include <QObject>
#include <QPoint>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickView>
#include <QQuickWindow>
#include <QSGRendererInterface>
#include <QScreen>
#include <QString>
#include <QStringList>
#include <QUrl>
#include <QVariant>
#include <QWindow>

#include <algorithm>
#include <ctime>
#include <cmath>
#include <cstdint>
#include <exception>
#include <string>
#include <utility>

// Qt defines foreach as an object-like macro, colliding with InputContextManager::foreach.
#undef foreach

FCITX_DEFINE_LOG_CATEGORY(cyime_ui_log, "cyime-ui");

class CyimeUIBridge : public QObject {
    Q_OBJECT
public:
    explicit CyimeUIBridge(fcitx::CyimeUI *ui) : QObject(), ui_(ui) {}

public slots:
    void onCandidateClicked(int index) { ui_->onCandidateClicked(index); }
    void onPageRequested(bool next) { ui_->onPageRequested(next); }
    void onExpandClicked() { ui_->onExpandClicked(); }
    void onSymbolRequested() { ui_->onSymbolRequested(); }
    void onSymbolChosen(const QString &text) { ui_->onSymbolChosen(text); }
    void onSymbolClosed() { ui_->onSymbolClosed(); }
    void onExtendedCandidateClicked(int index) {
        ui_->onExtendedCandidateClicked(index);
    }
    void onExtendedClosed() { ui_->onExtendedClosed(); }
    void onDictationPressEnded() {
        ui_->dictationActive_ = false;
        ui_->stopPumpIfIdle();
    }
    void onDictationCancelled() {
        ui_->dictationActive_ = false;
        if (ui_->dictationView_) {
            ui_->dictationView_->hide();
        }
        ui_->stopPumpIfIdle();
    }

private:
    fcitx::CyimeUI *ui_;
};


namespace {

constexpr int kPumpIntervalUsec = 16000;
constexpr int kMaxExtendedCandidates = 200;
constexpr int kThemeWatchIntervalUsec = 500000;

void setItemProperty(QQuickItem *item, const char *name, const QVariant &value) {
    if (item) {
        item->setProperty(name, value);
    }
}

QString fromFcitxText(const fcitx::Text &text) {
    return QString::fromStdString(text.toString());
}

QString candidateLabel(const fcitx::CandidateList &list, int idx) {
    QString label = QString::fromStdString(list.label(idx).toString());
    if (label.isEmpty() && idx >= 0 && idx < list.size()) {
        const auto &word = list.candidate(idx);
        if (word.hasCustomLabel()) {
            label = QString::fromStdString(word.customLabel().toString());
        }
    }
    return label;
}

QVariantMap candidateToMap(int index, const QString &label,
                           const fcitx::CandidateWord &word) {
    QVariantMap map;
    map.insert(QStringLiteral("index"), index);
    map.insert(QStringLiteral("label"), label);
    map.insert(QStringLiteral("text"),
               QString::fromStdString(word.text().toString()));
    map.insert(QStringLiteral("comment"),
               QString::fromStdString(word.comment().toString()));
    return map;
}

// UTF-16 position expected by QML; fcitx::Text::cursor() is a UTF-8 byte offset.
int preeditCursorToUtf16(const QString &preedit, const fcitx::Text &text) {
    const int byteCursor = text.cursor();
    if (byteCursor < 0) {
        return -1;
    }
    const std::string utf8 = text.toString();
    if (byteCursor > static_cast<int>(utf8.size())) {
        return preedit.size();
    }
    return QString::fromStdString(utf8.substr(0, static_cast<size_t>(byteCursor)))
        .size();
}

int currentGlobalIndex(const fcitx::CandidateList &list) {
    if (auto *bulkCursor = list.toBulkCursor()) {
        const int idx = bulkCursor->globalCursorIndex();
        if (idx >= 0) {
            return idx;
        }
    }
    return list.cursorIndex();
}

QVariantMap currentDetail(const fcitx::CandidateList &list, bool bulk) {
    const int cursor = list.cursorIndex();
    if (cursor < 0 || cursor >= list.size()) {
        return {};
    }
    const auto &word = list.candidate(cursor);
    if (word.isPlaceHolder()) {
        return {};
    }
    const int index = bulk ? currentGlobalIndex(list) : cursor;
    return candidateToMap(index, candidateLabel(list, cursor), word);
}

} // namespace

fcitx::CyimeUI::CyimeUI(fcitx::AddonManager *manager)
    : manager_(manager), instance_(manager ? manager->instance() : nullptr) {
    loadTheme();
    if (ensureQt()) {
        watchEvents();
        if (auto *ic = instance_->lastFocusedInputContext()) {
            tracked_ = ic->watch();
            refreshPanel(ic);
        }
        startWindowTracker();
    } else {
        FCITX_WARN() << "cyime-ui: Qt6 GUI unavailable, UI addon inactive";
    }
    scheduleThemeWatch();
}

fcitx::CyimeUI::~CyimeUI() {
    for (QQuickView *view : {barView_.get(), extendedView_.get(),
                             dictationView_.get(), symbolView_.get()}) {
        if (view) {
            view->hide();
        }
    }
}

bool fcitx::CyimeUI::ensureQt() {
    if (engine_) {
        return true;
    }
    if (warnedNoQt_) {
        return false;
    }
    QCoreApplication *existing = QCoreApplication::instance();
    if (!existing) {
        const bool haveWayland = !qEnvironmentVariableIsEmpty("WAYLAND_DISPLAY");
        const bool haveX11 = !qEnvironmentVariableIsEmpty("DISPLAY");
        QString platform = qEnvironmentVariable("QT_QPA_PLATFORM");
        if (platform.isEmpty()) {
            if (!haveWayland && !haveX11) {
                warnedNoQt_ = true;
                FCITX_WARN() << "cyime-ui: no DISPLAY/WAYLAND_DISPLAY and no "
                                "QT_QPA_PLATFORM; cannot create Qt windows";
                return false;
            }
            // X11 (including XWayland) is preferred because fcitx cursor
            // positioning needs a window server that accepts global positions.
            platform = haveX11 ? QStringLiteral("xcb")
                               : QStringLiteral("wayland");
            qputenv("QT_QPA_PLATFORM", platform.toLocal8Bit());
        }
        static int argc = 1;
        static char arg0[] = "cyime-ui";
        static char *argv[] = {arg0, nullptr};
        ownedApp_ = std::make_unique<QGuiApplication>(argc, argv);
        QGuiApplication::setQuitOnLastWindowClosed(false);
        QQuickWindow::setDefaultAlphaBuffer(true);
    } else if (!qobject_cast<QGuiApplication *>(existing)) {
        warnedNoQt_ = true;
        FCITX_WARN() << "cyime-ui: a non-GUI QCoreApplication already exists; "
                        "Qt Quick windows cannot be created";
        return false;
    }
    // The panels are a few plain rectangles/texts. Software rasterization avoids
    // pulling the GPU driver and GL/RHI contexts into the fcitx5 process, which
    // costs ~150MB RSS for no visible benefit here.
    QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);

    engine_ = std::make_unique<QQmlEngine>();
    engine_->setOutputWarningsToStandardError(true);

    barView_.reset(
        createView(QStringLiteral("CandidateBar.qml"), false, &barRoot_));
    extendedView_.reset(
        createView(QStringLiteral("ExtendedPanel.qml"), false, &extendedRoot_));
    dictationView_.reset(createView(QStringLiteral("DictationOverlay.qml"),
                                    false, &dictationRoot_));
    symbolView_.reset(createView(QStringLiteral("SymbolPanel.qml"),
                                 false, &symbolRoot_));

    for (QQuickView *view : {barView_.get(), extendedView_.get(),
                             dictationView_.get(), symbolView_.get()}) {
        if (!view) {
            continue;
        }
        QObject::connect(view, &QWindow::widthChanged, view, [this, view]() {
            if (view == barView_.get()) {
                if (barView_ && barView_->isVisible()) {
                    positionBar();
                }
            } else if (view == extendedView_.get()) {
                if (extendedView_ && extendedView_->isVisible()) {
                    positionExtended();
                }
            } else if (view == dictationView_.get()) {
                if (dictationView_ && dictationView_->isVisible()) {
                    positionDictation();
                }
            } else if (view == symbolView_.get()) {
                if (symbolView_ && symbolView_->isVisible()) {
                    positionSymbol();
                }
            }
        });
        QObject::connect(view, &QWindow::heightChanged, view, [this, view]() {
            if (view == barView_.get()) {
                if (barView_ && barView_->isVisible()) {
                    positionBar();
                }
            } else if (view == extendedView_.get()) {
                if (extendedView_ && extendedView_->isVisible()) {
                    positionExtended();
                }
            } else if (view == dictationView_.get()) {
                if (dictationView_ && dictationView_->isVisible()) {
                    positionDictation();
                }
            } else if (view == symbolView_.get()) {
                if (symbolView_ && symbolView_->isVisible()) {
                    positionSymbol();
                }
            }
        });
    }

    bridge_ = std::make_unique<CyimeUIBridge>(this);
    if (barRoot_) {
        QObject::connect(barRoot_, SIGNAL(candidateClicked(int)), bridge_.get(),
                         SLOT(onCandidateClicked(int)));
        QObject::connect(barRoot_, SIGNAL(pageRequested(bool)), bridge_.get(),
                         SLOT(onPageRequested(bool)));
        QObject::connect(barRoot_, SIGNAL(expandClicked()), bridge_.get(),
                         SLOT(onExpandClicked()));
        QObject::connect(barRoot_, SIGNAL(symbolRequested()), bridge_.get(),
                         SLOT(onSymbolRequested()));
    }
    if (extendedRoot_) {
        QObject::connect(extendedRoot_, SIGNAL(candidateClicked(int)),
                         bridge_.get(),
                         SLOT(onExtendedCandidateClicked(int)));
        QObject::connect(extendedRoot_, SIGNAL(closeRequested()),
                         bridge_.get(), SLOT(onExtendedClosed()));
    }
    if (symbolRoot_) {
        QObject::connect(symbolRoot_, SIGNAL(symbolChosen(QString)),
                         bridge_.get(), SLOT(onSymbolChosen(QString)));
        QObject::connect(symbolRoot_, SIGNAL(closeRequested()), bridge_.get(),
                         SLOT(onSymbolClosed()));
    }
    if (dictationRoot_) {
        QObject::connect(dictationRoot_, SIGNAL(pressEnded()), bridge_.get(),
                         SLOT(onDictationPressEnded()));
        QObject::connect(dictationRoot_, SIGNAL(cancelled()), bridge_.get(),
                         SLOT(onDictationCancelled()));
    }

    applyThemeToAll();
    return true;
}

void fcitx::CyimeUI::ensureEngine() {
    if (!engine_) {
        ensureQt();
    }
}

QQuickView *fcitx::CyimeUI::createView(const QString &qmlFile, bool focusable,
                                QQuickItem **rootOut) {
    *rootOut = nullptr;
    if (!engine_) {
        return nullptr;
    }
    auto view = std::make_unique<QQuickView>(engine_.get(), nullptr);
    view->setColor(Qt::transparent);
    Qt::WindowFlags flags = Qt::Tool | Qt::FramelessWindowHint |
                            Qt::WindowStaysOnTopHint;
    if (!focusable) {
        flags |= Qt::WindowDoesNotAcceptFocus;
    }
    view->setFlags(flags);
    view->setResizeMode(QQuickView::SizeViewToRootObject);
    view->setSource(QUrl(QStringLiteral("qrc:") +
                         QStringLiteral(CYIME_UI_QML_RESOURCE_PREFIX "/") +
                         qmlFile));
    if (view->status() != QQuickView::Ready) {
        FCITX_WARN() << "cyime-ui: failed to load" << qmlFile.toStdString();
        for (const QQmlError &error : view->errors()) {
            FCITX_WARN() << "cyime-ui:" << error.toString().toStdString();
        }
    }
    *rootOut = view->rootObject();
    if (*rootOut && !themeData_.isEmpty()) {
        (*rootOut)->setProperty("themeData", themeData_);
    }
    view->hide();
    return view.release();
}

void fcitx::CyimeUI::watchEvents() {
    if (!instance_) {
        return;
    }
    const auto pre = fcitx::EventWatcherPhase::PreInputMethod;

    auto &icManager = instance_->inputContextManager();
    (icManager.foreach)([this](fcitx::InputContext *ic) {
        enforceServerSideInputPanel(ic);
        return true;
    });

    // Wayland toolkit IM modules (fcitx5-qt / fcitx5-gtk) advertise a
    // client-side candidate panel and render it with fcitx5's classicui theme,
    // which bypasses this addon's theme. Drop the flag so input panel updates
    // are always routed to the active fcitx5 UI addon.
    watchers_.emplace_back(
        instance_->watchEvent<fcitx::EventType::InputContextCapabilityChanged>(
            pre, [this](fcitx::CapabilityChangedEvent &event) {
                enforceServerSideInputPanel(event.inputContext());
            }));

    watchers_.emplace_back(
        instance_->watchEvent<fcitx::EventType::FocusGroupFocusChanged>(
            pre, [this](fcitx::FocusGroupFocusChangedEvent &event) {
                if (suspended_) {
                    return;
                }
                fcitx::InputContext *next = event.newFocus();
                fcitx::InputContext *prev = event.oldFocus();
                if (next != tracked_.get()) {
                    tracked_ = next ? next->watch()
                                    : fcitx::TrackableObjectReference<
                                          fcitx::InputContext>();
                }
                if (prev != next) {
                    hideExtendedPanelInternal();
                    hideSymbolPanelInternal();
                }
                refreshPanel(next);
            }));

    watchers_.emplace_back(
        instance_->watchEvent<fcitx::EventType::InputContextFocusIn>(
            pre, [this](fcitx::FocusInEvent &event) {
                if (suspended_) {
                    return;
                }
                fcitx::InputContext *ic = event.inputContext();
                if (!ic) {
                    return;
                }
                if (ic != tracked_.get()) {
                    tracked_ = ic->watch();
                }
                enforceServerSideInputPanel(ic);
                refreshPanel(ic);
            }));

    watchers_.emplace_back(
        instance_->watchEvent<fcitx::EventType::InputContextFocusOut>(
            pre, [this](fcitx::FocusOutEvent &event) {
                if (event.inputContext() != tracked_.get()) {
                    return;
                }
                hideInputPanels();
            }));

    watchers_.emplace_back(
        instance_->watchEvent<fcitx::EventType::InputContextDestroyed>(
            pre, [this](fcitx::InputContextDestroyedEvent &event) {
                if (!tracked_.isValid() ||
                    event.inputContext() == tracked_.get()) {
                    tracked_ = fcitx::TrackableObjectReference<fcitx::InputContext>();
                    hideInputPanels();
                }
            }));

    watchers_.emplace_back(
        instance_->watchEvent<fcitx::EventType::InputContextCursorRectChanged>(
            pre, [this](fcitx::CursorRectChangedEvent &event) {
                if (event.inputContext() != tracked_.get()) {
                    return;
                }
                repositionVisiblePanels();
            }));

    watchers_.emplace_back(
        instance_->watchEvent<fcitx::EventType::InputContextReset>(
            pre, [this](fcitx::ResetEvent &event) {
                if (event.inputContext() == tracked_.get()) {
                    refreshPanel(event.inputContext());
                }
            }));

    watchers_.emplace_back(
        instance_->watchEvent<fcitx::EventType::GlobalConfigReloaded>(
            pre, [this](fcitx::GlobalConfigReloadedEvent &) {
                loadTheme();
                applyThemeToAll();
                symbolDataLoaded_ = false;
                symbolGroups_.clear();
                if (symbolPanelActive_) {
                    ensureSymbolData();
                }
            }));
}

void fcitx::CyimeUI::enforceServerSideInputPanel(fcitx::InputContext *ic) {
    if (!ic) {
        return;
    }
    const auto flags = ic->capabilityFlags();
    if (flags.test(fcitx::CapabilityFlag::ClientSideInputPanel)) {
        ic->setCapabilityFlags(
            flags.unset(fcitx::CapabilityFlag::ClientSideInputPanel));
    }
}

void fcitx::CyimeUI::loadTheme() {
    const QString env = cyime_ui::envThemeOverride();
    themeConfigWatchEnabled_ = env.isEmpty();
    QString requested;
    if (!env.isEmpty()) {
        requested = env;
    } else {
        requested = cyime_ui::configuredThemeFromFile();
        if (requested.isEmpty()) {
            requested = QStringLiteral("aurora");
        }
    }
    themeId_ = cyime_ui::sanitizeThemeId(requested);
    themeConfigStampValid_ = false;
    loadThemeData();
}

void fcitx::CyimeUI::loadThemeData() {
    themeData_.clear();
    for (const QString &dir : cyime_ui::themeSearchDirectories()) {
        const QString path =
            dir + QLatin1Char('/') + themeId_ + QStringLiteral(".json");
        QFile file(path);
        if (!file.exists()) {
            continue;
        }
        if (!file.open(QIODevice::ReadOnly)) {
            FCITX_WARN() << "cyime-ui: cannot open theme" << path.toStdString();
            continue;
        }
        QJsonParseError error{};
        const QJsonDocument doc = QJsonDocument::fromJson(file.readAll(), &error);
        if (error.error != QJsonParseError::NoError || !doc.isObject()) {
            FCITX_WARN() << "cyime-ui: invalid theme" << path.toStdString()
                         << error.errorString().toStdString();
            continue;
        }
        themeData_ = doc.object().toVariantMap();
        if (!themeData_.contains(QStringLiteral("id"))) {
            themeData_.insert(QStringLiteral("id"), themeId_);
        }
        if (!themeData_.contains(QStringLiteral("name"))) {
            themeData_.insert(QStringLiteral("name"), themeId_);
        }
        return;
    }
    FCITX_WARN() << "cyime-ui: theme" << themeId_.toStdString()
                 << "not found; Theme.qml defaults (aurora) are used";
}

bool fcitx::CyimeUI::reloadThemeFromConfigIfChanged() {
    const QFileInfo info(cyime_ui::configFilePath());
    const bool exists = info.exists();
    const qint64 mtime = exists ? info.lastModified().toMSecsSinceEpoch() : -1;
    const qint64 size = exists ? info.size() : -1;
    if (themeConfigStampValid_ && exists == themeConfigExists_ &&
        mtime == themeConfigMtimeMs_ && size == themeConfigSize_) {
        return false;
    }
    const bool configChanged = themeConfigStampValid_;
    themeConfigStampValid_ = true;
    themeConfigExists_ = exists;
    themeConfigMtimeMs_ = mtime;
    themeConfigSize_ = size;
    if (configChanged) {
        symbolDataLoaded_ = false;
        symbolGroups_.clear();
        if (symbolPanelActive_) {
            ensureSymbolData();
        }
    }
    if (!themeConfigWatchEnabled_) {
        return false;
    }
    QString requested;
    if (exists) {
        requested = cyime_ui::configuredThemeFromFile();
    }
    if (requested.isEmpty()) {
        requested = QStringLiteral("aurora");
    }
    const QString wanted = cyime_ui::sanitizeThemeId(requested);
    if (wanted == themeId_) {
        return false;
    }
    themeId_ = wanted;
    loadThemeData();
    applyThemeToAll();
    FCITX_INFO() << "cyime-ui: theme switched to" << themeId_.toStdString();
    return true;
}

void fcitx::CyimeUI::scheduleThemeWatch() {
    if (!instance_ || themeTimer_) {
        return;
    }
    struct timespec ts{};
    clock_gettime(CLOCK_MONOTONIC, &ts);
    const uint64_t now = static_cast<uint64_t>(ts.tv_sec) * 1000000ULL +
                         static_cast<uint64_t>(ts.tv_nsec) / 1000ULL;
    themeTimer_ = instance_->eventLoop().addTimeEvent(
        CLOCK_MONOTONIC, now + kThemeWatchIntervalUsec, 1000,
        [this](fcitx::EventSourceTime *source, uint64_t) {
            reloadThemeFromConfigIfChanged();
            source->setNextInterval(kThemeWatchIntervalUsec);
            source->setEnabled(true);
            return true;
        });
}

void fcitx::CyimeUI::applyThemeToRoot(QQuickItem *root) {
    if (!root) {
        return;
    }
    if (themeData_.isEmpty()) {
        setItemProperty(root, "themeData", QVariant());
    } else {
        setItemProperty(root, "themeData", themeData_);
    }
}

void fcitx::CyimeUI::applyThemeToAll() {
    applyThemeToRoot(barRoot_);
    applyThemeToRoot(extendedRoot_);
    applyThemeToRoot(dictationRoot_);
    applyThemeToRoot(symbolRoot_);
}

fcitx::InputContext *fcitx::CyimeUI::trackedContext() const {
    if (!tracked_.isValid()) {
        return nullptr;
    }
    return tracked_.get();
}

QVariantList fcitx::CyimeUI::buildAllCandidates(
    const std::shared_ptr<fcitx::CandidateList> &list) const {
    QVariantList out;
    if (!list || list->empty()) {
        return out;
    }
    if (auto *bulk = list->toBulk()) {
        int total = -1;
        try {
            total = bulk->totalSize();
        } catch (...) {
            total = -1;
        }
        const int limit =
            total >= 0 ? std::min(total, kMaxExtendedCandidates)
                       : kMaxExtendedCandidates;
        for (int i = 0; i < limit; ++i) {
            try {
                const fcitx::CandidateWord &word = bulk->candidateFromAll(i);
                if (word.isPlaceHolder()) {
                    continue;
                }
                out.append(candidateToMap(i, QString::number(i + 1), word));
            } catch (const std::exception &) {
                break;
            } catch (...) {
                break;
            }
        }
        if (!out.isEmpty()) {
            return out;
        }
    }
    for (int i = 0; i < list->size(); ++i) {
        const fcitx::CandidateWord &word = list->candidate(i);
        if (word.isPlaceHolder()) {
            continue;
        }
        out.append(candidateToMap(i, candidateLabel(*list, i), word));
    }
    return out;
}

void fcitx::CyimeUI::refreshPanel(fcitx::InputContext *ic) {
    if (!ic || !engine_ || suspended_) {
        return;
    }
    reloadThemeFromConfigIfChanged();
    if (ic != tracked_.get() && ic->hasFocus()) {
        tracked_ = ic->watch();
    }
    const fcitx::InputPanel &panel = ic->inputPanel();
    const QString preedit = fromFcitxText(panel.preedit());
    const int preeditCursor = preeditCursorToUtf16(preedit, panel.preedit());
    const QString auxLabel = fromFcitxText(panel.auxUp());
    const QString auxStatus = fromFcitxText(panel.auxDown());
    const QString overlay = fromFcitxText(panel.overlayMessage());

    QStringList statusParts;
    for (fcitx::Action *action : ic->statusArea().allActions()) {
        if (!action || action->isSeparator()) {
            continue;
        }
        QString text = QString::fromStdString(action->shortText(ic));
        if (text.isEmpty()) {
            text = QString::fromStdString(action->longText(ic));
        }
        if (!text.isEmpty()) {
            statusParts << text;
        }
    }
    const QString statusText = statusParts.join(QLatin1Char(' '));

    QVariantList candidates;
    int displayCursor = -1;
    bool hasPrev = false;
    bool hasNext = false;
    int currentPage = -1;
    int totalPages = -1;
    std::shared_ptr<fcitx::CandidateList> list = panel.candidateList();
    if (list) {
        if (auto *pageable = list->toPageable()) {
            hasPrev = pageable->hasPrev();
            hasNext = pageable->hasNext();
            currentPage = pageable->currentPage();
            totalPages = pageable->totalPages();
        }
        const int cursor = list->cursorIndex();
        for (int i = 0; i < list->size(); ++i) {
            const fcitx::CandidateWord &word = list->candidate(i);
            if (word.isPlaceHolder()) {
                continue;
            }
            if (i == cursor) {
                displayCursor = candidates.size();
            }
            candidates.append(
                candidateToMap(i, candidateLabel(*list, i), word));
        }
    }

    setItemProperty(barRoot_, "preedit", preedit);
    setItemProperty(barRoot_, "preeditCursor", preeditCursor);
    setItemProperty(barRoot_, "auxLabel", auxLabel);
    setItemProperty(barRoot_, "auxStatus", auxStatus);
    setItemProperty(barRoot_, "overlayMessage", overlay);
    setItemProperty(barRoot_, "statusText", statusText);
    setItemProperty(barRoot_, "candidates", candidates);
    setItemProperty(barRoot_, "cursorIndex", displayCursor);
    setItemProperty(barRoot_, "hasPrev", hasPrev);
    setItemProperty(barRoot_, "hasNext", hasNext);
    setItemProperty(barRoot_, "currentPage", currentPage);
    setItemProperty(barRoot_, "totalPages", totalPages);
    setItemProperty(barRoot_, "symbolActive", symbolPanelActive_);

    if (extendedRoot_ && extendedActive_) {
        const QVariantList all = buildAllCandidates(list);
        setItemProperty(extendedRoot_, "allCandidates", all);
        QVariantMap detail;
        if (list) {
            const bool bulk = list->toBulk() != nullptr;
            detail = currentDetail(*list, bulk);
            if (detail.isEmpty()) {
                const int cursor = list->cursorIndex();
                if (cursor >= 0 && cursor < list->size() &&
                    !list->candidate(cursor).isPlaceHolder()) {
                    const int index = bulk ? currentGlobalIndex(*list) : cursor;
                    detail = candidateToMap(index, candidateLabel(*list, cursor),
                                            list->candidate(cursor));
                }
            }
        }
        setItemProperty(extendedRoot_, "detail",
                        detail.isEmpty() ? QVariant() : QVariant(detail));
        setItemProperty(extendedRoot_, "auxFilter", auxStatus);
    }

    const bool hasContent = !preedit.isEmpty() || !auxLabel.isEmpty() ||
                            !auxStatus.isEmpty() || !overlay.isEmpty() ||
                            !statusText.isEmpty() || !candidates.isEmpty();
    const bool shouldShow = hasContent && ic->hasFocus();

    if (shouldShow) {
        if (barRoot_) {
            setItemProperty(barRoot_, "extendedActive", extendedActive_);
        }
        if (barView_ && !barView_->isVisible()) {
            barView_->show();
        }
        positionBar();
        startPump();
    } else {
        if (barView_ && barView_->isVisible()) {
            barView_->hide();
        }
        if (extendedActive_) {
            hideExtendedPanelInternal();
        }
    }

    if (extendedActive_ && extendedRoot_ && extendedView_) {
        if (!shouldShow) {
            hideExtendedPanelInternal();
        } else {
            if (!extendedView_->isVisible()) {
                extendedView_->show();
            }
            positionExtended();
        }
    }
    stopPumpIfIdle();
}

void fcitx::CyimeUI::hideInputPanels() {
    if (barView_ && barView_->isVisible()) {
        barView_->hide();
    }
    setItemProperty(barRoot_, "extendedActive", false);
    hideExtendedPanelInternal();
    hideSymbolPanelInternal();
    stopPumpIfIdle();
}

void fcitx::CyimeUI::hideExtendedPanelInternal() {
    extendedActive_ = false;
    if (extendedView_ && extendedView_->isVisible()) {
        extendedView_->hide();
    }
    setItemProperty(barRoot_, "extendedActive", false);
    stopPumpIfIdle();
}

static QScreen *screenForCursor(const QRect &cursor) {
    QScreen *primary = QGuiApplication::primaryScreen();
    if (!cursor.isNull()) {
        if (QScreen *at = QGuiApplication::screenAt(
                QPoint(cursor.left(), cursor.top() + cursor.height() / 2))) {
            return at;
        }
        QScreen *nearest = nullptr;
        qint64 bestDistance = 0;
        const QPoint anchor = cursor.center();
        for (QScreen *candidate : QGuiApplication::screens()) {
            const QRect geo = candidate->geometry();
            const qint64 dx = anchor.x() < geo.left()
                                  ? geo.left() - anchor.x()
                                  : (anchor.x() > geo.right()
                                         ? anchor.x() - geo.right()
                                         : 0);
            const qint64 dy = anchor.y() < geo.top()
                                  ? geo.top() - anchor.y()
                                  : (anchor.y() > geo.bottom()
                                         ? anchor.y() - geo.bottom()
                                         : 0);
            const qint64 distance = dx * dx + dy * dy;
            if (!nearest || distance < bestDistance) {
                nearest = candidate;
                bestDistance = distance;
            }
        }
        if (nearest) {
            return nearest;
        }
    }
    return primary;
}

void fcitx::CyimeUI::startWindowTracker() {
    if (!instance_ || qEnvironmentVariable("CYIME_WAYLAND_TRACKING") == QStringLiteral("0")) {
        return;
    }
    if (!windowTracker_) {
        windowTracker_ = std::make_unique<cyime_ui::WaylandWindowTracker>(
            &instance_->eventLoop(), [this]() { onWaylandWindowChanged(); });
    }
    windowTracker_->start();
}

void fcitx::CyimeUI::onWaylandWindowChanged() {
    repositionVisiblePanels();
}

void fcitx::CyimeUI::repositionVisiblePanels() {
    if (!engine_ || suspended_) {
        return;
    }
    if (barView_ && barView_->isVisible()) {
        positionBar();
    }
    if (extendedView_ && extendedView_->isVisible()) {
        positionExtended();
    }
    if (dictationView_ && dictationView_->isVisible()) {
        positionDictation();
    }
    if (symbolView_ && symbolView_->isVisible()) {
        positionSymbol();
    }
}

void fcitx::CyimeUI::placeNearCursor(fcitx::InputContext *ic,
                                     QQuickView *view, int gap,
                                     bool preferBelow) {
    if (!view) {
        return;
    }
    bool hasCursor = false;
    QRect cursor;
    if (ic) {
        const fcitx::Rect &rect = ic->cursorRect();
        const bool relative =
            ic->capabilityFlags().test(fcitx::CapabilityFlag::RelativeRect);
        if (rect.width() > 0 || rect.height() > 0) {
            if (!relative) {
                hasCursor = true;
                cursor = QRect(rect.left(), rect.top(), rect.width(),
                               rect.height());
            } else if (windowTracker_) {
                const cyime_ui::WaylandWindowGeometry clientGeometry =
                    windowTracker_->activeClientGeometry();
                if (clientGeometry.valid) {
                    const QRect globalCursor =
                        cyime_ui::relativeCursorToGlobal(
                            QRect(clientGeometry.x, clientGeometry.y,
                                  clientGeometry.width,
                                  clientGeometry.height),
                            QRect(rect.left(), rect.top(), rect.width(),
                                  rect.height()),
                            ic->scaleFactor());
                    if (!globalCursor.isEmpty()) {
                        hasCursor = true;
                        cursor = globalCursor;
                    }
                }
            }
        }
    }
    QScreen *screen = hasCursor ? screenForCursor(cursor)
                                : QGuiApplication::primaryScreen();
    if (!screen) {
        return;
    }
    QRect area = screen->availableGeometry();
    if ((view == extendedView_.get() || view == symbolView_.get()) &&
        barView_ && barView_->isVisible()) {
        area = cyime_ui::panelArea(area, barView_->geometry(), gap);
    }
    QSize size = view->size();
    if (auto *root = view->rootObject(); root && view != dictationView_.get()) {
        setItemProperty(root, "availableWidth", area.width());
        setItemProperty(root, "availableHeight", area.height());
        size = root->size().toSize();
    }
    const QPoint pos = cyime_ui::placePopup(
        area, cursor, size, hasCursor, gap, preferBelow);
    view->setPosition(pos);
}

void fcitx::CyimeUI::positionBar() {
    if (!barView_) {
        return;
    }
    placeNearCursor(trackedContext(), barView_.get(), 4, true);
    if (symbolView_ && symbolView_->isVisible()) {
        positionSymbol();
    }
    if (extendedView_ && extendedView_->isVisible()) {
        positionExtended();
    }
}

void fcitx::CyimeUI::positionExtended() {
    if (!extendedView_) {
        return;
    }
    placeNearCursor(trackedContext(), extendedView_.get(), 8, false);
}

void fcitx::CyimeUI::positionDictation() {
    if (!dictationView_) {
        return;
    }
    placeNearCursor(trackedContext(), dictationView_.get(), 12, true);
}

void fcitx::CyimeUI::onCandidateClicked(int pageIndex) {
    fcitx::InputContext *ic = trackedContext();
    if (!ic) {
        return;
    }
    auto list = ic->inputPanel().candidateList();
    if (!list || pageIndex < 0 || pageIndex >= list->size()) {
        return;
    }
    const fcitx::CandidateWord &word = list->candidate(pageIndex);
    if (word.isPlaceHolder()) {
        return;
    }
    // select() is the engine-defined action for a candidate; commitString/reset
    // would desynchronise the input method state.
    word.select(ic);
    ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel, true);
}

void fcitx::CyimeUI::onPageRequested(bool next) {
    fcitx::InputContext *ic = trackedContext();
    if (!ic) {
        return;
    }
    fcitx::KeyEvent ev(ic, fcitx::Key(next ? FcitxKey_Page_Down : FcitxKey_Page_Up));
    if (ic->keyEvent(ev)) {
        ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel, true);
        refreshPanel(ic);
        return;
    }
    auto list = ic->inputPanel().candidateList();
    if (!list) {
        return;
    }
    auto *pageable = list->toPageable();
    if (!pageable) {
        return;
    }
    if (next) {
        if (pageable->hasNext()) {
            pageable->next();
        }
    } else if (pageable->hasPrev()) {
        pageable->prev();
    }
    ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel, true);
    refreshPanel(ic);
}

void fcitx::CyimeUI::hideSymbolPanel() {
    hideSymbolPanelInternal();
}

void fcitx::CyimeUI::onSymbolRequested() {
    if (symbolPanelActive_) {
        hideSymbolPanelInternal();
        return;
    }
    if (!ensureQt() || !symbolRoot_ || !symbolView_) {
        return;
    }
    ensureSymbolData();
    if (symbolGroups_.isEmpty()) {
        FCITX_WARN() << "cyime-ui: symbol data is unavailable";
        return;
    }
    hideExtendedPanelInternal();
    symbolPanelActive_ = true;
    setItemProperty(barRoot_, "symbolActive", true);
    if (!symbolView_->isVisible()) {
        symbolView_->show();
    }
    positionSymbol();
    startPump();
}

void fcitx::CyimeUI::ensureSymbolData() {
    if (symbolDataLoaded_) {
        return;
    }
    cyime_ui::SymbolPanelData data = cyime_ui::loadSymbolPanelData();
    symbolDataLoaded_ = true;
    symbolGroups_ = data.groups;
    if (symbolGroups_.isEmpty()) {
        FCITX_WARN() << "cyime-ui: embedded symbols.tsv produced no groups";
        return;
    }
    setItemProperty(symbolRoot_, "groups", symbolGroups_);
}

void fcitx::CyimeUI::onSymbolChosen(const QString &text) {
    if (text.isEmpty()) {
        return;
    }
    fcitx::InputContext *ic = trackedContext();
    if (!ic) {
        return;
    }
    if (!ic->inputPanel().preedit().empty() || ic->inputPanel().candidateList() ||
        !ic->inputPanel().clientPreedit().empty()) {
        ic->reset();
    }
    ic->commitString(text.toStdString());
}

void fcitx::CyimeUI::onSymbolClosed() {
    hideSymbolPanelInternal();
}

void fcitx::CyimeUI::positionSymbol() {
    if (!symbolView_) {
        return;
    }
    placeNearCursor(trackedContext(), symbolView_.get(), 8, false);
}

void fcitx::CyimeUI::hideSymbolPanelInternal() {
    symbolPanelActive_ = false;
    if (symbolView_ && symbolView_->isVisible()) {
        symbolView_->hide();
    }
    if (barRoot_) {
        setItemProperty(barRoot_, "symbolActive", false);
    }
    stopPumpIfIdle();
}

void fcitx::CyimeUI::onExpandClicked() {
    if (extendedActive_) {
        hideExtendedPanelInternal();
        return;
    }
    fcitx::InputContext *ic = trackedContext();
    if (!ic || !extendedView_) {
        return;
    }
    extendedActive_ = true;
    refreshPanel(ic);
    if (!extendedView_->isVisible()) {
        extendedView_->show();
    }
    positionExtended();
    setItemProperty(barRoot_, "extendedActive", true);
    startPump();
}

void fcitx::CyimeUI::onExtendedCandidateClicked(int globalIndex) {
    fcitx::InputContext *ic = trackedContext();
    if (!ic) {
        return;
    }
    auto list = ic->inputPanel().candidateList();
    if (!list) {
        return;
    }
    bool selected = false;
    if (auto *bulk = list->toBulk()) {
        try {
            const fcitx::CandidateWord &word =
                bulk->candidateFromAll(globalIndex);
            if (!word.isPlaceHolder()) {
                word.select(ic);
                selected = true;
            }
        } catch (const std::exception &) {
            selected = false;
        } catch (...) {
            selected = false;
        }
    } else if (globalIndex >= 0 && globalIndex < list->size()) {
        const fcitx::CandidateWord &word = list->candidate(globalIndex);
        if (!word.isPlaceHolder()) {
            word.select(ic);
            selected = true;
        }
    }
    if (selected) {
        ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel,
                                true);
    }
    refreshPanel(ic);
    if (extendedActive_) {
        positionExtended();
    }
}

void fcitx::CyimeUI::onExtendedClosed() {
    hideExtendedPanelInternal();
}

void fcitx::CyimeUI::startPump() {
    if (!instance_ || !engine_) {
        return;
    }
    fcitx::EventLoop &loop = instance_->eventLoop();
    if (!pump_) {
        struct timespec ts{};
        clock_gettime(CLOCK_MONOTONIC, &ts);
        const uint64_t now = static_cast<uint64_t>(ts.tv_sec) * 1000000ULL +
                             static_cast<uint64_t>(ts.tv_nsec) / 1000ULL;
        pump_ = loop.addTimeEvent(
            CLOCK_MONOTONIC, now + kPumpIntervalUsec, 1000,
            [this](fcitx::EventSourceTime *source, uint64_t) {
                processQtEvents();
                if (anyPanelVisible()) {
                    source->setNextInterval(kPumpIntervalUsec);
                    source->setEnabled(true);
                }
                return true;
            });
    } else if (!pump_->isEnabled()) {
        pump_->setNextInterval(kPumpIntervalUsec);
        pump_->setEnabled(true);
    }
}

void fcitx::CyimeUI::stopPumpIfIdle() {
    if (pump_ && pump_->isEnabled() && !anyPanelVisible()) {
        pump_->setEnabled(false);
    }
}

void fcitx::CyimeUI::processQtEvents() {
    if (qtPumping_ || !engine_) {
        return;
    }
    qtPumping_ = true;
    QCoreApplication::processEvents(QEventLoop::AllEvents, 8);
    // QML destroys its Repeater delegates and bindings via deleteLater(); with
    // no Qt exec() level running, processEvents() defers those forever and each
    // keystroke leaks QML objects. Deliver them explicitly.
    QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
    qtPumping_ = false;
}

bool fcitx::CyimeUI::anyPanelVisible() const {
    for (const QQuickView *view : {barView_.get(), extendedView_.get(),
                                   dictationView_.get(), symbolView_.get()}) {
        if (view && view->isVisible()) {
            return true;
        }
    }
    return false;
}

void fcitx::CyimeUI::update(fcitx::UserInterfaceComponent /*component*/,
                     fcitx::InputContext *ic) {
    refreshPanel(ic);
}

bool fcitx::CyimeUI::available() {
    return !suspended_ && engine_ != nullptr && !warnedNoQt_;
}

void fcitx::CyimeUI::suspend() {
    suspended_ = true;
    hideInputPanels();
    if (dictationView_ && dictationView_->isVisible()) {
        dictationView_->hide();
    }
}

void fcitx::CyimeUI::resume() {
    suspended_ = false;
    startWindowTracker();
    if (fcitx::InputContext *ic = trackedContext()) {
        refreshPanel(ic);
    }
}

void fcitx::CyimeUI::showDictation(bool visible, const std::string &partial) {
    if (!visible) {
        dictationActive_ = false;
        if (dictationView_ && dictationView_->isVisible()) {
            dictationView_->hide();
        }
        stopPumpIfIdle();
        return;
    }
    if (!ensureQt() || !dictationView_ || !dictationRoot_) {
        return;
    }
    const QString partialText = QString::fromStdString(partial);
    const bool freshRecording = !dictationActive_ || !dictationView_->isVisible();
    if (freshRecording) {
        // QML start() resets the elapsed timer and sets pressed=true.
        if (!QMetaObject::invokeMethod(dictationRoot_, "start")) {
            setItemProperty(dictationRoot_, "pressed", true);
        }
    }
    setItemProperty(dictationRoot_, "errorText", QString());
    setItemProperty(dictationRoot_, "partialText", partialText);
    setItemProperty(dictationRoot_, "batchText", partialText);
    dictationActive_ = true;
    if (!dictationView_->isVisible()) {
        dictationView_->show();
    }
    positionDictation();
    startPump();
}

void fcitx::CyimeUI::setDictationError(const std::string &error) {
    if (!dictationView_ || !dictationRoot_) {
        return;
    }
    const QString text = QString::fromStdString(error);
    QMetaObject::invokeMethod(dictationRoot_, "resetTimer");
    setItemProperty(dictationRoot_, "pressed", false);
    setItemProperty(dictationRoot_, "errorText", text);
    if (text.isEmpty()) {
        return;
    }
    dictationActive_ = true;
    if (!dictationView_->isVisible()) {
        dictationView_->show();
    }
    positionDictation();
    startPump();
}

void fcitx::CyimeUI::showExtendedPanel() {
    if (!ensureQt() || !extendedView_) {
        return;
    }
    if (extendedActive_) {
        positionExtended();
        return;
    }
    onExpandClicked();
}

void fcitx::CyimeUI::hideExtendedPanel() {
    hideExtendedPanelInternal();
    stopPumpIfIdle();
}

void fcitx::CyimeUI::hideAllPanels() {
    hideInputPanels();
    if (dictationView_ && dictationView_->isVisible()) {
        dictationView_->hide();
    }
    dictationActive_ = false;
    stopPumpIfIdle();
}

class CyimeUIFactory final : public fcitx::AddonFactory {
public:
    fcitx::AddonInstance *create(fcitx::AddonManager *manager) override {
        return new fcitx::CyimeUI(manager);
    }
};

FCITX_ADDON_FACTORY(CyimeUIFactory);

#include "cyime_ui.moc"
