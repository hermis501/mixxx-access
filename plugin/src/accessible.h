#pragma once

#include <QJsonArray>
#include <QJsonObject>
#include <QString>

namespace mixxxaccess {

// Installs a QAccessible factory that gives Mixxx's custom skin widgets
// proper names, roles, values and actions. Qt only calls factories once a
// screen reader (UIA client) starts querying, so this is free otherwise.
void installAccessibilityFactory();

// Runs an accessible action ("Press", "Long press", ...) on the visible widget
// whose accessible name is `name`. Used by tests through the bridge.
bool doAccessibleAction(const QString& name, const QString& action);

// Test hooks (bridge "key" / "focusinfo"): keyboard navigation can be tested
// without the OS keyboard focus. sendTestKey focuses the visible widget with
// accessible name `target` (or keeps the current focus widget when `target`
// is empty) and sends it a key press/release such as "Tab", "Space", "Down".
bool sendTestKey(const QString& target, const QString& key, bool shift, bool ctrl);
// Accessible name, role and value of the main window's focus widget.
QJsonObject focusInfo();
// Diagnostics (bridge "findwidgets"): every widget whose accessible name
// contains the text, with class, visibility and window.
QJsonArray findWidgets(const QString& nameContains);

} // namespace mixxxaccess
