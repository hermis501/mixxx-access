#include "widgetkind.h"

#include <QCoreApplication>
#include <QHash>
#include <QLabel>
#include <QMouseEvent>
#include <QPointer>
#include <QTimer>
#include <QWheelEvent>
#include <QWidget>

#include "widgetinfo.h"

namespace mixxxaccess {

bool classify(const QObject* pObject, Kind* pKind) {
    // Check most specific first; inherits() walks the moc class chain, so
    // subclasses (WHotcueButton, WEffectParameterKnobComposed...) are covered.
    if (pObject->inherits("WPushButton")) {
        *pKind = Kind::Button;
    } else if (pObject->inherits("WSliderComposed")) {
        *pKind = Kind::Slider;
    } else if (pObject->inherits("WKnobComposed") || pObject->inherits("WKnob")) {
        *pKind = Kind::Knob;
    } else if (pObject->inherits("WStatusLight") || pObject->inherits("WVuMeterBase") ||
            pObject->inherits("WVuMeter")) {
        *pKind = Kind::Indicator;
    } else if (pObject->inherits("WOverview")) {
        *pKind = Kind::Overview;
    } else if (pObject->inherits("WLabel")) {
        *pKind = Kind::Label;
    } else if (pObject->inherits("WWidgetGroup") || pObject->inherits("WWidgetStack") ||
            pObject->inherits("WSingletonContainer") || pObject->inherits("WSplitter") ||
            pObject->inherits("WSizeAwareStack")) {
        *pKind = Kind::Container;
    } else {
        return false;
    }
    return true;
}

namespace {

bool inOrientationGroup(const QWidget* pWidget) {
    for (const QWidget* w = pWidget->parentWidget(); w; w = w->parentWidget()) {
        if (w->objectName() == QLatin1String("CrossfaderButtonContainer_Deck")) {
            return true;
        }
    }
    return false;
}

bool isCrossfaderOrientationIcon(const QWidget* pWidget) {
    return pWidget->objectName() == QLatin1String("CrossfaderButton") &&
            inOrientationGroup(pWidget);
}

} // namespace

QString orientationText(const QWidget* pWidget) {
    if (pWidget->objectName() != QLatin1String("Blank") || !inOrientationGroup(pWidget)) {
        return QString();
    }
    // [ChannelN],orientation: 0 left, 1 center, 2 right.
    switch (pWidget->property("displayValue").toInt()) {
    case 0:
        return QStringLiteral("left");
    case 1:
        return QStringLiteral("center");
    case 2:
        return QStringLiteral("right");
    default:
        return QString();
    }
}

bool isNavigable(const QWidget* pWidget) {
    // Effect and effect chain choosers are combo boxes Mixxx keeps out of the
    // Tab order; screen reader users need them to choose effects.
    if (pWidget->inherits("WEffectSelector") || pWidget->inherits("WEffectChainPresetSelector")) {
        return true;
    }
    Kind kind;
    if (!classify(pWidget, &kind)) {
        return false;
    }
    // Widgets without a tooltip are decoration (indicators, spacers, logos).
    // Tango's "underlays" draw state behind a real button and copy its
    // tooltip ("EQKilledUnderlay"): a second Tab stop for the same control.
    if (tooltipTitle(pWidget).isEmpty() || pWidget->objectName().endsWith(QLatin1String("Underlay"))) {
        return false;
    }
    switch (kind) {
    case Kind::Button:
        // LateNight draws crossfader orientation as L/M/R icon buttons over
        // one invisible 3-state button ("Blank"), which is the real control.
        return !isCrossfaderOrientationIcon(pWidget);
    case Kind::Knob:
    case Kind::Slider:
        return true;
    case Kind::Label:
        // Track info, play position/time, tempo, key, rate. WRateRange is a
        // set of fragments ("-", "8", "+", "8") around the tempo fader.
        return (pWidget->inherits("WTrackProperty") || pWidget->inherits("WNumber") ||
                       pWidget->inherits("WKey")) &&
                !pWidget->inherits("WRateRange");
    default:
        return false;
    }
}

QString standardWidgetName(const QWidget* pWidget) {
    auto withContext = [pWidget](const QString& what) {
        const QString context = unitContext(pWidget);
        return context.isEmpty() ? what : context + QLatin1Char(' ') + what;
    };
    if (pWidget->inherits("WEffectSelector")) {
        return withContext(QStringLiteral("effect"));
    }
    if (pWidget->inherits("WEffectChainPresetSelector")) {
        // LateNight's per-deck quick effect (filter) choosers. In the 2-deck
        // mixer they sit in the crossfader row, where only the object name
        // tells the side; in the 4-deck strips the deck comes from the strip.
        const QString objectName = pWidget->objectName();
        if (objectName.startsWith(QLatin1String("QuickEffectSelector"))) {
            const QString context = unitContext(pWidget);
            if (!context.isEmpty()) {
                return context + QStringLiteral(" quick effect");
            }
            if (objectName.endsWith(QLatin1String("Left"))) {
                return QStringLiteral("Deck 1 quick effect");
            }
            if (objectName.endsWith(QLatin1String("Right"))) {
                return QStringLiteral("Deck 2 quick effect");
            }
            return QStringLiteral("Quick effect");
        }
        return withContext(QStringLiteral("effect chain preset"));
    }
    if (pWidget->inherits("WSearchLineEdit")) {
        return QStringLiteral("Library search");
    }
    if (pWidget->inherits("QLineEdit") && pWidget->parentWidget() &&
            pWidget->parentWidget()->inherits("WSearchLineEdit")) {
        return QStringLiteral("Library search text");
    }
    if (pWidget->inherits("WLibrarySidebar")) {
        return QStringLiteral("Library sidebar");
    }
    if (pWidget->inherits("WTrackTableView")) {
        return QStringLiteral("Track list");
    }
    if (pWidget->objectName() == QLatin1String("contentsTreeWidget") &&
            pWidget->window()->inherits("DlgPreferences")) {
        return QStringLiteral("Preference pages");
    }
    return QString();
}

QString regionName(const QWidget* pWidget) {
    // Top-level areas of stock skins (LateNight, Deere, Tango).
    static const QHash<QString, QString> regions = {
            {QStringLiteral("MixerContainer"), QStringLiteral("Mixer")},
            {QStringLiteral("LibraryContainer"), QStringLiteral("Library")},
            {QStringLiteral("FxUnitContainer"), QStringLiteral("Effects")},
            {QStringLiteral("SamplerContainer"), QStringLiteral("Samplers")},
            {QStringLiteral("WaveformsContainer"), QStringLiteral("Waveforms")},
            {QStringLiteral("ToolBar"), QStringLiteral("Toolbar")},
            {QStringLiteral("MicAuxRack"), QStringLiteral("Microphones and auxiliary inputs")},
    };
    const QString region = regions.value(pWidget->objectName());
    if (!region.isEmpty()) {
        return region;
    }
    // LateNight: "Samplers_1-8", "Samplers_9-16".
    if (pWidget->objectName().startsWith(QLatin1String("Samplers_"))) {
        return QStringLiteral("Samplers");
    }
    // The outermost container of a deck/sampler/effect unit is named after it.
    const QString unit = unitContext(pWidget);
    const QWidget* pParent = pWidget->parentWidget();
    if (!unit.isEmpty() && (!pParent || unitContext(pParent) != unit)) {
        return unit;
    }
    return QString();
}

void clickWidget(QWidget* pWidget, Qt::MouseButton button) {
    const QPointF local(pWidget->width() / 2.0, pWidget->height() / 2.0);
    const QPointF global = pWidget->mapToGlobal(local);
    QMouseEvent press(QEvent::MouseButtonPress, local, global, button, button, Qt::NoModifier);
    QCoreApplication::sendEvent(pWidget, &press);
    QMouseEvent release(
            QEvent::MouseButtonRelease, local, global, button, Qt::NoButton, Qt::NoModifier);
    QCoreApplication::sendEvent(pWidget, &release);
}

void longPressWidget(QWidget* pWidget) {
    // Mixxx's long press threshold is about a second (ControlPushButton
    // LONGPRESSLATCHING); hold a bit longer.
    constexpr int kHoldMs = 1200;
    const QPointF local(pWidget->width() / 2.0, pWidget->height() / 2.0);
    const QPointF global = pWidget->mapToGlobal(local);
    QMouseEvent press(QEvent::MouseButtonPress, local, global, Qt::LeftButton, Qt::LeftButton,
            Qt::NoModifier);
    QCoreApplication::sendEvent(pWidget, &press);
    QPointer<QWidget> pGuard(pWidget);
    QTimer::singleShot(kHoldMs, pWidget, [pGuard, local, global] {
        if (!pGuard) {
            return;
        }
        QMouseEvent release(QEvent::MouseButtonRelease, local, global, Qt::LeftButton,
                Qt::NoButton, Qt::NoModifier);
        QCoreApplication::sendEvent(pGuard, &release);
    });
}

void wheelWidget(QWidget* pWidget, int notches) {
    const QPointF local(pWidget->width() / 2.0, pWidget->height() / 2.0);
    const QPointF global = pWidget->mapToGlobal(local);
    QWheelEvent wheel(local,
            global,
            QPoint(),
            QPoint(0, 120 * notches),
            Qt::NoButton,
            Qt::NoModifier,
            Qt::NoScrollPhase,
            false);
    QCoreApplication::sendEvent(pWidget, &wheel);
}

double widgetParameter(const QWidget* pWidget) {
    return pWidget->property("value").toDouble();
}

} // namespace mixxxaccess
