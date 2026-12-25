#ifndef CYIME_UI_WAYLAND_WINDOW_TRACKER_H_
#define CYIME_UI_WAYLAND_WINDOW_TRACKER_H_

#include <functional>
#include <memory>

namespace fcitx {
class EventLoop;
}

namespace cyime_ui {

struct WaylandWindowGeometry {
    bool valid = false;
    int x = 0;
    int y = 0;
    int width = 0;
    int height = 0;
};

// Tracks the active window's client geometry over Plasma's experimental, internal
// org_kde_plasma_window_management protocol. Needed to turn a Wayland client's
// surface-relative cursor rectangle into global screen coordinates without
// going through KWin's interactive window picker.
class WaylandWindowTracker {
public:
    using ChangeCallback = std::function<void()>;

    WaylandWindowTracker(fcitx::EventLoop *loop, ChangeCallback onChange);
    ~WaylandWindowTracker();
    WaylandWindowTracker(const WaylandWindowTracker &) = delete;
    WaylandWindowTracker &operator=(const WaylandWindowTracker &) = delete;

    bool start();
    WaylandWindowGeometry activeClientGeometry() const;

private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

} // namespace cyime_ui

#endif // CYIME_UI_WAYLAND_WINDOW_TRACKER_H_
