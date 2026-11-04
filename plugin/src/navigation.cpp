#include "navigation.h"

#include <QAccessible>
#include <algorithm>
#include <QApplication>
#include <QKeyEvent>
#include <QWidget>

#include "formlabels.h"
#include "log.h"
#include "widgetinfo.h"
#include "widgetkind.h"

namespace mixxxaccess {

namespace {

// Marks widgets we made focusable, so key handling stays limited to them.
const char kNavigableProperty[] = "mixxxaccessNavigable";

constexpr int kPollIntervalMs = 150;
constexpr int kReorderDelayMs = 300;
constexpr int kArrowNotches = 2;
constexpr int kPageNotches = 10;

bool isOurs(const QObject* pObject) {
    return pObject->property(kNavigableProperty).toBool();
}

// Standard Qt widgets (combo boxes, search field, item views) get their
// accessible name directly; Qt's own accessibility then does the rest.
// Called at polish and again at show: effect choosers are numbered by their
// position among the visible ones.
void nameStandardWidget(QWidget* pWidget) {
    setDerivedName(pWidget, standardWidgetName(pWidget));
}

// Moves a knob/slider towards `target` (0..1) with wheel steps, the only
// input Mixxx widgets accept besides dragging.
void stepTowards(QWidget* pWidget, double target) {
    for (int i = 0; i < 400; ++i) {
        const double current = widgetParameter(pWidget);
        if (qAbs(current - target) < 0.005) {
            return;
        }
        wheelWidget(pWidget, current < target ? 1 : -1);
        if (qFuzzyCompare(current + 1.0, widgetParameter(pWidget) + 1.0)) {
            return; // at a limit
        }
    }
}

// Outermost enclosing container that names a region ("Mixer" rather than the
// "Deck 1" channel strip inside it), or nullptr. Ctrl+Tab steps between these
// big areas; Tab moves within them.
const QWidget* regionOf(const QWidget* pWidget) {
    const QWidget* pRegion = nullptr;
    for (const QWidget* w = pWidget; w; w = w->parentWidget()) {
        Kind kind;
        if (classify(w, &kind) && kind == Kind::Container && !regionName(w).isEmpty()) {
            pRegion = w;
        }
    }
    return pRegion;
}

bool isTabStop(const QWidget* pWidget, const QWidget* pWindow) {
    return pWidget->window() == pWindow && pWidget->isVisible() && pWidget->isEnabled() &&
            (pWidget->focusPolicy() & Qt::TabFocus);
}

// Visible widgets in reading order: depth first, siblings sorted top to
// bottom, then left to right. Qt's default Tab order is creation order, which
// in Mixxx skins jumps around (singletons are created elsewhere and moved in).
void collectInReadingOrder(QWidget* pWidget, QList<QWidget*>* pOut) {
    if ((pWidget->focusPolicy() & Qt::TabFocus) && pWidget->isEnabled()) {
        pOut->append(pWidget);
    }
    QList<QWidget*> children;
    const auto objects = pWidget->children();
    for (QObject* pObject : objects) {
        if (pObject->isWidgetType()) {
            auto* pChild = static_cast<QWidget*>(pObject);
            if (pChild->isVisible() && !pChild->isWindow()) {
                children.append(pChild);
            }
        }
    }
    std::stable_sort(children.begin(), children.end(), [](const QWidget* a, const QWidget* b) {
        const QRect ra = a->geometry();
        const QRect rb = b->geometry();
        // Same row when they overlap vertically by at least half the smaller one.
        const int overlap = qMin(ra.bottom(), rb.bottom()) - qMax(ra.top(), rb.top());
        if (overlap < qMin(ra.height(), rb.height()) / 2) {
            return ra.top() < rb.top();
        }
        return ra.left() < rb.left();
    });
    for (QWidget* pChild : std::as_const(children)) {
        collectInReadingOrder(pChild, pOut);
    }
}

} // namespace

void KeyboardNavigation::reorderFocusChain() {
    const auto topLevels = QApplication::topLevelWidgets();
    for (QWidget* pWindow : topLevels) {
        if (!pWindow->inherits("MixxxMainWindow") || !pWindow->isVisible()) {
            continue;
        }
        QList<QWidget*> order;
        collectInReadingOrder(pWindow, &order);
        for (int i = 1; i < order.size(); ++i) {
            QWidget::setTabOrder(order[i - 1], order[i]);
        }
        // Numbers by position ("slot 2") need all twins laid out and shown,
        // which a widget's own show event can't rely on.
        for (QWidget* pStop : std::as_const(order)) {
            nameStandardWidget(pStop);
        }
        log(QStringLiteral("Tab order rebuilt: %1 stops").arg(order.size()));
        if (qEnvironmentVariableIsSet("MIXXXACCESS_DEBUG_TAB")) {
            for (const QWidget* pStop : std::as_const(order)) {
                const QWidget* pRegion = regionOf(pStop);
                log(QStringLiteral("  tab stop [%1] %2 (%3)")
                                .arg(pRegion ? regionName(pRegion) : QStringLiteral("-"),
                                        describe(pStop),
                                        QString::fromLatin1(pStop->metaObject()->className())));
            }
        }
    }
}

bool KeyboardNavigation::jumpRegion(QWidget* pFrom, bool forward) {
    const QWidget* pWindow = pFrom->window();
    const QWidget* pStartRegion = regionOf(pFrom);
    auto step = [forward](QWidget* w) {
        return forward ? w->nextInFocusChain() : w->previousInFocusChain();
    };
    QWidget* pTarget = nullptr;
    const QWidget* pTargetRegion = nullptr;
    for (QWidget* w = step(pFrom); w && w != pFrom; w = step(w)) {
        if (!isTabStop(w, pWindow)) {
            continue;
        }
        const QWidget* pRegion = regionOf(w);
        if (!pTarget) {
            if (pRegion != pStartRegion) {
                pTarget = w;
                pTargetRegion = pRegion;
                if (forward) {
                    break; // first stop of the next region
                }
            }
        } else if (pRegion == pTargetRegion) {
            pTarget = w; // backwards: keep walking to the region's first stop
        } else {
            break;
        }
    }
    if (pTarget) {
        pTarget->setFocus(Qt::TabFocusReason);
    }
    return true;
}

KeyboardNavigation::KeyboardNavigation(QObject* parent)
        : QObject(parent) {
    int count = 0;
    const auto widgets = QApplication::allWidgets();
    for (QWidget* pWidget : widgets) {
        if (isNavigable(pWidget)) {
            enable(pWidget);
            ++count;
        }
        nameStandardWidget(pWidget);
    }
    // Widgets created later (skin reload, 4-deck toggle...) are caught at polish.
    qApp->installEventFilter(this);
    connect(&m_pollTimer, &QTimer::timeout, this, &KeyboardNavigation::pollFocusedValue);
    m_pollTimer.start(kPollIntervalMs);
    m_reorderTimer.setSingleShot(true);
    m_reorderTimer.setInterval(kReorderDelayMs);
    connect(&m_reorderTimer, &QTimer::timeout, this, &KeyboardNavigation::reorderFocusChain);
    reorderFocusChain();
    log(QStringLiteral("Keyboard navigation enabled for %1 widgets%2")
                    .arg(count)
                    .arg(m_debugKeys ? QStringLiteral(", key debugging on") : QString()));
}

void KeyboardNavigation::enable(QWidget* pWidget) {
    // Combo boxes keep click focus; skin controls only need Tab.
    pWidget->setFocusPolicy(pWidget->inherits("QComboBox") ? Qt::StrongFocus : Qt::TabFocus);
    pWidget->setProperty(kNavigableProperty, true);
}

bool KeyboardNavigation::eventFilter(QObject* pWatched, QEvent* pEvent) {
    // This sees every event in Mixxx: keep the common path cheap.
    switch (pEvent->type()) {
    case QEvent::Polish:
        if (pWatched->isWidgetType() && !isOurs(pWatched)) {
            auto* pWidget = static_cast<QWidget*>(pWatched);
            if (isNavigable(pWidget)) {
                enable(pWidget);
                m_reorderTimer.start();
            }
            nameStandardWidget(pWidget);
            nameFromFormLabel(pWidget);
        }
        break;
    case QEvent::Show:
        // Dialogs set some label texts after polish (sound device rows).
        if (pWatched->isWidgetType()) {
            nameStandardWidget(static_cast<QWidget*>(pWatched));
            nameFromFormLabel(static_cast<QWidget*>(pWatched));
        }
        [[fallthrough]];
    case QEvent::Hide:
        // Skin sections appearing/disappearing change what Tab should visit.
        if (pWatched->isWidgetType()) {
            Kind kind;
            if (classify(pWatched, &kind) && kind == Kind::Container) {
                m_reorderTimer.start();
            }
        }
        break;
    // Qt first offers every key to the focus widget as a ShortcutOverride:
    // keys we handle must be claimed there, or Mixxx's menu shortcuts (e.g.
    // Space = maximize library) take them before the KeyPress is delivered.
    case QEvent::ShortcutOverride:
    case QEvent::KeyPress: {
        // The window's focus widget (same as QApplication::focusWidget() while
        // Mixxx is active; also right for the test hook's keys when it isn't).
        // Skips the copies of the event propagated to parent widgets.
        if (!pWatched->isWidgetType() ||
                pWatched != static_cast<QWidget*>(pWatched)->window()->focusWidget()) {
            break;
        }
        auto* pKey = static_cast<QKeyEvent*>(pEvent);
        const bool override = pEvent->type() == QEvent::ShortcutOverride;
        const bool ctrlTab = (pKey->key() == Qt::Key_Tab || pKey->key() == Qt::Key_Backtab) &&
                (pKey->modifiers() & Qt::ControlModifier);
        if (ctrlTab) {
            if (override) {
                pEvent->accept();
                return true;
            }
            const bool forward = pKey->key() == Qt::Key_Tab &&
                    !(pKey->modifiers() & Qt::ShiftModifier);
            return jumpRegion(static_cast<QWidget*>(pWatched), forward);
        }
        if (isOurs(pWatched)) {
            const bool handled = handleKey(static_cast<QWidget*>(pWatched), pKey, !override);
            if (override) {
                if (handled) {
                    pEvent->accept();
                }
                return handled;
            }
            if (m_debugKeys) {
                log(QStringLiteral("key %1 mods %2 on %3: %4")
                                .arg(pKey->key())
                                .arg(static_cast<int>(pKey->modifiers()))
                                .arg(describe(static_cast<QWidget*>(pWatched)),
                                        handled ? QStringLiteral("handled")
                                                : QStringLiteral("passed on")));
            }
            return handled;
        }
        if (m_debugKeys) {
            log(QStringLiteral("key %1 on non-navigable %2")
                            .arg(pKey->key())
                            .arg(QString::fromLatin1(pWatched->metaObject()->className())));
        }
        break;
    }
    default:
        break;
    }
    return false;
}

bool KeyboardNavigation::handleKey(QWidget* pWidget, QKeyEvent* pEvent, bool perform) {
    Kind kind;
    if (!classify(pWidget, &kind)) {
        return false;
    }
    const int key = pEvent->key();
    const Qt::KeyboardModifiers modifiers = pEvent->modifiers() & ~Qt::KeypadModifier;
    const bool contextMenu = key == Qt::Key_Menu ||
            (key == Qt::Key_F10 && modifiers == Qt::ShiftModifier);

    if (kind == Kind::Button) {
        if (modifiers == Qt::NoModifier &&
                (key == Qt::Key_Space || key == Qt::Key_Return || key == Qt::Key_Enter)) {
            if (perform && !pEvent->isAutoRepeat()) {
                clickWidget(pWidget, Qt::LeftButton);
            }
            return true;
        }
        if (modifiers == Qt::ShiftModifier &&
                (key == Qt::Key_Space || key == Qt::Key_Return || key == Qt::Key_Enter)) {
            if (perform && !pEvent->isAutoRepeat()) {
                longPressWidget(pWidget); // e.g. sync: hold = sync lock
            }
            return true;
        }
        if (contextMenu) {
            if (perform) {
                clickWidget(pWidget, Qt::RightButton);
            }
            return true;
        }
        return false;
    }

    if (kind == Kind::Knob || kind == Kind::Slider) {
        if (modifiers != Qt::NoModifier) {
            return false; // leave Mixxx's shortcuts alone
        }
        static const QList<int> kAdjustKeys = {Qt::Key_Up, Qt::Key_Right, Qt::Key_Down,
                Qt::Key_Left, Qt::Key_PageUp, Qt::Key_PageDown, Qt::Key_Home, Qt::Key_End};
        if (!perform) {
            return kAdjustKeys.contains(key);
        }
        switch (key) {
        case Qt::Key_Up:
        case Qt::Key_Right:
            wheelWidget(pWidget, kArrowNotches);
            return true;
        case Qt::Key_Down:
        case Qt::Key_Left:
            wheelWidget(pWidget, -kArrowNotches);
            return true;
        case Qt::Key_PageUp:
            wheelWidget(pWidget, kPageNotches);
            return true;
        case Qt::Key_PageDown:
            wheelWidget(pWidget, -kPageNotches);
            return true;
        case Qt::Key_Home:
            stepTowards(pWidget, 1.0);
            return true;
        case Qt::Key_End:
            stepTowards(pWidget, 0.0);
            return true;
        default:
            return false;
        }
    }
    return false;
}

void KeyboardNavigation::pollFocusedValue() {
    QWidget* pFocus = QApplication::focusWidget();
    if (!pFocus || !isOurs(pFocus)) {
        m_pFocused = nullptr;
        return;
    }
    const double parameter = widgetParameter(pFocus);
    const QVariant display = pFocus->property("displayValue");
    const int displayValue = display.isValid() ? display.toInt() : -1;
    if (pFocus != m_pFocused) {
        // Newly focused: Qt already announced it, just remember its state.
        m_pFocused = pFocus;
        m_lastParameter = parameter;
        m_lastDisplayValue = displayValue;
        return;
    }
    if (!QAccessible::isActive()) {
        return;
    }
    if (!qFuzzyCompare(parameter + 1.0, m_lastParameter + 1.0)) {
        m_lastParameter = parameter;
        QAccessibleValueChangeEvent event(pFocus, parameter);
        QAccessible::updateAccessibility(&event);
    }
    if (displayValue != m_lastDisplayValue) {
        m_lastDisplayValue = displayValue;
        // A text value: Qt passes those to UI Automation for any control
        // ("on" / "off" for buttons, see accessible.cpp).
        if (QAccessibleInterface* pInterface = QAccessible::queryAccessibleInterface(pFocus)) {
            QAccessibleValueChangeEvent event(pFocus, pInterface->text(QAccessible::Value));
            QAccessible::updateAccessibility(&event);
        }
    }
}

} // namespace mixxxaccess
