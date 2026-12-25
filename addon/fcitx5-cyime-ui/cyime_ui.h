#ifndef CYIME_UI_H_
#define CYIME_UI_H_

#include <fcitx-utils/event.h>
#include <fcitx-utils/eventloopinterface.h>
#include <fcitx-utils/handlertable.h>
#include <fcitx-utils/trackableobject.h>
#include <fcitx/addoninstance.h>
#include <fcitx/addonmanager.h>
#include <fcitx/candidatelist.h>
#include <fcitx/event.h>
#include <fcitx/instance.h>
#include <fcitx/userinterface.h>

#include <QString>
#include <QStringList>
#include <QVariantList>
#include <QVariantMap>

#include <memory>
#include <string>
#include <vector>

class QGuiApplication;
class QQmlEngine;
class QQuickItem;
class QQuickView;
class CyimeUIBridge;

namespace cyime_ui {
class WaylandWindowTracker;
}

// fcitx5 UserInterface addon backed by Qt6/QML (ui/qml embedded as qrc:/cyime/ui).
FCITX_ADDON_DECLARE_FUNCTION(CyimeUI, showDictation,
                            void(bool, const std::string &));
FCITX_ADDON_DECLARE_FUNCTION(CyimeUI, setDictationError,
                            void(const std::string &));
FCITX_ADDON_DECLARE_FUNCTION(CyimeUI, showExtendedPanel, void());
FCITX_ADDON_DECLARE_FUNCTION(CyimeUI, hideExtendedPanel, void());
FCITX_ADDON_DECLARE_FUNCTION(CyimeUI, hideAllPanels, void());
FCITX_ADDON_DECLARE_FUNCTION(CyimeUI, hideSymbolPanel, void());

namespace fcitx {

class CyimeUI : public fcitx::UserInterface {
public:
    explicit CyimeUI(fcitx::AddonManager *manager);
    ~CyimeUI() override;

    void update(fcitx::UserInterfaceComponent component,
                fcitx::InputContext *ic) override;
    bool available() override;
    void suspend() override;
    void resume() override;

    // Control API for same-process addons / future control channels. Exported via
    // the fcitx addon function table, see FCITX_ADDON_EXPORT_FUNCTION below.
    void showDictation(bool visible, const std::string &partial);
    void setDictationError(const std::string &error);
    void showExtendedPanel();
    void hideExtendedPanel();
    void hideAllPanels();
    void hideSymbolPanel();

    FCITX_ADDON_EXPORT_FUNCTION(CyimeUI, showDictation);
    FCITX_ADDON_EXPORT_FUNCTION(CyimeUI, setDictationError);
    FCITX_ADDON_EXPORT_FUNCTION(CyimeUI, showExtendedPanel);
    FCITX_ADDON_EXPORT_FUNCTION(CyimeUI, hideExtendedPanel);
    FCITX_ADDON_EXPORT_FUNCTION(CyimeUI, hideAllPanels);
    FCITX_ADDON_EXPORT_FUNCTION(CyimeUI, hideSymbolPanel);

private:
    friend class ::CyimeUIBridge;

    bool ensureQt();
    void ensureEngine();
    QQuickView *createView(const QString &qmlFile, bool focusable,
                           QQuickItem **rootOut);
    void watchEvents();
    void enforceServerSideInputPanel(fcitx::InputContext *ic);

    void loadTheme();
    void loadThemeData();
    bool reloadThemeFromConfigIfChanged();
    void scheduleThemeWatch();
    void applyThemeToRoot(QQuickItem *root);
    void applyThemeToAll();

    fcitx::InputContext *trackedContext() const;
    void refreshPanel(fcitx::InputContext *ic);
    void hideInputPanels();
    void hideExtendedPanelInternal();

    void positionBar();
    void positionExtended();
    void positionDictation();
    void placeNearCursor(fcitx::InputContext *ic, QQuickView *view, int gap,
                         bool preferBelow);
    void startWindowTracker();
    void onWaylandWindowChanged();
    void repositionVisiblePanels();

    void onCandidateClicked(int pageIndex);
    void onPageRequested(bool next);
    void onExpandClicked();
    void onSymbolRequested();
    void onSymbolChosen(const QString &text);
    void onSymbolClosed();
    void ensureSymbolData();
    void positionSymbol();
    void hideSymbolPanelInternal();
    void onExtendedCandidateClicked(int globalIndex);
    void onExtendedClosed();

    void startPump();
    void stopPumpIfIdle();
    void processQtEvents();
    bool anyPanelVisible() const;

    QVariantList buildAllCandidates(
        const std::shared_ptr<fcitx::CandidateList> &list) const;

    fcitx::AddonManager *manager_ = nullptr;
    fcitx::Instance *instance_ = nullptr;

    // ownedApp_ must outlive engine_ and every QQuickView.
    std::unique_ptr<QGuiApplication> ownedApp_;
    std::unique_ptr<QQmlEngine> engine_;
    std::unique_ptr<CyimeUIBridge> bridge_;
    std::unique_ptr<QQuickView> barView_;
    std::unique_ptr<QQuickView> extendedView_;
    std::unique_ptr<QQuickView> dictationView_;
    std::unique_ptr<QQuickView> symbolView_;
    QQuickItem *barRoot_ = nullptr;
    QQuickItem *extendedRoot_ = nullptr;
    QQuickItem *dictationRoot_ = nullptr;
    QQuickItem *symbolRoot_ = nullptr;
    std::unique_ptr<cyime_ui::WaylandWindowTracker> windowTracker_;

    fcitx::TrackableObjectReference<fcitx::InputContext> tracked_;
    std::vector<
        std::unique_ptr<fcitx::HandlerTableEntry<fcitx::EventHandler>>>
        watchers_;
    std::unique_ptr<fcitx::EventSourceTime> pump_;
    std::unique_ptr<fcitx::EventSourceTime> themeTimer_;

    QVariantMap themeData_;
    QString themeId_;
    bool themeConfigWatchEnabled_ = true;
    bool themeConfigStampValid_ = false;
    bool themeConfigExists_ = false;
    qint64 themeConfigMtimeMs_ = -1;
    qint64 themeConfigSize_ = -1;

    bool extendedActive_ = false;
    bool dictationActive_ = false;
    bool symbolPanelActive_ = false;
    bool symbolDataLoaded_ = false;
    QVariantList symbolGroups_;
    bool suspended_ = false;
    bool warnedNoQt_ = false;
    bool qtPumping_ = false;
};

} // namespace fcitx


#endif // CYIME_UI_H_
