#include "log.h"

#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QMutex>
#include <QStandardPaths>

namespace mixxxaccess {

namespace {

QString logFilePath() {
    QString base = qEnvironmentVariable("LOCALAPPDATA");
    if (base.isEmpty()) {
        base = QDir::tempPath();
    }
    const QString dir = base + QStringLiteral("/MixxxAccess/logs");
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
