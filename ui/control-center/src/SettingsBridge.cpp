#include "SettingsBridge.h"

#include "DaemonClient.h"

#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonValue>
#include <QStringList>

#include <functional>

namespace {

QJsonArray strings(std::initializer_list<const char *> values)
{
    QJsonArray arr;
    for (const char *v : values) {
        arr.append(QString::fromLatin1(v));
    }
    return arr;
}
QJsonObject defaultsObject()
{
    QJsonObject km;
    km.insert(QStringLiteral("voice_trigger"), QJsonValue());
    km.insert(QStringLiteral("voice_trigger_mode"), QStringLiteral("hold"));
    km.insert(QStringLiteral("previous_page"), strings({"minus", "Up", "Page_Up"}));
    km.insert(QStringLiteral("next_page"), strings({"equal", "plus", "Down", "Page_Down"}));
    km.insert(QStringLiteral("select_candidate"), strings({"1", "2", "3", "4", "5", "6"}));
    km.insert(QStringLiteral("forget_candidate"), strings({"shift+Delete"}));
    km.insert(QStringLiteral("toggle_sentence_editor"), strings({"ctrl+Return"}));
    km.insert(QStringLiteral("passthrough"), QJsonArray());

    QJsonObject fullMap;
    fullMap.insert(QStringLiteral(","), QStringLiteral("，"));
    fullMap.insert(QStringLiteral("."), QStringLiteral("。"));
    fullMap.insert(QStringLiteral("?"), QStringLiteral("？"));
    fullMap.insert(QStringLiteral("!"), QStringLiteral("！"));
    fullMap.insert(QStringLiteral(":"), QStringLiteral("："));
    fullMap.insert(QStringLiteral(";"), QStringLiteral("；"));
    fullMap.insert(QStringLiteral("'"), QStringLiteral("'"));
    fullMap.insert(QStringLiteral("\""), QStringLiteral("\""));
    fullMap.insert(QStringLiteral("("), QStringLiteral("（"));
    fullMap.insert(QStringLiteral(")"), QStringLiteral("）"));
    fullMap.insert(QStringLiteral("["), QStringLiteral("【"));
    fullMap.insert(QStringLiteral("]"), QStringLiteral("】"));
    fullMap.insert(QStringLiteral("<"), QStringLiteral("《"));
    fullMap.insert(QStringLiteral(">"), QStringLiteral("》"));
    fullMap.insert(QStringLiteral("\\"), QStringLiteral("、"));
    QJsonObject punctuation;
    punctuation.insert(QStringLiteral("mode"), QStringLiteral("follow_mode"));
    punctuation.insert(QStringLiteral("full_width_map"), fullMap);
    punctuation.insert(QStringLiteral("disabled_schemas"), strings({"luna_pinyin", "wubi86"}));

    QJsonObject candidate;
    candidate.insert(QStringLiteral("page_size"), 6);
    candidate.insert(QStringLiteral("show_comment"), true);
    candidate.insert(QStringLiteral("show_source_badge"), true);
    candidate.insert(QStringLiteral("digits_select"), true);
    candidate.insert(QStringLiteral("max_visible_rows"), 6);

    QJsonObject appearance;
    appearance.insert(QStringLiteral("theme"), QStringLiteral("aurora"));
    appearance.insert(QStringLiteral("dark_mode"), false);
    appearance.insert(QStringLiteral("font_family"), QStringLiteral("Noto Sans CJK SC"));
    appearance.insert(QStringLiteral("font_size"), 18.0);
    appearance.insert(QStringLiteral("candidate_font_size"), 20.0);
    appearance.insert(QStringLiteral("layout"), QStringLiteral("horizontal"));
    appearance.insert(QStringLiteral("opacity"), 0.97);
    appearance.insert(QStringLiteral("corner_radius"), 12);
    appearance.insert(QStringLiteral("show_vertical_candidates"), false);

    QJsonObject engine;
    engine.insert(QStringLiteral("rime_user_dir"), QStringLiteral("~/.local/share/cyime/rime"));
    engine.insert(QStringLiteral("rime_shared_dir"), QStringLiteral("/usr/share/rime-data"));
    engine.insert(QStringLiteral("rime_log_dir"), QStringLiteral("~/.local/state/cyime/rime"));
    engine.insert(QStringLiteral("max_throughput_cps"), 0);
    engine.insert(QStringLiteral("max_candidates"), 100);
    engine.insert(QStringLiteral("max_sentence_length"), 32);
    engine.insert(QStringLiteral("sentence_rescore"), true);
    engine.insert(QStringLiteral("user_dict_predict"), true);
    engine.insert(QStringLiteral("learn_punctuation"), false);
    engine.insert(QStringLiteral("locale"), QStringLiteral("zh-CN"));

    QJsonObject speech;
    speech.insert(QStringLiteral("enabled"), true);
    speech.insert(QStringLiteral("model_dir"), QString());
    speech.insert(QStringLiteral("language"), QStringLiteral("zh"));
    speech.insert(QStringLiteral("sample_rate"), 16000);
    speech.insert(QStringLiteral("channels"), 1);
    speech.insert(QStringLiteral("max_seconds"), 60);
    speech.insert(QStringLiteral("vad"), true);
    speech.insert(QStringLiteral("punctuation"), true);
    speech.insert(QStringLiteral("partial_results"), true);
    speech.insert(QStringLiteral("trigger"), QStringLiteral("hold_to_talk"));
    speech.insert(QStringLiteral("engine"), QStringLiteral("sherpa-onnx-sensevoice"));

    QJsonObject assistant;
    assistant.insert(QStringLiteral("enabled"), false);
    assistant.insert(QStringLiteral("provider"), QStringLiteral("openai-compatible"));
    assistant.insert(QStringLiteral("base_url"), QStringLiteral("http://127.0.0.1:8080/v1"));
    assistant.insert(QStringLiteral("model"), QStringLiteral("local"));
    assistant.insert(QStringLiteral("api_key_env"), QStringLiteral("CYIME_ASSISTANT_API_KEY"));
    assistant.insert(QStringLiteral("timeout_ms"), 30000);
    assistant.insert(QStringLiteral("max_tokens"), 512);
    assistant.insert(QStringLiteral("temperature_milli"), 700);
    assistant.insert(QStringLiteral("reply_language"), QStringLiteral("zh-CN"));
    assistant.insert(QStringLiteral("rewrite_styles"), strings({"polish", "formal", "casual", "concise", "expand"}));
    assistant.insert(QStringLiteral("translate_targets"), strings({"en", "zh-Hans", "ja"}));
    assistant.insert(QStringLiteral("stream"), true);

    QJsonObject backup;
    backup.insert(QStringLiteral("dir"), QStringLiteral("~/.local/share/cyime/backups"));
    backup.insert(QStringLiteral("include_models"), false);
    backup.insert(QStringLiteral("include_rime_user"), true);
    backup.insert(QStringLiteral("include_settings"), true);
    backup.insert(QStringLiteral("include_speech_config"), true);

    QJsonObject keys;
    keys.insert(QStringLiteral("set"), QJsonObject());
    keys.insert(QStringLiteral("clear"), QJsonArray());

    QJsonObject cfg;
    cfg.insert(QStringLiteral("version"), 3);
    cfg.insert(QStringLiteral("schema"), QStringLiteral("rime_ice"));
    cfg.insert(QStringLiteral("ascii_mode"), false);
    cfg.insert(QStringLiteral("full_width"), false);
    cfg.insert(QStringLiteral("simplified_chinese"), false);
    cfg.insert(QStringLiteral("emoji_enabled"), false);
    cfg.insert(QStringLiteral("page_size"), 6);
    cfg.insert(QStringLiteral("inline_preedit"), false);
    cfg.insert(QStringLiteral("show_code_in_bar"), false);
    cfg.insert(QStringLiteral("keymap"), km);
    cfg.insert(QStringLiteral("punctuation"), punctuation);
    cfg.insert(QStringLiteral("candidate"), candidate);
    cfg.insert(QStringLiteral("appearance"), appearance);
    cfg.insert(QStringLiteral("engine"), engine);
    cfg.insert(QStringLiteral("speech"), speech);
    cfg.insert(QStringLiteral("assistant"), assistant);
    cfg.insert(QStringLiteral("backup"), backup);
    cfg.insert(QStringLiteral("keys"), keys);
    cfg.insert(QStringLiteral("legacy"), QJsonObject());
    return cfg;
}

void mergeInto(QJsonObject &base, const QJsonObject &overlay)
{
    for (auto it = overlay.begin(); it != overlay.end(); ++it) {
        if (it.value().isObject() && base.value(it.key()).isObject()) {
            QJsonObject child = base.value(it.key()).toObject();
            mergeInto(child, it.value().toObject());
            base.insert(it.key(), child);
        } else {
            base.insert(it.key(), it.value());
        }
    }
}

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
    if (before.isObject() && after.isObject()) {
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

QString cliValueText(const QJsonValue &value)
{
    QJsonArray wrapper;
    wrapper.append(value);
    QByteArray bytes = QJsonDocument(wrapper).toJson(QJsonDocument::Compact);
    if (bytes.startsWith('[') && bytes.endsWith(']')) {
        bytes = bytes.mid(1, bytes.size() - 2).trimmed();
    }
    return QString::fromUtf8(bytes);
}

} // namespace

QJsonObject cyimeDefaultConfig()
{
    return defaultsObject();
}

SettingsBridge::SettingsBridge(DaemonClient *daemon, QObject *parent)
    : QObject(parent)
    , m_daemon(daemon)
{
    setLoadedConfig(QJsonObject(), QStringLiteral("defaults"));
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
    QJsonObject merged = cyimeDefaultConfig();
    mergeInto(merged, loaded);
    m_config = merged;
    m_base = merged;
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
    QJsonObject merged = m_config;
    if (payload.value(QStringLiteral("type")).toString() == QLatin1String("config")) {
        QJsonObject returned = payload;
        returned.remove(QStringLiteral("type"));
        QJsonObject full = cyimeDefaultConfig();
        mergeInto(full, merged);
        mergeInto(full, returned);
        merged = full;
    }
    m_config = merged;
    m_base = merged;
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
        m_lastError = QStringLiteral("守护进程未连接，且未找到 cyime CLI；当前显示内置默认配置");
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
    QStringList appliedKeys;
    QString failedKey;
    for (auto it = diff.begin(); it != diff.end(); ++it) {
        const QJsonObject cli = m_daemon->callCliJson(
            {QStringLiteral("config"), QStringLiteral("set"), it.key(), cliValueText(it.value())}, 10000);
        if (!cli.value(QStringLiteral("ok")).toBool()) {
            failedKey = it.key();
            m_lastError = cli.value(QStringLiteral("message")).toString(QStringLiteral("配置写入失败"));
            break;
        }
        appliedKeys.append(it.key());
    }
    if (!failedKey.isEmpty()) {
        const auto backwardValue = [this](const QString &path) {
            QJsonValue cur = m_base;
            const QStringList parts = path.split(QLatin1Char('.'), Qt::SkipEmptyParts);
            for (const QString &part : parts) {
                if (!cur.isObject()) {
                    return QJsonValue(QJsonValue::Undefined);
                }
                cur = cur.toObject().value(part);
            }
            return parts.isEmpty() ? QJsonValue(QJsonValue::Undefined) : cur;
        };
        QStringList rollbackFailures;
        for (auto i = appliedKeys.size(); i-- > 0;) {
            const QJsonValue original = backwardValue(appliedKeys.at(i));
            if (original.isUndefined()) {
                // CLI has no `config unset`; a newly created key cannot be restored here.
                rollbackFailures.append(appliedKeys.at(i));
                continue;
            }
            const QJsonObject rollback = m_daemon->callCliJson(
                {QStringLiteral("config"), QStringLiteral("set"), appliedKeys.at(i), cliValueText(original)}, 10000);
            if (!rollback.value(QStringLiteral("ok")).toBool()) {
                rollbackFailures.append(appliedKeys.at(i));
            }
        }
        QString message = QStringLiteral("写入 %1 失败：%2").arg(failedKey, m_lastError);
        if (!appliedKeys.isEmpty()) {
            message += rollbackFailures.isEmpty()
                           ? QStringLiteral("；已回滚此前写入的 %1 项配置").arg(appliedKeys.size())
                           : QStringLiteral("；回滚失败的项：%1").arg(rollbackFailures.join(QStringLiteral(", ")));
        }
        emit statusChanged();
        return QVariantMap{{QStringLiteral("ok"), false}, {QStringLiteral("applied"), false},
                           {QStringLiteral("rolledBack"), rollbackFailures.isEmpty()},
                           {QStringLiteral("message"), message}};
    }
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

void SettingsBridge::resetDefault()
{
    m_config = cyimeDefaultConfig();
    m_dirty = true;
    recomputeFields();
    emit configChanged();
    emit dirtyChanged();
    emit draftReloaded();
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
