#include "wayland_window_tracker.h"

#include <fcitx-utils/event.h>
#include <fcitx-utils/eventloopinterface.h>
#include <fcitx-utils/log.h>

#include <algorithm>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <string>
#include <unordered_map>
#include <utility>

#ifdef CYIME_UI_HAVE_WAYLAND
#include <cerrno>
#include <limits>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

#include <wayland-client.h>

#include "plasma-window-management-client-protocol.h"
#endif

namespace cyime_ui {

#ifdef CYIME_UI_HAVE_WAYLAND

struct WaylandWindowTracker::Impl {
    struct Window {
        Impl *impl = nullptr;
        org_kde_plasma_window *proxy = nullptr;
        std::string uuid;
        bool active = false;
        bool hasClientGeometry = false;
        WaylandWindowGeometry clientGeometry;
    };

    explicit Impl(fcitx::EventLoop *loop, ChangeCallback onChange)
        : loop_(loop), onChange_(std::move(onChange)) {}

    fcitx::EventLoop *loop_;
    ChangeCallback onChange_;
    wl_display *display_ = nullptr;
    wl_registry *registry_ = nullptr;
    org_kde_plasma_window_management *manager_ = nullptr;
    std::unique_ptr<fcitx::EventSourceIO> io_;
    std::unordered_map<std::string, std::unique_ptr<Window>> windows_;
    Window *active_ = nullptr;
    uint32_t managerId_ = 0;
    std::unique_ptr<fcitx::EventSourceTime> retry_;
    uint64_t retryDelay_ = 100000;
    bool pendingChange_ = false;

    void notify() { pendingChange_ = true; }

    void publishChanges() {
        if (std::exchange(pendingChange_, false) && onChange_) {
            onChange_();
        }
    }

    bool resolveActive() {
        Window *next = nullptr;
        for (auto &entry : windows_) {
            Window *window = entry.second.get();
            if (window->active) {
                next = window;
                break;
            }
        }
        if (next == active_) {
            return false;
        }
        active_ = next;
        return true;
    }

    void clearManager() {
        if (active_) {
            active_ = nullptr;
            notify();
        }
        for (auto &[_, window] : windows_) {
            org_kde_plasma_window_destroy(window->proxy);
        }
        windows_.clear();
        if (manager_) {
            org_kde_plasma_window_management_destroy(manager_);
            manager_ = nullptr;
        }
        managerId_ = 0;
    }

    void disconnect(bool reconnect) {
        if (io_) {
            io_->setEnabled(false);
        }
        clearManager();
        if (registry_) {
            wl_registry_destroy(registry_);
            registry_ = nullptr;
        }
        if (display_) {
            wl_display_disconnect(display_);
            display_ = nullptr;
        }
        if (reconnect) {
            scheduleRetry();
            publishChanges();
        }
    }

    void scheduleRetry() {
        if (!retry_) {
            retry_ = loop_->addTimeEvent(CLOCK_MONOTONIC, 0, 1000,
                [this](fcitx::EventSourceTime *source, uint64_t) {
                    source->setEnabled(false);
                    start();
                    return true;
                });
        }
        retry_->setNextInterval(retryDelay_);
        retry_->setOneShot();
        retryDelay_ = std::min<uint64_t>(retryDelay_ * 2, 5000000);
    }

    static void registryGlobal(void *data, wl_registry *registry,
                               uint32_t name, const char *interface,
                               uint32_t version) {
        auto *self = static_cast<Impl *>(data);
        if (std::strcmp(interface,
                        org_kde_plasma_window_management_interface.name) != 0) {
            return;
        }
        if (self->manager_ || version < 18) {
            return;
        }
        const uint32_t bindVersion = std::min(
            version, static_cast<uint32_t>(
                         org_kde_plasma_window_management_interface.version));
        self->manager_ = static_cast<org_kde_plasma_window_management *>(
            wl_registry_bind(registry, name,
                             &org_kde_plasma_window_management_interface,
                             bindVersion));
        if (self->manager_) {
            self->managerId_ = name;
            org_kde_plasma_window_management_add_listener(
                self->manager_, &managementListener(), self);
        }
    }

    static void registryGlobalRemove(void *data, wl_registry *, uint32_t name) {
        auto *self = static_cast<Impl *>(data);
        if (self->manager_ && name == self->managerId_) {
            self->clearManager();
        }
    }

    static void managerShowDesktopChanged(
        void *, org_kde_plasma_window_management *, uint32_t) {}
    static void managerWindow(void *, org_kde_plasma_window_management *,
                              uint32_t) {}
    static void managerStackingOrder(void *, org_kde_plasma_window_management *,
                                     wl_array *) {}
    static void managerStackingOrderUuidChanged(
        void *, org_kde_plasma_window_management *, const char *) {}
    static void managerStackingOrderChanged2(
        void *, org_kde_plasma_window_management *) {}

    static void managerWindowWithUuid(
        void *data, org_kde_plasma_window_management *manager, uint32_t,
        const char *uuid) {
        auto *self = static_cast<Impl *>(data);
        if (!manager || !uuid || !*uuid) {
            return;
        }
        if (self->windows_.find(uuid) != self->windows_.end()) {
            return;
        }
        auto window = std::make_unique<Window>();
        window->impl = self;
        window->uuid = uuid;
        window->proxy =
            org_kde_plasma_window_management_get_window_by_uuid(manager, uuid);
        if (!window->proxy) {
            return;
        }
        auto *raw = window.get();
        self->windows_.emplace(window->uuid, std::move(window));
        org_kde_plasma_window_add_listener(raw->proxy, &windowListener(), raw);
    }

    static const org_kde_plasma_window_management_listener &
    managementListener() {
        static const org_kde_plasma_window_management_listener listener = {
            .show_desktop_changed = managerShowDesktopChanged,
            .window = managerWindow,
            .stacking_order_changed = managerStackingOrder,
            .stacking_order_uuid_changed = managerStackingOrderUuidChanged,
            .window_with_uuid = managerWindowWithUuid,
            .stacking_order_changed_2 = managerStackingOrderChanged2,
        };
        return listener;
    }

    static void windowTitleChanged(void *, org_kde_plasma_window *,
                                   const char *) {}
    static void windowAppIdChanged(void *, org_kde_plasma_window *,
                                   const char *) {}
    static void windowVirtualDesktopChanged(void *, org_kde_plasma_window *,
                                            int32_t) {}
    static void windowThemedIconNameChanged(void *, org_kde_plasma_window *,
                                            const char *) {}
    static void windowParentWindow(void *, org_kde_plasma_window *,
                                   org_kde_plasma_window *) {}
    static void windowGeometry(void *, org_kde_plasma_window *, int32_t,
                               int32_t, uint32_t, uint32_t) {}
    static void windowIconChanged(void *, org_kde_plasma_window *) {}
    static void windowPidChanged(void *, org_kde_plasma_window *, uint32_t) {}
    static void windowVirtualDesktopEntered(void *, org_kde_plasma_window *,
                                            const char *) {}
    static void windowVirtualDesktopLeft(void *, org_kde_plasma_window *,
                                         const char *) {}
    static void windowApplicationMenu(void *, org_kde_plasma_window *,
                                      const char *, const char *) {}
    static void windowActivityEntered(void *, org_kde_plasma_window *,
                                      const char *) {}
    static void windowActivityLeft(void *, org_kde_plasma_window *,
                                   const char *) {}
    static void windowResourceNameChanged(void *, org_kde_plasma_window *,
                                          const char *) {}
    static void windowInitialState(void *, org_kde_plasma_window *) {}

    static void windowStateChanged(void *data, org_kde_plasma_window *,
                                   uint32_t flags) {
        auto *window = static_cast<Window *>(data);
        if (!window || !window->impl) {
            return;
        }
        auto *self = window->impl;
        const bool active =
            (flags & ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_ACTIVE) != 0;
        if (window->active == active) {
            return;
        }
        window->active = active;
        if (active) {
            self->active_ = window;
            self->notify();
        } else if (self->active_ == window && self->resolveActive()) {
            self->notify();
        }
    }

    static void windowClientGeometry(void *data, org_kde_plasma_window *,
                                     int32_t x, int32_t y, uint32_t width,
                                     uint32_t height) {
        auto *window = static_cast<Window *>(data);
        if (!window || !window->impl) {
            return;
        }
        auto *self = window->impl;
        const bool valid = width && height &&
            width <= std::numeric_limits<int>::max() && height <= std::numeric_limits<int>::max();
        if (!valid) {
            if (window->hasClientGeometry && self->active_ == window) {
                self->notify();
            }
            window->hasClientGeometry = false;
            window->clientGeometry = {};
            return;
        }
        self->retryDelay_ = 100000;
        const bool changed =
            !window->hasClientGeometry || window->clientGeometry.x != x ||
            window->clientGeometry.y != y ||
            window->clientGeometry.width != static_cast<int>(width) ||
            window->clientGeometry.height != static_cast<int>(height);
        window->hasClientGeometry = true;
        window->clientGeometry.valid = true;
        window->clientGeometry.x = x;
        window->clientGeometry.y = y;
        window->clientGeometry.width = static_cast<int>(width);
        window->clientGeometry.height = static_cast<int>(height);
        if (changed && self->active_ == window) {
            self->notify();
        }
    }

    static void windowUnmapped(void *data, org_kde_plasma_window *) {
        auto *window = static_cast<Window *>(data);
        if (!window || !window->impl) {
            return;
        }
        auto *self = window->impl;
        const std::string uuid = window->uuid;
        const bool wasActive = self->active_ == window;
        if (window->proxy) {
            org_kde_plasma_window_destroy(window->proxy);
            window->proxy = nullptr;
        }
        self->windows_.erase(uuid);
        if (wasActive) {
            self->active_ = nullptr;
            self->resolveActive();
            self->notify();
        }
    }

    static const org_kde_plasma_window_listener &windowListener() {
        static const org_kde_plasma_window_listener listener = {
            .title_changed = windowTitleChanged,
            .app_id_changed = windowAppIdChanged,
            .state_changed = windowStateChanged,
            .virtual_desktop_changed = windowVirtualDesktopChanged,
            .themed_icon_name_changed = windowThemedIconNameChanged,
            .unmapped = windowUnmapped,
            .initial_state = windowInitialState,
            .parent_window = windowParentWindow,
            .geometry = windowGeometry,
            .icon_changed = windowIconChanged,
            .pid_changed = windowPidChanged,
            .virtual_desktop_entered = windowVirtualDesktopEntered,
            .virtual_desktop_left = windowVirtualDesktopLeft,
            .application_menu = windowApplicationMenu,
            .activity_entered = windowActivityEntered,
            .activity_left = windowActivityLeft,
            .resource_name_changed = windowResourceNameChanged,
            .client_geometry = windowClientGeometry,
        };
        return listener;
    }

    bool flush() {
        fcitx::IOEventFlags events = fcitx::IOEventFlag::In;
        if (wl_display_flush(display_) < 0) {
            if (errno != EAGAIN) {
                return false;
            }
            events |= fcitx::IOEventFlag::Out;
        }
        if (events != io_->events()) {
            io_->setEvents(events);
        }
        return true;
    }

    bool handleIO(fcitx::IOEventFlags flags) {
        // This private display has one queue and a single reader. Dispatch only
        // when readable, then flush requests generated by the listeners.
        if (!display_ || flags.test(fcitx::IOEventFlag::Err) ||
            flags.test(fcitx::IOEventFlag::Hup) ||
            (flags.test(fcitx::IOEventFlag::In) && wl_display_dispatch(display_) < 0) ||
            !flush()) {
            disconnect(true);
            return false;
        }
        publishChanges();
        return true;
    }

    static wl_display *connectDisplay(const char *name) {
        if (!std::getenv("WAYLAND_SOCKET")) {
            return wl_display_connect(name);
        }
        // Leave the frontend's private descriptor and process environment alone.
        std::string path(name);
        if (path.front() != '/') {
            const char *dir = std::getenv("XDG_RUNTIME_DIR");
            if (!dir || !*dir) {
                return nullptr;
            }
            path = std::string(dir) + "/" + path;
        }
        sockaddr_un addr{};
        if (path.size() >= sizeof(addr.sun_path)) {
            return nullptr;
        }
        addr.sun_family = AF_UNIX;
        std::memcpy(addr.sun_path, path.c_str(), path.size() + 1);
        int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
        if (fd < 0) {
            return nullptr;
        }
        if (connect(fd, reinterpret_cast<sockaddr *>(&addr), sizeof(addr)) < 0) {
            close(fd);
            return nullptr;
        }
        return wl_display_connect_to_fd(fd);
    }

    bool start() {
        if (display_) {
            return true;
        }
        const char *name = std::getenv("WAYLAND_DISPLAY");
        if (!loop_ || !name || !*name) {
            return false;
        }
        if (retry_) {
            retry_->setEnabled(false);
        }
        io_.reset();
        display_ = connectDisplay(name);
        if (!display_ || !(registry_ = wl_display_get_registry(display_))) {
            disconnect(true);
            return false;
        }
        static const wl_registry_listener registryListener = {
            .global = registryGlobal,
            .global_remove = registryGlobalRemove,
        };
        wl_registry_add_listener(registry_, &registryListener, this);
        io_ = loop_->addIOEvent(wl_display_get_fd(display_), fcitx::IOEventFlag::In,
            [this](fcitx::EventSourceIO *, int, fcitx::IOEventFlags flags) {
                return handleIO(flags);
            });
        // Keep listening for globals even when none were initially advertised.
        if (!io_ || !flush()) {
            disconnect(true);
            return false;
        }
        return true;
    }
};

#else

struct WaylandWindowTracker::Impl {
    Impl(fcitx::EventLoop *, ChangeCallback) {}
    bool start() { return false; }
    WaylandWindowGeometry activeClientGeometry() const { return {}; }
};

#endif

WaylandWindowTracker::WaylandWindowTracker(fcitx::EventLoop *loop,
                                           ChangeCallback onChange)
    : impl_(std::make_unique<Impl>(loop, std::move(onChange))) {}

WaylandWindowTracker::~WaylandWindowTracker() {
#ifdef CYIME_UI_HAVE_WAYLAND
    if (impl_) {
        impl_->disconnect(false);
        impl_->io_.reset();
    }
#endif
}

bool WaylandWindowTracker::start() {
    return impl_ && impl_->start();
}

WaylandWindowGeometry WaylandWindowTracker::activeClientGeometry() const {
#ifdef CYIME_UI_HAVE_WAYLAND
    if (!impl_ || !impl_->active_ || !impl_->active_->hasClientGeometry) {
        return {};
    }
    return impl_->active_->clientGeometry;
#else
    return {};
#endif
}

} // namespace cyime_ui
