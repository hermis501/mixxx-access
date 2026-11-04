#pragma once

#include <QString>

namespace mixxxaccess {

// Appends a timestamped line to %LOCALAPPDATA%\MixxxAccess\logs\plugin.log.
// We deliberately don't install a Qt message handler: that belongs to Mixxx.
void log(const QString& message);

} // namespace mixxxaccess
