#pragma once

#include <QString>
#include <Qt>

class QObject;
class QWidget;

namespace mixxxaccess {

// What a Mixxx skin widget is, as far as accessibility is concerned.
enum class Kind {
    Button,    // WPushButton and subclasses (hotcues, effect buttons...)
    Knob,      // WKnob, WKnobComposed and effect knobs
    Slider,    // WSliderComposed (faders, rate, crossfader)
    Indicator, // WStatusLight, VU meters
    Overview,  // WOverview: track overview / position
    Label,     // WLabel subclasses: numbers, times, track properties
    Container, // WWidgetGroup, WWidgetStack...: pure layout
};

bool classify(const QObject* pObject, Kind* pKind);

// Whether a widget should be reachable with Tab: operable controls and the
// informative labels (track title, time, tempo, key), not decoration.
bool isNavigable(const QWidget* pWidget);

// "left"/"center"/"right" for a crossfader orientation control, else empty.
QString orientationText(const QWidget* pWidget);

// Accessible name for Mixxx widgets that use Qt's standard accessibility
// (combo boxes, line edits, item views) but have no name of their own, e.g.
// "Effect unit 1 slot 2 effect", "Library search", "Track list"; empty if
// the widget needs none.
QString standardWidgetName(const QWidget* pWidget);

// Name for a container that starts a region ("Deck 1", "Mixer", "Library"),
// or empty for plain layout containers.
QString regionName(const QWidget* pWidget);

// Mixxx widgets react to real mouse input only, so actions are performed by
// sending the same events a sighted user would produce.
void clickWidget(QWidget* pWidget, Qt::MouseButton button);
// Press, hold for longer than Mixxx's long-press time, release (without
// blocking: the release is scheduled). Long press is a different action on
// some buttons, e.g. sync: tap = sync once, hold = sync lock.
void longPressWidget(QWidget* pWidget);
void wheelWidget(QWidget* pWidget, int notches);

// 0..1 knob/slider position, from the widget's "value" property.
double widgetParameter(const QWidget* pWidget);

} // namespace mixxxaccess
