#ifndef CYIME_UI_POPUP_GEOMETRY_H_
#define CYIME_UI_POPUP_GEOMETRY_H_

#include <QPoint>
#include <QRect>
#include <QSize>

#include <algorithm>
#include <cmath>

namespace cyime_ui {

// Turns a Surface-relative cursor rectangle (the Wayland RelativeRect form,
// already scaled by ic->scaleFactor()) into a global logical cursor rect using
// the active window's client geometry reported by the compositor.
inline QRect relativeCursorToGlobal(const QRect &clientGeometry,
                                    const QRect &relativeCursor,
                                    double scaleFactor) {
    if (clientGeometry.width() <= 0 || clientGeometry.height() <= 0 ||
        (relativeCursor.width() <= 0 && relativeCursor.height() <= 0)) {
        return {};
    }
    double scale = scaleFactor;
    if (!(scale > 0.0) || !std::isfinite(scale)) {
        scale = 1.0;
    }
    const int x = clientGeometry.x() +
                  qRound(static_cast<double>(relativeCursor.x()) / scale);
    const int y = clientGeometry.y() +
                  qRound(static_cast<double>(relativeCursor.y()) / scale);
    const int w = std::max(
        1, qRound(static_cast<double>(relativeCursor.width()) / scale));
    const int h = std::max(
        1, qRound(static_cast<double>(relativeCursor.height()) / scale));
    return QRect(x, y, w, h);
}

// Reserve the larger uninterrupted vertical space next to the visible bar.
// Shrinking the secondary panel here keeps its controls and the bar accessible.
inline QRect panelArea(const QRect &screen, const QRect &bar, int gap) {
    const QRect occupied = screen.intersected(bar);
    if (occupied.isEmpty()) {
        return screen;
    }
    const int above = occupied.top() - screen.top();
    const int below = screen.bottom() - occupied.bottom();
    const int height = std::max(1, std::max(above, below) - gap);
    const int y = above >= below ? screen.top() : screen.bottom() - height + 1;
    return QRect(screen.left(), y, screen.width(), height);
}

// Places a popup next to an absolute cursor rect in the same logical
// coordinate space as the screen's available geometry. Without a usable
// cursor rect it falls back to bottom-center of the screen.
inline QPoint placePopup(const QRect &screenAvailable, const QRect &cursor,
                         const QSize &popup, bool hasCursor, int gap,
                         bool preferBelow) {
    const int w = std::max(popup.width(), 1);
    const int h = std::max(popup.height(), 1);
    const QRect geo = screenAvailable;
    auto clamp = [&](int x, int y) {
        const int minX = geo.left();
        const int maxX = std::max(geo.left(), geo.right() + 1 - w);
        const int minY = geo.top();
        const int maxY = std::max(geo.top(), geo.bottom() + 1 - h);
        return QPoint(std::clamp(x, minX, maxX), std::clamp(y, minY, maxY));
    };
    if (!hasCursor || geo.isEmpty()) {
        return clamp(geo.center().x() - w / 2, geo.bottom() + 1 - h - 24);
    }
    const int belowY = cursor.top() + cursor.height() + gap;
    const int aboveY = cursor.top() - h - gap;
    const bool belowFits = belowY + h <= geo.bottom() + 1;
    const bool aboveFits = aboveY >= geo.top();
    int y;
    if (preferBelow) {
        y = belowFits ? belowY : (aboveFits ? aboveY : belowY);
    } else {
        y = aboveFits ? aboveY : (belowFits ? belowY : aboveY);
    }
    return clamp(cursor.left(), y);
}

} // namespace cyime_ui

#endif // CYIME_UI_POPUP_GEOMETRY_H_
