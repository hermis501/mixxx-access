#include "accessible.h"

#include <QAccessible>
#include <QAccessibleValueInterface>
#include <QAccessibleWidget>
#include <QApplication>
#include <QHash>
#include <QKeyEvent>
#include <QLabel>
#include <QWidget>
#include <QWindow>

#include "log.h"
#include "widgetinfo.h"
#include "widgetkind.h"

namespace mixxxaccess {

namespace {

QString longPressActionName() {
    return QStringLiteral("Long press");
}

QString percentText(double parameter) {
    return QString::number(qRound(parameter * 100.0)) + QLatin1Char('%');
}

class MixxxWidgetAccessible : public QAccessibleWidget, public QAccessibleValueInterface {
  public:
    MixxxWidgetAccessible(QWidget* pWidget, Kind kind)
            : QAccessibleWidget(pWidget, roleFor(kind)),
              m_kind(kind) {
    }

    void* interface_cast(QAccessible::InterfaceType type) override {
        if (type == QAccessible::ValueInterface && hasValue()) {
            return static_cast<QAccessibleValueInterface*>(this);
        }
        return QAccessibleWidget::interface_cast(type);
    }

    QString text(QAccessible::Text t) const override {
        switch (t) {
        case QAccessible::Name:
            return name();
        case QAccessible::Value:
            return valueText();
        case QAccessible::Description:
            if (m_kind == Kind::Container) {
                return QString();
            }
            return widget()->toolTip().section(QLatin1Char('\n'), 1).trimmed();
        default:
            return QAccessibleWidget::text(t);
        }
    }

    // QAccessibleActionInterface (inherited through QAccessibleWidget)
    QStringList actionNames() const override {
        QStringList names;
        switch (m_kind) {
        case Kind::Button:
            names << pressAction() << longPressActionName();
            if (widget()->inherits("WHotcueButton")) {
                names << showMenuAction();
            }
            break;
        case Kind::Knob:
        case Kind::Slider:
            names << increaseAction() << decreaseAction();
            break;
        default:
            break;
        }
        return names + QAccessibleWidget::actionNames();
    }

    void doAction(const QString& actionName) override {
        QWidget* pWidget = widget();
        if (actionName == pressAction()) {
            clickWidget(pWidget, Qt::LeftButton);
        } else if (actionName == longPressActionName()) {
            longPressWidget(pWidget);
        } else if (actionName == showMenuAction()) {
            clickWidget(pWidget, Qt::RightButton);
        } else if (actionName == increaseAction()) {
            wheelWidget(pWidget, 1);
        } else if (actionName == decreaseAction()) {
            wheelWidget(pWidget, -1);
        } else {
            QAccessibleWidget::doAction(actionName);
            return;
        }
        QAccessibleValueChangeEvent event(pWidget, currentValue());
        QAccessible::updateAccessibility(&event);
    }

    // QAccessibleValueInterface
    QVariant currentValue() const override {
        return parameter();
    }
    void setCurrentValue(const QVariant& value) override {
        // Widgets only accept relative wheel input; step towards the target.
        QWidget* pWidget = widget();
        const double target = value.toDouble();
        for (int i = 0; i < 200; ++i) {
            const double current = parameter();
            if (qAbs(current - target) < 0.01) {
                break;
            }
            wheelWidget(pWidget, current < target ? 1 : -1);
            if (qFuzzyCompare(current + 1.0, parameter() + 1.0)) {
                break; // widget doesn't move, give up
            }
        }
    }
    QVariant maximumValue() const override {
        return 1.0;
    }
    QVariant minimumValue() const override {
        return 0.0;
    }
    QVariant minimumStepSize() const override {
        return 0.01;
    }

  private:
    static QAccessible::Role roleFor(Kind kind) {
        switch (kind) {
        case Kind::Button:
            return QAccessible::Button;
        case Kind::Knob:
            // Not Dial: Qt maps that to a UIA "Custom" element, which screen
            // readers don't treat as adjustable.
            return QAccessible::Slider;
        case Kind::Slider:
            return QAccessible::Slider;
        case Kind::Indicator:
            return QAccessible::Indicator;
        case Kind::Overview:
            return QAccessible::ProgressBar;
        case Kind::Label:
            return QAccessible::StaticText;
        case Kind::Container:
            // Unnamed groupings are treated as layout by screen readers and
            // skipped; named ones ("Deck 1", "Mixer") give context.
            return QAccessible::Grouping;
        }
        return QAccessible::Client;
    }

    bool hasValue() const {
        return m_kind == Kind::Knob || m_kind == Kind::Slider || m_kind == Kind::Overview;
    }

    double parameter() const {
        return widgetParameter(widget());
    }

    QString name() const {
        if (m_kind == Kind::Container) {
            return regionName(widget());
        }
        const QString base = describe(widget());
        if (m_kind == Kind::Label) {
            // Labels show numbers ("128.00", "-01:32") that are meaningless
            // without the tooltip title in front of them. Labels without a
            // tooltip are captions ("Main", "Bal"): their text is the name.
            const auto* pLabel = qobject_cast<const QLabel*>(widget());
            const QString shown = pLabel ? pLabel->text().trimmed() : QString();
            if (tooltipTitle(widget()).isEmpty() && !shown.isEmpty()) {
                return shown;
            }
            return shown.isEmpty() ? base : base + QStringLiteral(": ") + shown;
        }
        return base;
    }

    QString valueText() const {
        switch (m_kind) {
        case Kind::Knob:
        case Kind::Slider:
        case Kind::Overview:
            return percentText(parameter());
        case Kind::Indicator:
            return parameter() > 0 ? QStringLiteral("on") : QStringLiteral("off");
        case Kind::Button: {
            const QString orientation = orientationText(widget());
            if (!orientation.isEmpty()) {
                return orientation;
            }
            // On/off as the value, not a checkable state: Qt 6.5 only reports
            // toggle state changes of check boxes to UI Automation, so NVDA
            // never heard a button switch. Text value changes it does report.
            const QVariant display = widget()->property("displayValue");
            if (!display.isValid()) {
                return QString();
            }
            switch (display.toInt()) {
            case 0:
                return QStringLiteral("off");
            case 1:
                return QStringLiteral("on");
            default:
                return QString::number(display.toInt());
            }
        }
        case Kind::Label:
        case Kind::Container:
            return QString();
        }
        return QString();
    }

    Kind m_kind;
};

QAccessibleInterface* factory(const QString& className, QObject* pObject) {
    Q_UNUSED(className);
    if (!pObject || !pObject->isWidgetType()) {
        return nullptr;
    }
    Kind kind;
    if (!classify(pObject, &kind)) {
        return nullptr;
    }
    return new MixxxWidgetAccessible(static_cast<QWidget*>(pObject), kind);
}

} // namespace

bool doAccessibleAction(const QString& name, const QString& action) {
    const auto widgets = QApplication::allWidgets();
    for (QWidget* pWidget : widgets) {
        Kind kind;
        if (!pWidget->isVisible() || !classify(pWidget, &kind) || kind == Kind::Container) {
            continue;
        }
        MixxxWidgetAccessible accessible(pWidget, kind);
        if (accessible.text(QAccessible::Name) != name) {
            continue;
        }
        if (!accessible.actionNames().contains(action)) {
            return false;
        }
        accessible.doAction(action);
        return true;
    }
    return false;
}

namespace {

QWidget* mainWindow() {
    const auto windows = QApplication::topLevelWidgets();
    for (QWidget* pWindow : windows) {
        if (pWindow->inherits("MixxxMainWindow")) {
            return pWindow;
        }
    }
    return nullptr;
}

QString accessibleName(QWidget* pWidget) {
    QAccessibleInterface* pInterface = QAccessible::queryAccessibleInterface(pWidget);
    return pInterface ? pInterface->text(QAccessible::Name) : QString();
}

} // namespace

bool sendTestKey(const QString& target, const QString& key, bool shift, bool ctrl) {
    static const QHash<QString, int> keys = {
            {QStringLiteral("Tab"), Qt::Key_Tab},
            {QStringLiteral("Space"), Qt::Key_Space},
            {QStringLiteral("Return"), Qt::Key_Return},
            {QStringLiteral("Up"), Qt::Key_Up},
            {QStringLiteral("Down"), Qt::Key_Down},
            {QStringLiteral("Left"), Qt::Key_Left},
            {QStringLiteral("Right"), Qt::Key_Right},
            {QStringLiteral("PageUp"), Qt::Key_PageUp},
            {QStringLiteral("PageDown"), Qt::Key_PageDown},
            {QStringLiteral("Home"), Qt::Key_Home},
            {QStringLiteral("End"), Qt::Key_End},
            {QStringLiteral("Escape"), Qt::Key_Escape},
            {QStringLiteral("F10"), Qt::Key_F10},
            {QStringLiteral("Menu"), Qt::Key_Menu},
    };
    QWidget* pWindow = mainWindow();
    if (!pWindow || !keys.contains(key)) {
        return false;
    }
    QWidget* pTarget = nullptr;
    if (target.isEmpty()) {
        pTarget = pWindow->focusWidget();
    } else {
        const auto widgets = QApplication::allWidgets();
        for (QWidget* pWidget : widgets) {
            if (pWidget->isVisible() && pWidget->window() == pWindow &&
                    accessibleName(pWidget) == target) {
                pTarget = pWidget;
                break;
            }
        }
        if (pTarget) {
            pTarget->setFocus(Qt::OtherFocusReason);
        }
    }
    if (!pTarget) {
        return false;
    }
    int qtKey = keys.value(key);
    Qt::KeyboardModifiers modifiers;
    if (shift) {
        modifiers |= Qt::ShiftModifier;
        if (qtKey == Qt::Key_Tab) {
            qtKey = Qt::Key_Backtab; // what Qt delivers for Shift+Tab
        }
    }
    if (ctrl) {
        modifiers |= Qt::ControlModifier;
    }
    QKeyEvent press(QEvent::KeyPress, qtKey, modifiers);
    QCoreApplication::sendEvent(pTarget, &press);
    QKeyEvent release(QEvent::KeyRelease, qtKey, modifiers);
    QCoreApplication::sendEvent(pTarget, &release);
    return true;
}

QJsonArray findWidgets(const QString& nameContains) {
    QJsonArray result;
    QWidget* pWindow = mainWindow();
    const auto widgets = QApplication::allWidgets();
    for (QWidget* pWidget : widgets) {
        const QString name = accessibleName(pWidget);
        if (!name.contains(nameContains, Qt::CaseInsensitive)) {
            continue;
        }
        QJsonObject entry;
        entry.insert(QStringLiteral("name"), name);
        entry.insert(QStringLiteral("class"), QString::fromLatin1(pWidget->metaObject()->className()));
        entry.insert(QStringLiteral("visible"), pWidget->isVisible());
        entry.insert(QStringLiteral("navigable"), isNavigable(pWidget));
        entry.insert(QStringLiteral("mainWindow"), pWidget->window() == pWindow);
        entry.insert(QStringLiteral("window"), QString::fromLatin1(pWidget->window()->metaObject()->className()));
        result.append(entry);
    }
    return result;
}

QJsonObject focusInfo() {
    QJsonObject info;
    // Mixxx ignores [Library],focused_widget unless one of its windows has
    // the system focus; the main window's focus widget exists regardless.
    QWindow* pFocusWindow = QGuiApplication::focusWindow();
    info.insert(QStringLiteral("focusWindow"), pFocusWindow ? pFocusWindow->objectName() : QString());
    info.insert(QStringLiteral("active"), pFocusWindow != nullptr);
    QWidget* pWindow = mainWindow();
    QWidget* pFocus = pWindow ? pWindow->focusWidget() : nullptr;
    if (!pFocus) {
        return info;
    }
    QAccessibleInterface* pInterface = QAccessible::queryAccessibleInterface(pFocus);
    info.insert(QStringLiteral("class"), QString::fromLatin1(pFocus->metaObject()->className()));
    if (pInterface) {
        info.insert(QStringLiteral("name"), pInterface->text(QAccessible::Name));
        info.insert(QStringLiteral("value"), pInterface->text(QAccessible::Value));
        info.insert(QStringLiteral("role"), static_cast<int>(pInterface->role()));
    }
    return info;
}

void installAccessibilityFactory() {
    QAccessible::installFactory(factory);
    log(QStringLiteral("Accessibility factory installed"));
}

} // namespace mixxxaccess
