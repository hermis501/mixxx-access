#pragma once

#include <QJsonArray>
#include <QJsonObject>
#include <QString>

class QWidget;

namespace mixxxaccess {

// Heuristics for describing Mixxx skin widgets, which carry no accessibility
// info and don't expose the ControlObject they're bound to.

// "Deck 1", "Sampler 3", "Effect unit 2", or empty. Derived from ancestor
// object names that stock skins set per deck (e.g. "Deck1", "DeckOverview2").
QString unitContext(const QWidget* pWidget);

// First line of the (translated) skin tooltip, e.g. "Volume Control".
QString tooltipTitle(const QWidget* pWidget);

// Context + tooltip title, falling back to object/class name.
QString describe(const QWidget* pWidget);

// Visible track property labels (title, artist, ...) of a deck, as
// [{"label": "Track Title", "text": "..."}]. Labels come from tooltips, so
// they follow Mixxx's UI language.
QJsonArray deckTrackLabels(int deck);

// Writes every Mixxx widget (class chain, name, context, tooltip) to the log.
int dumpWidgets();

// Position of an effect in Mixxx's list of visible effects, as used by the
// [EffectRack1_EffectUnitN_EffectM],loaded_effect control (1 = first effect),
// or 0 if not found. Looked up in any skin effect selector (WEffectSelector),
// whose items carry the effect's unique id ("org.mixxx.effects.metronome Built-In").
int visibleEffectIndex(const QString& effectId);

// Display name of the effect at `index` (loaded_effect numbering), or empty.
QString visibleEffectName(int index);

// The selected (current) row of the library track list: the focused
// WTrackTableView, else the visible one. Returns {"fields": {column id: text},
// "row": n, "rows": count}, with language-independent column ids from the
// header's kHeaderNameRole ("title", "artist", "bpm", "key", "duration"...),
// or an empty object if there is no track list or no current row.
QJsonObject selectedTrack();

} // namespace mixxxaccess
