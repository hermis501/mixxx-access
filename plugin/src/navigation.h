#pragma once

#include <QObject>
#include <QPointer>
#include <QString>
#include <QTimer>

class QKeyEvent;
class QWidget;

namespace mixxxaccess {

// Makes Mixxx's skin controls usable from the keyboard, the way screen
// reader users work: Tab/Shift+Tab reach every control (see isNavigable),
// Space/Enter press buttons, arrows and Page Up/Down move knobs and sliders,
// Home/End jump to the ends, Shift+F10 or the context menu key right-clicks
// (e.g. hotcue menus), Ctrl+Tab / Ctrl+Shift+Tab jump between regions.
// Changes of the focused control are announced.
//
// Mixxx's own keyboard shortcuts keep working: keys we don't use propagate
// to Mixxx's keyboard event filter as before.
class KeyboardNavigation : public QObject {
    Q_OBJECT
  public:
    explicit KeyboardNavigation(QObject* parent);

  protected:
    bool eventFilter(QObject* pWatched, QEvent* pEvent) override;

  private:
    void enable(QWidget* pWidget);
    // Whether the key operates the control; performs it only if `perform`
    // (false while answering Qt's ShortcutOverride).
    bool handleKey(QWidget* pWidget, QKeyEvent* pEvent, bool perform);
    // Ctrl+Tab / Ctrl+Shift+Tab: focus the first control of the next/previous
    // region (named container: "Deck 1", "Mixer", "Library"...).
    bool jumpRegion(QWidget* pFrom, bool forward);
    void pollFocusedValue();
    // Rebuilds the Tab order in reading order (see navigation.cpp).
    void reorderFocusChain();

    QTimer m_pollTimer;
    QTimer m_reorderTimer;
    // MIXXXACCESS_DEBUG_KEYS=1: log how each key on a control is handled.
    const bool m_debugKeys = qEnvironmentVariableIsSet("MIXXXACCESS_DEBUG_KEYS");
    QPointer<QWidget> m_pFocused;
    double m_lastParameter = -1.0;
    int m_lastDisplayValue = -1;
};

} // namespace mixxxaccess
