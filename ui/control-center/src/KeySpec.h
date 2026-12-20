#pragma once

#include <QObject>
#include <QString>
#include <QStringList>
#include <QVariantMap>

// Mirrors cyime_protocol::parse_key_spec / NamedKey::parse so the UI only accepts
// strings the daemon's keymap validator accepts.
class KeySpec : public QObject
{
    Q_OBJECT
public:
    explicit KeySpec(QObject *parent = nullptr);

    Q_INVOKABLE QString fromKeyEvent(int key, int modifiers, int nativeVirtualKey = 0, int nativeScanCode = 0) const;
    Q_INVOKABLE QVariantMap validate(const QString &spec) const;
    Q_INVOKABLE QString displayName(const QString &spec) const;
    Q_INVOKABLE QStringList voiceHoldCandidates() const;
    Q_INVOKABLE QStringList namedKeys() const;

    // "" when the spec is invalid, otherwise the canonical spelling.
    static QString canonical(const QString &spec, QString *error = nullptr);
};
