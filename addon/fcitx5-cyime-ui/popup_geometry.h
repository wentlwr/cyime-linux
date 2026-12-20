#ifndef CYIME_UI_POPUP_GEOMETRY_H_
#define CYIME_UI_POPUP_GEOMETRY_H_

#include <QPoint>
#include <QRect>
#include <QSize>

#include <algorithm>

namespace cyime_ui {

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
