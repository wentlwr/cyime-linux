#include <QFileInfo>
#include "popup_geometry.h"
#include <QGuiApplication>
#include <QQuickView>
#include <QQuickItem>
#include <QUrl>
#include <cassert>
#include <iostream>

void load(QQuickView &view, const QString &name) {
    view.setResizeMode(QQuickView::SizeViewToRootObject);
    view.setSource(QUrl::fromLocalFile(QFileInfo("ui/qml/" + name + ".qml").absoluteFilePath()));
    assert(view.status() == QQuickView::Ready);
    view.show();
}

QSize constrain(QQuickView &view, const QRect &space, const char *control) {
    auto *root = view.rootObject();
    root->setProperty("availableWidth", space.width());
    root->setProperty("availableHeight", space.height());
    for (int i = 0; i < 4; ++i) QCoreApplication::processEvents();
    auto *button = root->findChild<QQuickItem *>(control);
    assert(button && button->isVisible());
    const auto rect = button->mapRectToItem(root, button->boundingRect());
    const auto size = root->size().toSize();
    std::cerr << control << " " << size.width() << "x" << size.height() << std::endl;
    assert(size.width() <= space.width() && size.height() <= space.height());
    assert(root->boundingRect().contains(rect));
    return size;
}

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQuickView bar, extended, symbol;
    load(bar, "CandidateBar");
    load(symbol, "SymbolPanel");
    load(extended, "ExtendedPanel");
    auto *root = bar.rootObject();
    root->setProperty("preedit", QString("www.") + QString(186, 'a'));
    root->setProperty("preeditCursor", 190);
    root->setProperty("hasNext", true);
    QVariantList items;
    for(int i = 0; i < 6; ++i)
        items.append(QVariantMap{{"index", i}, {"text", "中国"}, {"comment","zhong guo"}});
    root->setProperty("candidates", items);
    extended.rootObject()->setProperty("allCandidates", items);
    for (QRect screen : {QRect(0,0,640,480), QRect(-1920,0,1920,1080)}) {
        auto size = constrain(bar,screen,"symbolButton");
        constrain(bar,screen,"expandButton");
        for(int y : {0,screen.height()/2,screen.bottom()-16,-1}) {
            QRect cursor(screen.right()-4,y,2,16);
            const QRect occupied(cyime_ui::placePopup(screen,cursor,size,y>=0,4,true), size);
            assert(screen.contains(occupied));
            const auto area = cyime_ui::panelArea(screen,occupied,8);
            for(auto *view : {&symbol,&extended}) {
                auto panel = constrain(*view,area,view==&symbol?"symbolCloseButton":"extendedCloseButton");
                QRect positioned(cyime_ui::placePopup(area,cursor,panel,y>=0,8,false),panel);
                assert(screen.contains(positioned) && !positioned.intersects(occupied));
            }
        }
    }
    std::cout << "Qt Quick popup placement OK\n";
}
