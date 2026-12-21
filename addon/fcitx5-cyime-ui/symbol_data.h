#ifndef CYIME_UI_SYMBOL_DATA_H_
#define CYIME_UI_SYMBOL_DATA_H_

#include <QVariantList>

#include <QString>

namespace cyime_ui {

struct SymbolPanelData {
    QVariantList groups;
    bool emojiEnabled = true;
    bool loaded = false;
};

// Parses symbols.tsv text into grouped sections used by SymbolPanel.qml.
QVariantList buildSymbolGroups(const QString &tsv, bool emojiEnabled);

// Loads the embedded resource and reads the saved top-level emoji_enabled flag.
SymbolPanelData loadSymbolPanelData();

} // namespace cyime_ui

#endif // CYIME_UI_SYMBOL_DATA_H_
