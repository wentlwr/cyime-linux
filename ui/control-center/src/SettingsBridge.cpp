#include "SettingsBridge.h"

#include "DaemonClient.h"

#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonValue>
#include <QStringList>

#include <functional>

namespace {

void flattenInto(const QString &prefix, const QJsonValue &value, QVariantMap &out)
{
    if (value.isObject()) {
        const QJsonObject obj = value.toObject();
        for (auto it = obj.begin(); it != obj.end(); ++it) {
            const QString key = prefix.isEmpty() ? it.key() : prefix + QLatin1Char('.') + it.key();
            flattenInto(key, it.value(), out);
        }
        if (obj.isEmpty() && !prefix.isEmpty()) {
            out.insert(prefix, QVariantMap());
        }
        return;
    }
    out.insert(prefix, value.toVariant());
}

void diffInto(const QString &prefix, const QJsonValue &before, const QJsonValue &after, QJsonObject &out)
{
    if (prefix == QLatin1String("version") || prefix == QLatin1String("legacy")) {
        return;
    }
    // Both maps are editable leaves. Patch them as objects so reset can remove
    // overrides, including punctuation keys that contain a literal dot.
    if (before.isObject() && after.isObject() && prefix != QLatin1String("keys.set") &&
        prefix != QLatin1String("punctuation.full_width_map")) {
        const QJsonObject b = before.toObject();
        const QJsonObject a = after.toObject();
        for (auto it = a.begin(); it != a.end(); ++it) {
            const QString key = prefix.isEmpty() ? it.key() : prefix + QLatin1Char('.') + it.key();
            diffInto(key, b.value(it.key()), it.value(), out);
        }
        for (auto it = b.begin(); it != b.end(); ++it) {
            if (!a.contains(it.key())) {
                const QString key = prefix.isEmpty() ? it.key() : prefix + QLatin1Char('.') + it.key();
                out.insert(key, QJsonValue());
            }
        }
        return;
    }
    if (before != after) {
        out.insert(prefix, after);
    }
}

} // namespace

SettingsBridge::SettingsBridge(DaemonClient *daemon, QObject *parent)
    : QObject(parent)
    , m_daemon(daemon)
{
    if (m_daemon && m_daemon->cliAvailable()) {
        const auto result = m_daemon->callCliJson({QStringLiteral("config"), QStringLiteral("defaults")}, 5000);
        if (result.value(QStringLiteral("ok")).toBool()) {
            m_defaults = result.value(QStringLiteral("data")).toObject();
        }
    }
    setLoadedConfig(m_defaults, QStringLiteral("defaults"));
}

QString SettingsBridge::sourceLabel() const
{
    if (m_source == QLatin1String("daemon")) {
        return QStringLiteral("来源：守护进程");
    }
    if (m_source == QLatin1String("cli")) {
        return QStringLiteral("来源：cyime CLI");
    }
    return QStringLiteral("来源：内置默认值（离线）");
}

QVariant SettingsBridge::get(const QString &path) const
{
    QJsonValue cur = m_config;
    const QStringList parts = path.split(QLatin1Char('.'), Qt::SkipEmptyParts);
    for (const QString &part : parts) {
        if (!cur.isObject()) {
            return QVariant();
        }
        cur = cur.toObject().value(part);
    }
    return parts.isEmpty() ? QVariant() : cur.toVariant();
}

void SettingsBridge::set(const QString &path, const QVariant &value)
{
    const QStringList parts = path.split(QLatin1Char('.'), Qt::SkipEmptyParts);
    if (parts.isEmpty()) {
        return;
    }
    const QJsonValue newValue = QJsonValue::fromVariant(value);
    std::function<void(QJsonObject &, int)> assign = [&](QJsonObject &obj, int idx) {
        if (idx == parts.size() - 1) {
            obj.insert(parts.at(idx), newValue);
            return;
        }
        QJsonObject child = obj.value(parts.at(idx)).toObject();
        assign(child, idx + 1);
        obj.insert(parts.at(idx), child);
    };
    assign(m_config, 0);
    m_dirty = true;
    recomputeFields();
    emit configChanged();
    emit dirtyChanged();
}

void SettingsBridge::recomputeFields()
{
    QVariantMap out;
    flattenInto(QString(), m_config, out);
    m_fields = out;
}

void SettingsBridge::setLoadedConfig(const QJsonObject &loaded, const QString &source)
{
    m_config = loaded;
    m_base = loaded;
    m_source = source;
    m_dirty = false;
    m_lastError.clear();
    recomputeFields();
    emit configChanged();
    emit dirtyChanged();
    emit statusChanged();
    emit draftReloaded();
}

void SettingsBridge::adoptAppliedConfig(const QJsonObject &payload)
{
    if (payload.value(QStringLiteral("type")).toString() == QLatin1String("config")) {
        m_config = payload;
        m_config.remove(QStringLiteral("type"));
    }
    m_base = m_config;
    m_source = QStringLiteral("daemon");
    m_dirty = false;
    m_lastError.clear();
    recomputeFields();
    emit configChanged();
    emit dirtyChanged();
    emit statusChanged();
    emit draftReloaded();
}

QVariantMap SettingsBridge::refresh()
{
    QJsonObject resp = m_daemon->request(QJsonObject{{QStringLiteral("type"), QStringLiteral("get_config")}}, 4000);
    if (resp.value(QStringLiteral("ok")).toBool()) {
        const QJsonObject payload = resp.value(QStringLiteral("payload")).toObject();
        QJsonObject cfg = payload;
        cfg.remove(QStringLiteral("type"));
        setLoadedConfig(cfg, QStringLiteral("daemon"));
        return QVariantMap{{QStringLiteral("ok"), true}, {QStringLiteral("source"), m_source},
                           {QStringLiteral("message"), QStringLiteral("已从守护进程读取配置")}};
    }
    if (!resp.value(QStringLiteral("transport")).toBool()) {
        m_lastError = resp.value(QStringLiteral("message")).toString(QStringLiteral("读取配置失败"));
        emit statusChanged();
        return QVariantMap{{QStringLiteral("ok"), false}, {QStringLiteral("code"), resp.value(QStringLiteral("code"))},
                           {QStringLiteral("message"), m_lastError}};
    }
    if (m_daemon->cliAvailable()) {
        QJsonObject cli = m_daemon->callCliJson({QStringLiteral("config"), QStringLiteral("get")}, 10000);
        if (cli.value(QStringLiteral("ok")).toBool() && cli.value(QStringLiteral("data")).isObject()) {
            setLoadedConfig(cli.value(QStringLiteral("data")).toObject(), QStringLiteral("cli"));
            return QVariantMap{{QStringLiteral("ok"), true}, {QStringLiteral("source"), m_source},
                               {QStringLiteral("message"), QStringLiteral("已通过 cyime CLI 读取配置")}};
        }
        m_lastError = cli.value(QStringLiteral("message")).toString(QStringLiteral("cyime config get 失败"));
    } else {
        m_lastError = QStringLiteral("守护进程未连接，且未找到 cyime CLI");
    }
    emit statusChanged();
    return QVariantMap{{QStringLiteral("ok"), false}, {QStringLiteral("code"), QStringLiteral("offline")},
                       {QStringLiteral("message"), m_lastError}};
}

QVariantMap SettingsBridge::discard()
{
    m_config = m_base;
    m_dirty = false;
    recomputeFields();
    emit configChanged();
    emit dirtyChanged();
    emit draftReloaded();
    return QVariantMap{{QStringLiteral("ok"), true}, {QStringLiteral("message"), QStringLiteral("已放弃未应用的更改")}};
}

QVariantMap SettingsBridge::apply()
{
    if (!m_dirty) {
        return QVariantMap{{QStringLiteral("ok"), true}, {QStringLiteral("message"), QStringLiteral("没有需要应用的更改")}};
    }

    if (m_daemon->ensureConnected()) {
        QJsonObject resp = m_daemon->request(
            QJsonObject{{QStringLiteral("type"), QStringLiteral("set_config")},
                        {QStringLiteral("config"), m_config}},
            10000);
        if (!resp.value(QStringLiteral("ok")).toBool() && !resp.value(QStringLiteral("transport")).toBool()) {
            m_lastError = resp.value(QStringLiteral("message")).toString(QStringLiteral("保存配置失败"));
            emit statusChanged();
            return QVariantMap{{QStringLiteral("ok"), false}, {QStringLiteral("code"), resp.value(QStringLiteral("code"))},
                               {QStringLiteral("message"), m_lastError}};
        }
        if (resp.value(QStringLiteral("ok")).toBool()) {
            const QJsonObject payload = resp.value(QStringLiteral("payload")).toObject();
            if (payload.value(QStringLiteral("type")).toString() == QLatin1String("ack")
                && payload.contains(QStringLiteral("accepted"))
                && !payload.value(QStringLiteral("accepted")).toBool(true)) {
                m_lastError = payload.value(QStringLiteral("message")).toString(QStringLiteral("守护进程未接受配置"));
                emit statusChanged();
                return QVariantMap{{QStringLiteral("ok"), false},
                                   {QStringLiteral("code"), QStringLiteral("config_rejected")},
                                   {QStringLiteral("message"), m_lastError}};
            }
            adoptAppliedConfig(payload);
            return QVariantMap{{QStringLiteral("ok"), true},
                               {QStringLiteral("message"), QStringLiteral("配置已应用到守护进程")}};
        }
    }

    const QJsonObject diff = [&]() {
        QJsonObject d;
        diffInto(QString(), m_base, m_config, d);
        return d;
    }();
    if (diff.isEmpty()) {
        m_dirty = false;
        emit dirtyChanged();
        return QVariantMap{{QStringLiteral("ok"), true}, {QStringLiteral("message"), QStringLiteral("没有需要应用的更改")}};
    }
    if (!m_daemon->cliAvailable()) {
        m_lastError = QStringLiteral("守护进程未连接，且未找到 cyime CLI；请安装 cyime 或设置 CYIME_BIN 后重试");
        emit statusChanged();
        return QVariantMap{{QStringLiteral("ok"), false}, {QStringLiteral("transport"), true}, {QStringLiteral("message"), m_lastError}};
    }
    const auto changes = QString::fromUtf8(QJsonDocument(diff).toJson(QJsonDocument::Compact));
    const auto reply = m_daemon->callCliJson(
        {QStringLiteral("config"), QStringLiteral("patch"), changes}, 10000);
    if (!reply.value(QStringLiteral("ok")).toBool() || !reply.value(QStringLiteral("data")).isObject()) {
        m_lastError = reply.value(QStringLiteral("message")).toString(QStringLiteral("配置写入失败"));
        emit statusChanged();
        return QVariantMap{{QStringLiteral("ok"), false}, {QStringLiteral("message"), m_lastError}};
    }
    m_config = reply.value(QStringLiteral("data")).toObject();
    m_base = m_config;
    m_dirty = false;
    m_source = QStringLiteral("cli");
    m_lastError.clear();
    recomputeFields();
    emit configChanged();
    emit dirtyChanged();
    emit statusChanged();
    return QVariantMap{{QStringLiteral("ok"), true},
                       {QStringLiteral("message"), QStringLiteral("守护进程未连接：已通过 cyime CLI 写入 %1 项配置").arg(diff.size())}};
}

bool SettingsBridge::resetDefault()
{
    if (m_defaults.isEmpty()) {
        m_lastError = QStringLiteral("无法从 cyime config defaults 读取默认配置，请检查 CLI 版本");
        emit statusChanged();
        return false;
    }
    m_config = m_defaults;
    if (m_base.contains(QStringLiteral("legacy"))) {
        m_config.insert(QStringLiteral("legacy"), m_base.value(QStringLiteral("legacy")));
    }
    m_dirty = true;
    recomputeFields();
    emit configChanged();
    emit dirtyChanged();
    emit draftReloaded();
    return true;
}

QVariantMap SettingsBridge::setSchema(const QString &id)
{
    const QString schema = id.trimmed();
    if (schema.isEmpty()) {
        return QVariantMap{{QStringLiteral("ok"), false}, {QStringLiteral("message"), QStringLiteral("输入方案 ID 不能为空")}};
    }
    if (m_daemon->ensureConnected()) {
        const QJsonObject resp = m_daemon->request(
            QJsonObject{{QStringLiteral("type"), QStringLiteral("set_schema")}, {QStringLiteral("schema"), schema}}, 5000);
        if (resp.value(QStringLiteral("ok")).toBool()) {
            QJsonObject payload = resp.value(QStringLiteral("payload")).toObject();
            QString warning;
            if (payload.value(QStringLiteral("type")).toString() == QLatin1String("ack")
                && payload.contains(QStringLiteral("accepted"))
                && !payload.value(QStringLiteral("accepted")).toBool(true)) {
                warning = payload.value(QStringLiteral("message")).toString(QStringLiteral("守护进程未接受该输入方案"));
            }
            if (warning.isEmpty()) {
                m_config.insert(QStringLiteral("schema"), schema);
                m_base.insert(QStringLiteral("schema"), schema);
                recomputeFields();
                emit configChanged();
                return QVariantMap{{QStringLiteral("ok"), true}, {QStringLiteral("message"), QStringLiteral("已切换输入方案：%1").arg(schema)}};
            }
            m_config.insert(QStringLiteral("schema"), schema);
            m_dirty = true;
            recomputeFields();
            emit configChanged();
            emit dirtyChanged();
            return QVariantMap{{QStringLiteral("ok"), false}, {QStringLiteral("message"), warning}};
        }
        if (!resp.value(QStringLiteral("transport")).toBool()) {
            return QVariantMap{{QStringLiteral("ok"), false}, {QStringLiteral("message"), resp.value(QStringLiteral("message")).toString(QStringLiteral("切换输入方案失败"))}};
        }
    }
    m_config.insert(QStringLiteral("schema"), schema);
    m_dirty = true;
    recomputeFields();
    emit configChanged();
    emit dirtyChanged();
    return QVariantMap{{QStringLiteral("ok"), false},
                       {QStringLiteral("transport"), true},
                       {QStringLiteral("message"), QStringLiteral("守护进程未连接：输入方案 %1 已写入配置草稿，连接守护进程后点击“应用”保存").arg(schema)}};
}

QVariantMap SettingsBridge::listSchemas()
{
    auto normalize = [](const QJsonObject &payload) -> QVariantMap {
        QJsonObject body = payload;
        body.remove(QStringLiteral("type"));
        QVariantMap out{{QStringLiteral("ok"), true}, {QStringLiteral("active"), body.value(QStringLiteral("active")).toString()},
                        {QStringLiteral("schemas"), body.value(QStringLiteral("schemas")).toArray().toVariantList()}};
        return out;
    };
    const QJsonObject resp = m_daemon->request(QJsonObject{{QStringLiteral("type"), QStringLiteral("list_schemas")}}, 5000);
    if (resp.value(QStringLiteral("ok")).toBool()) {
        return normalize(resp.value(QStringLiteral("payload")).toObject());
    }
    if (!resp.value(QStringLiteral("transport")).toBool()) {
        return QVariantMap{{QStringLiteral("ok"), false}, {QStringLiteral("message"), resp.value(QStringLiteral("message")).toString(QStringLiteral("读取输入方案失败"))}};
    }
    if (m_daemon->cliAvailable()) {
        const QJsonObject cli = m_daemon->callCliJson({QStringLiteral("schema"), QStringLiteral("list")}, 8000);
        if (cli.value(QStringLiteral("ok")).toBool() && cli.value(QStringLiteral("data")).isObject()) {
            return normalize(cli.value(QStringLiteral("data")).toObject());
        }
        return QVariantMap{{QStringLiteral("ok"), false}, {QStringLiteral("message"), cli.value(QStringLiteral("message")).toString(QStringLiteral("cyime schema list 失败"))}};
    }
    return QVariantMap{{QStringLiteral("ok"), false}, {QStringLiteral("message"), QStringLiteral("守护进程未连接，且未找到 cyime CLI")}};
}
