#pragma once

#include <QDir>
#include <QString>
#include <QStringList>
#include <QVariantMap>

// Mirrors crates/cyime-protocol/src/paths.rs (XdgPaths::from_env and friends).
struct CyimePaths {
    QString home;
    QString configDir;
    QString configFile;
    QString themesDir;
    QString dataDir;
    QString modelsDir;
    QString speechTuningDir;
    QString backupsDir;
    QString stateDir;
    QString logDir;
    QString diagnosticsDir;
    QString cacheDir;
    QString runtimeDir;
    QString controlSocket;
    QString lockFile;
    QString pidFile;
    QString systemData;
    QString systemThemesDir;
    QString systemModelsDir;
    QString systemRimeDir;
    QString systemSchemasFile;
    QString systemManifestFile;
};

inline QString cyimeEnvPath(const char *name)
{
    const QString raw = qEnvironmentVariable(name).trimmed();
    if (raw.isEmpty()) {
        return QString();
    }
    if (raw == QLatin1String("~")) {
        return QDir::homePath();
    }
    if (raw.startsWith(QLatin1String("~/"))) {
        return QDir::cleanPath(QDir::homePath() + raw.mid(1));
    }
    return QDir::cleanPath(raw);
}

inline CyimePaths cyimeResolvePaths()
{
    CyimePaths p;
    p.home = QDir::homePath();
    QString configHome;
    QString dataHome;
    QString stateHome;
    QString cacheHome;
    QString runtimeBase;
    const QString cyimeHome = cyimeEnvPath("CYIME_HOME");
    if (!cyimeHome.isEmpty()) {
        configHome = cyimeHome + "/config";
        dataHome = cyimeHome + "/data";
        stateHome = cyimeHome + "/state";
        cacheHome = cyimeHome + "/cache";
        runtimeBase = cyimeHome + "/run";
        p.systemData = cyimeHome + "/usr-share-cyime";
    } else {
        configHome = cyimeEnvPath("XDG_CONFIG_HOME");
        if (configHome.isEmpty()) configHome = p.home + "/.config";
        dataHome = cyimeEnvPath("XDG_DATA_HOME");
        if (dataHome.isEmpty()) dataHome = p.home + "/.local/share";
        stateHome = cyimeEnvPath("XDG_STATE_HOME");
        if (stateHome.isEmpty()) stateHome = p.home + "/.local/state";
        cacheHome = cyimeEnvPath("XDG_CACHE_HOME");
        if (cacheHome.isEmpty()) cacheHome = p.home + "/.cache";
        runtimeBase = cyimeEnvPath("XDG_RUNTIME_DIR");
        if (runtimeBase.isEmpty()) runtimeBase = stateHome + "/run";
        p.systemData = cyimeEnvPath("CYIME_SYSTEM_DATA_DIR");
        if (p.systemData.isEmpty()) p.systemData = QStringLiteral("/usr/share/cyime");
    }
    p.configDir = configHome + "/cyime";
    p.configFile = p.configDir + "/config.toml";
    p.themesDir = p.configDir + "/themes";
    p.dataDir = dataHome + "/cyime";
    p.modelsDir = p.dataDir + "/models";
    p.speechTuningDir = p.dataDir + "/speech_tuning";
    p.backupsDir = p.dataDir + "/backups";
    p.stateDir = stateHome + "/cyime";
    p.logDir = p.stateDir + "/logs";
    p.diagnosticsDir = p.stateDir + "/diagnostics";
    p.cacheDir = cacheHome + "/cyime";
    p.runtimeDir = runtimeBase + "/cyime";
    p.controlSocket = p.runtimeDir + "/control.sock";
    p.lockFile = p.runtimeDir + "/cyime.lock";
    p.pidFile = p.runtimeDir + "/cyime.pid";
    p.systemThemesDir = p.systemData + "/themes";
    p.systemModelsDir = p.systemData + "/models";
    p.systemRimeDir = p.systemData + "/rime";
    p.systemSchemasFile = p.systemData + "/schemas.json";
    p.systemManifestFile = p.systemData + "/manifest.json";
    return p;
}

inline QVariantMap cyimePathsToMap(const CyimePaths &p)
{
    QVariantMap m;
    m.insert("home", p.home);
    m.insert("config_dir", p.configDir);
    m.insert("config_file", p.configFile);
    m.insert("themes_dir", p.themesDir);
    m.insert("data_dir", p.dataDir);
    m.insert("models_dir", p.modelsDir);
    m.insert("speech_tuning_dir", p.speechTuningDir);
    m.insert("backups_dir", p.backupsDir);
    m.insert("state_dir", p.stateDir);
    m.insert("log_dir", p.logDir);
    m.insert("diagnostics_dir", p.diagnosticsDir);
    m.insert("cache_dir", p.cacheDir);
    m.insert("runtime_dir", p.runtimeDir);
    m.insert("control_socket", p.controlSocket);
    m.insert("lock_file", p.lockFile);
    m.insert("pid_file", p.pidFile);
    m.insert("system_data", p.systemData);
    m.insert("system_themes_dir", p.systemThemesDir);
    m.insert("system_models_dir", p.systemModelsDir);
    m.insert("system_rime_dir", p.systemRimeDir);
    m.insert("system_schemas_file", p.systemSchemasFile);
    m.insert("system_manifest_file", p.systemManifestFile);
    return m;
}
