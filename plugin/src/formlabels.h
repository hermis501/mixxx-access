#pragma once

#include <QJsonArray>
#include <QString>

class QWidget;

namespace mixxxaccess {

// Mixxx's dialogs (Preferences...) put a text label next to most input
// fields without making it the field's buddy, so screen readers announce a
// bare "combo box". This names such fields after the label beside them in
// their layout. Called at polish and again at show, as some labels get their
// text later (sound device rows).
void nameFromFormLabel(QWidget* pWidget);

// Sets a name derived by the plugin, unless Mixxx named the widget itself.
// A later call replaces a name set by an earlier one (texts change, widgets
// become visible and get numbered).
void setDerivedName(QWidget* pWidget, const QString& name);

// The label text a field would get, empty if none is found.
QString formLabelName(const QWidget* pWidget);

// Every focusable control of the top-level windows whose title contains
// `windowTitle` (all non-skin windows if empty), with the name a screen
// reader gets. Hidden pages are included. For tests ("auditnames").
QJsonArray auditNames(const QString& windowTitle);

} // namespace mixxxaccess
