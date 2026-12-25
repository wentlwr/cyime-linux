// Single-loop compositor. A blocking roundtrip deadlocks this test (timeout
// in the runner), and queries cannot rely on unrelated Wayland traffic.
#include "wayland_window_tracker.h"
#include "server.h"
#include <fcitx-utils/event.h>
#include <fcitx-utils/eventloopinterface.h>
#include <cassert>
#include <cstring>
#include <iostream>
#include <vector>

namespace {
wl_resource *manager;
wl_resource *active;
std::vector<wl_resource *> background;
int queries = 0, bindings = 0;

void requestWindow(wl_client *client, wl_resource *, uint32_t id, const char *uuid) {
    static const struct org_kde_plasma_window_interface ops{
        .destroy = [](wl_client *, wl_resource *r) { wl_resource_destroy(r); },
    };
    auto *resource = wl_resource_create(client, &org_kde_plasma_window_interface, 20, id);
    wl_resource_set_implementation(resource, &ops, nullptr, nullptr);
    ++queries;
    if (std::strcmp(uuid, "active") == 0) {
        active = resource;
        org_kde_plasma_window_send_state_changed(resource, ORG_KDE_PLASMA_WINDOW_MANAGEMENT_STATE_ACTIVE);
        org_kde_plasma_window_send_client_geometry(resource, bindings * 10, 40, 800, 600);
    } else {
        background.push_back(resource);
    }
}

void bindManager(wl_client *client, void *, uint32_t version, uint32_t id) {
    static const struct org_kde_plasma_window_management_interface ops{
        .get_window_by_uuid = requestWindow,
    };
    ++bindings;
    manager = wl_resource_create(client, &org_kde_plasma_window_management_interface, version, id);
    wl_resource_set_implementation(manager, &ops, nullptr, nullptr);
    org_kde_plasma_window_management_send_window_with_uuid(manager, 1, "active");
}
}

int main() {
    auto *server = wl_display_create();
    assert(server && wl_display_add_socket(server, "cyime-check") == 0);
    auto publish = [&] {
        return wl_global_create(server, &org_kde_plasma_window_management_interface, 20, nullptr, bindManager);
    };
    auto *events = wl_display_get_event_loop(server);
    fcitx::EventLoop loop;
    auto io = loop.addIOEvent(wl_event_loop_get_fd(events), fcitx::IOEventFlag::In,
        [&](auto *, int, auto) {
            assert(wl_event_loop_dispatch(events, 0) == 0);
            wl_display_flush_clients(server);
            return true;
        });
    int changes = 0;
    auto tracker = std::make_unique<cyime_ui::WaylandWindowTracker>(&loop, [&] { ++changes; });
    auto start = fcitx::now(CLOCK_MONOTONIC);
    assert(tracker->start());
    assert(fcitx::now(CLOCK_MONOTONIC) - start < 50000);
    std::vector<std::unique_ptr<fcitx::EventSourceTime>> timers;
    auto at = [&](int ms, std::function<void()> fn) {
        timers.push_back(loop.addTimeEvent(CLOCK_MONOTONIC, start + ms * 1000ULL, 1000,
            [&,fn](auto *, uint64_t) { fn(); wl_display_flush_clients(server); return false; }));
    };
    wl_global *global = nullptr;
    at(80, [&] {
        assert(!tracker->activeClientGeometry().valid && changes == 0);
        global = publish();
    });
    at(200, [&] {
        assert(queries == 1 && changes == 1 && tracker->activeClientGeometry().x == 10);
        for (unsigned int i=0; i<20; ++i)
            org_kde_plasma_window_management_send_window_with_uuid(manager, i+2, std::to_string(i).c_str());
    });
    at(300, [&] {
        assert(background.size() == 20);
        for (auto *w : background) org_kde_plasma_window_send_unmapped(w);
    });
    at(400, [&] {
        assert(changes == 1);
        org_kde_plasma_window_send_client_geometry(active, 60, 40, 800, 600);
        org_kde_plasma_window_send_client_geometry(active, 70, 40, 800, 600);
    });
    at(500, [&] {
        assert(changes == 2 && tracker->activeClientGeometry().x == 70);
        wl_global_destroy(global);
    });
    at(600, [&] {
        assert(changes == 3 && !tracker->activeClientGeometry().valid);
        global = publish();
    });
    at(700, [&] {
        assert(bindings == 2 && tracker->activeClientGeometry().x == 20);
        wl_display_destroy_clients(server);
    });
    at(740, [&] { assert(!tracker->activeClientGeometry().valid); });
    at(1300, [&] {
        assert(bindings == 3 && tracker->activeClientGeometry().x == 30);
        assert(tracker->start());
        tracker.reset();
        loop.exit();
    });
    loop.exec();
    io.reset();
    wl_display_destroy_clients(server);
    wl_display_destroy(server);
    std::cout << "Wayland lifecycle OK, bindings=" << bindings << ", changes=" << changes << '\n';
}
