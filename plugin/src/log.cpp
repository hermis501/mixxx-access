#include "log.h"

#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QMutex>
#include <QStandardPaths>

namespace mixxxaccess {

namespace {

// The app passes its own log folder (a portable copy keeps it next to the
// exe); without it (manual bridge tests), %LOCALAPPDATA%\MixxxAccess\logs.
QString logFilePath() {
    QString dir = qEnvironmentVariable("MIXXXACCESS_LOG_DIR");
    if (dir.isEmpty()) {
        QString base = qEnvironmentVariable("LOCALAPPDATA");
        if (base.isEmpty()) {
            base = QDir::tempPath();
        }
        dir = base + QStringLiteral("/MixxxAccess/logs");
    }
    QDir().mkpath(dir);
    return dir + QStringLiteral("/plugin.log");
}

} // namespace

void log(const QString& message) {
    static QMutex mutex;
    static const QString path = logFilePath();
    QMutexLocker locker(&mutex);
    QFile file(path);
    if (!file.open(QIODevice::Append | QIODevice::Text)) {
        return;
    }
    const QString line = QDateTime::currentDateTime().toString(Qt::ISODateWithMs) +
            QStringLiteral(" ") + message + QStringLiteral("\n");
    file.write(line.toUtf8());
}

} // namespace mixxxaccess
