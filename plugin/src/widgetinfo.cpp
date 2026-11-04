#include "widgetinfo.h"

#include <QApplication>
#include <QAbstractItemView>
#include <QComboBox>
#include <algorithm>
#include <climits>
#include <QJsonObject>
#include <QLabel>
#include <QMetaObject>
#include <QRegularExpression>
#include <QSet>
#include <QWidget>

#include "log.h"

namespace mixxxaccess {

namespace {

struct UnitPattern {
    QRegularExpression regex;
    QString label; // %1, %2 = captured numbers
};

const QList<UnitPattern>& unitPatterns() {
    // Checked per ancestor, nearest ancestor first. Within one name, the more
    // specific pattern must come first ("FxUnit1_FxSlotControls2").
    static const QList<UnitPattern> patterns = {
            {QRegularExpression(QStringLiteral("^Sampler(?:Mini)?(\\d{1,2})(?:_|$)")),
                    QStringLiteral("Sampler %1")},
            {QRegularExpression(QStringLiteral("^FxUnit(\\d+)_FxSlotControls(\\d+)")),
                    QStringLiteral("Effect unit %1 slot %2")},
            {QRegularExpression(QStringLiteral("^(?:Fx|Effect)Unit(\\d+)")),
                    QStringLiteral("Effect unit %1")},
            // Digits must end the name or precede "_": "Deck1_Full" and
            // "DeckOverview2" match, "DeckRows2345" doesn't.
            {QRegularExpression(QStringLiteral("^Deck[A-Za-z]*?(\\d{1,2})(?:_|$)")),
                    QStringLiteral("Deck %1")},
            // LateNight's 2-deck mixer strips.
            {QRegularExpression(QStringLiteral("^MixerChannel_2Decks_Left$")),
                    QStringLiteral("Deck 1")},
            {QRegularExpression(QStringLiteral("^MixerChannel_2Decks_Right$")),
                    QStringLiteral("Deck 2")},
            {QRegularExpression(QStringLiteral("^VuMeterChannel(\\d)$")), QStringLiteral("Deck %1")},
            // Tango.
            {QRegularExpression(QStringLiteral("^(?:VUMeterDeck|RateContainer|StereoVUMeter)(\\d)$")),
                    QStringLiteral("Deck %1")},
            {QRegularExpression(QStringLiteral("^PreviewDeck$")), QStringLiteral("Preview deck")},
            {QRegularExpression(QStringLiteral("^MainControls$")), QStringLiteral("Main")},
            {QRegularExpression(QStringLiteral("^FxMainToggles$")), QStringLiteral("Main")}, // Tango
            {QRegularExpression(QStringLiteral("^OrientationButtonDeck(\\d)$")), QStringLiteral("Deck %1")}, // Deere
            {QRegularExpression(QStringLiteral("^HeadphoneControls$")),
                    QStringLiteral("Headphone")},
    };
    return patterns;
}

// Mixer strips whose own names carry no deck number. Returns the deck, or 0.
int mixerStripDeck(const QWidget* pWidget, const QWidget* pStrip) {
    const QString name = pStrip->objectName();
    if (name == QLatin1String("MixerChannel_2Decks")) {
        // LateNight has one such container per side (channel_left.xml and
        // channel_right.xml), each holding the side's knobs in
        // "MixerChannel_2Decks_Left/_Right" plus its volume/gain column. The
        // column sits on the inner side, so geometry would be misleading.
        if (pStrip->findChild<QWidget*>(QStringLiteral("MixerChannel_2Decks_Left"))) {
            return 1;
        }
        if (pStrip->findChild<QWidget*>(QStringLiteral("MixerChannel_2Decks_Right"))) {
            return 2;
        }
        return 0;
    }
    if (name == QLatin1String("Waveform")) {
        // LateNight waveform: "Waveform" holds "WaveformBox<N>" and the
        // deck's beatgrid controls side by side.
        static const QRegularExpression boxRe(QStringLiteral("^WaveformBox(\\d)$"));
        const auto children = pStrip->findChildren<QWidget*>();
        for (const QWidget* pChild : children) {
            const auto match = boxRe.match(pChild->objectName());
            if (match.hasMatch()) {
                return match.captured(1).toInt();
            }
        }
        return 0;
    }
    if (name == QLatin1String("CrossfaderButtonContainer_Deck")) {
        // 2-deck mixer: one orientation group per deck, left to right. (In the
        // 4-deck layout it sits inside MixerChannel_4Decks, handled below.)
        for (const QWidget* w = pStrip->parentWidget(); w; w = w->parentWidget()) {
            if (w->objectName().startsWith(QLatin1String("MixerChannel_4Decks"))) {
                return 0;
            }
            if (w->objectName() == QLatin1String("MixerDecks")) {
                QList<const QWidget*> groups;
                const auto all = w->findChildren<QWidget*>(name);
                for (const QWidget* pGroup : all) {
                    if (pGroup->isVisible()) {
                        groups.append(pGroup);
                    }
                }
                std::sort(groups.begin(), groups.end(), [](const QWidget* a, const QWidget* b) {
                    return a->mapToGlobal(QPoint()).x() < b->mapToGlobal(QPoint()).x();
                });
                return groups.indexOf(pStrip) + 1;
            }
        }
        return 0;
    }
    if (name.startsWith(QLatin1String("MixerChannel_4Decks"))) {
        // The strip contains "VuMeterChannel<N>".
        static const QRegularExpression vuRe(QStringLiteral("^VuMeterChannel(\\d)$"));
        const auto children = pStrip->findChildren<QWidget*>();
        for (const QWidget* pChild : children) {
            const auto match = vuRe.match(pChild->objectName());
            if (match.hasMatch()) {
                return match.captured(1).toInt();
            }
        }
    }
    return 0;
}

// Mixer widgets in rows shared by all channels (e.g. LateNight's headphone
// buttons) belong to the channel whose VU meter ("VuMeterChannel<N>") is
// horizontally closest, within the nearest ancestor containing such meters.
// Stops at "MixerDecks" so non-mixer widgets aren't matched to a channel.
int nearestVuMeterDeck(const QWidget* pWidget) {
    static const QRegularExpression vuRe(QStringLiteral("^VuMeterChannel(\\d)$"));
    const int x = pWidget->mapToGlobal(pWidget->rect().center()).x();
    for (const QWidget* w = pWidget->parentWidget(); w; w = w->parentWidget()) {
        int bestDeck = 0;
        int bestDistance = INT_MAX;
        int secondDistance = INT_MAX;
        const auto children = w->findChildren<QWidget*>();
        for (const QWidget* pChild : children) {
            const auto match = vuRe.match(pChild->objectName());
            if (!match.hasMatch() || !pChild->isVisible()) {
                continue;
            }
            const int deck = match.captured(1).toInt();
            if (deck == bestDeck) {
                continue; // nested widgets share the name
            }
            const int distance =
                    qAbs(pChild->mapToGlobal(pChild->rect().center()).x() - x);
            if (distance < bestDistance) {
                secondDistance = bestDistance;
                bestDistance = distance;
                bestDeck = deck;
            } else if (distance < secondDistance) {
                secondDistance = distance;
            }
        }
        if (bestDeck) {
            // Only when clearly closer to one channel: the centered crossfader
            // must not be attributed to a deck.
            const bool clear = secondDistance == INT_MAX || bestDistance * 2 < secondDistance;
            return clear ? bestDeck : 0;
        }
        if (w->objectName() == QLatin1String("MixerDecks")) {
            break;
        }
    }
    return 0;
}

// LateNight's mic/aux units carry no number in their names; their caption
// label ("Mic 1", "Aux 2") does.
QString micAuxUnitName(const QWidget* pUnit) {
    const auto labels = pUnit->findChildren<QLabel*>();
    for (const QLabel* pLabel : labels) {
        QString text = pLabel->text().trimmed();
        if (pLabel->objectName().startsWith(QLatin1String("MicAuxLabel")) && !text.isEmpty()) {
            text[0] = text[0].toUpper(); // "mic 3" -> "Mic 3"
            // The first input's group has no number ([Microphone]), and some
            // skins caption it just "Mic".
            static const QRegularExpression digit(QStringLiteral("\\d"));
            if (!text.contains(digit)) {
                text += QStringLiteral(" 1");
            }
            return text;
        }
    }
    return QString();
}

// Skin object names as words, for widgets without a tooltip:
// "PlayIndicator" -> "Play indicator", "Deck_Eject" -> "Deck eject".
QString wordsFromName(const QString& objectName) {
    QString words;
    for (int i = 0; i < objectName.size(); ++i) {
        const QChar c = objectName.at(i);
        if (c == QLatin1Char('_')) {
            words += QLatin1Char(' ');
            continue;
        }
        const bool wordStart = c.isUpper() && i > 0 && objectName.at(i - 1).isLower();
        if (wordStart) {
            words += QLatin1Char(' ');
        }
        words += words.isEmpty() ? c.toUpper() : (wordStart ? c.toLower() : c);
    }
    return words.simplified();
}

// Reading order: rows top to bottom (overlapping by more than half the
// height counts as one row), then left to right.
bool readingOrder(const QWidget* a, const QWidget* b) {
    const QPoint pa = a->mapToGlobal(QPoint());
    const QPoint pb = b->mapToGlobal(QPoint());
    if (qAbs(pa.y() - pb.y()) > a->height() / 2) {
        return pa.y() < pb.y();
    }
    return pa.x() < pb.x();
}

// 1-based reading-order position of a widget among the visible widgets in
// `pScope` that look the same (class and object name), 0 if it is alone.
int positionAmongTwins(const QWidget* pWidget, const QWidget* pScope) {
    QList<const QWidget*> twins;
    const auto children = pScope->findChildren<QWidget*>(pWidget->objectName());
    for (const QWidget* pChild : children) {
        if (pChild->isVisible() &&
                qstrcmp(pChild->metaObject()->className(), pWidget->metaObject()->className()) == 0) {
            twins.append(pChild);
        }
    }
    if (twins.size() < 2) {
        return 0;
    }
    std::sort(twins.begin(), twins.end(), readingOrder);
    return twins.indexOf(pWidget) + 1;
}

// Tango's effect units ("FxUnitLeft", "FxUnitRight", "FxUnitMini") carry no
// number in their names; their caption ("FX 1") does.
const QRegularExpression& captionUnitRe() {
    static const QRegularExpression re(QStringLiteral("^FxUnit(?:Left|Right|Mini)$"));
    return re;
}

int effectUnitFromCaption(const QWidget* pUnit) {
    const auto labels = pUnit->findChildren<QLabel*>(QStringLiteral("FxUnitLabel"));
    static const QRegularExpression digits(QStringLiteral("(\\d+)"));
    for (const QLabel* pLabel : labels) {
        const auto match = digits.match(pLabel->text());
        if (match.hasMatch()) {
            return match.captured(1).toInt();
        }
    }
    return 0;
}

// LateNight's small sampler rows ("SamplerMini") inside "Samplers_1-8" /
// "Samplers_9-16": numbered by reading order from the bank's first number.
int miniSamplerNumber(const QWidget* pMini) {
    static const QRegularExpression bankRe(QStringLiteral("^Samplers_(\\d+)-"));
    for (const QWidget* w = pMini->parentWidget(); w; w = w->parentWidget()) {
        const auto match = bankRe.match(w->objectName());
        if (!match.hasMatch()) {
            continue;
        }
        QList<const QWidget*> minis;
        const auto children = w->findChildren<QWidget*>(QStringLiteral("SamplerMini"));
        for (const QWidget* pChild : children) {
            if (pChild->isVisible()) {
                minis.append(pChild);
            }
        }
        std::sort(minis.begin(), minis.end(), readingOrder);
        const int index = minis.indexOf(pMini);
        return index < 0 ? 0 : match.captured(1).toInt() + index;
    }
    return 0;
}

// LateNight draws a deck's crossfader orientation as three icon buttons
// ("CrossfaderButton") that share one tooltip: "left", "center" or "right"
// by position, so they get distinct names.
QString orientationIconPosition(const QWidget* pWidget) {
    if (pWidget->objectName() != QLatin1String("CrossfaderButton")) {
        return QString();
    }
    for (const QWidget* w = pWidget->parentWidget(); w; w = w->parentWidget()) {
        if (w->objectName() != QLatin1String("CrossfaderButtonContainer_Deck")) {
            continue;
        }
        QList<const QWidget*> icons;
        const auto children = w->findChildren<QWidget*>(QStringLiteral("CrossfaderButton"));
        for (const QWidget* pChild : children) {
            icons.append(pChild);
        }
        std::sort(icons.begin(), icons.end(), [](const QWidget* a, const QWidget* b) {
            return a->mapToGlobal(QPoint()).x() < b->mapToGlobal(QPoint()).x();
        });
        static const char* const kPositions[] = {"left", "center", "right"};
        const int index = icons.indexOf(pWidget);
        return index >= 0 && index < 3 ? QString::fromLatin1(kPositions[index]) : QString();
    }
    return QString();
}

// 1-based position of a hotcue button among the visible hotcue buttons of its
// deck, in reading order. WHotcueButton keeps its number private.
int hotcueNumber(const QWidget* pButton) {
    const QWidget* pScope = pButton->parentWidget();
    static const QRegularExpression deckRe(QStringLiteral("^Deck[A-Za-z]*?(\\d{1,2})(?:_|$)"));
    for (const QWidget* w = pScope; w; w = w->parentWidget()) {
        if (deckRe.match(w->objectName()).hasMatch()) {
            pScope = w;
            break;
        }
    }
    if (!pScope) {
        return 0;
    }
    QList<const QWidget*> buttons;
    const auto children = pScope->findChildren<QWidget*>();
    for (const QWidget* pChild : children) {
        if (pChild->inherits("WHotcueButton") && pChild->isVisible()) {
            buttons.append(pChild);
        }
    }
    std::sort(buttons.begin(), buttons.end(), readingOrder);
    return buttons.indexOf(pButton) + 1;
}

// Skin-independent fallback: the nearest ancestor whose subtree holds numbered
// unit markers ("Sampler3_Play_Cover", "VUMeterDeck2"...) of exactly one unit.
// Skins build every deck/sampler from one template, so a container without a
// number of its own (Tango's "SamplerDeck", "MixerChannelLeft" for decks 1
// and 3) usually holds some child that has one. Markers of two units mean the
// walk left the unit.
constexpr int kMaxMarkerScope = 600; // widgets; beyond this it's the whole skin

QString subtreeMarkerUnit(const QWidget* pWidget) {
    for (const QWidget* w = pWidget->parentWidget(); w && !w->isWindow(); w = w->parentWidget()) {
        const auto children = w->findChildren<QWidget*>();
        if (children.size() > kMaxMarkerScope) {
            break;
        }
        QString unit;
        for (const QWidget* pChild : children) {
            const QString name = pChild->objectName();
            if (name.isEmpty()) {
                continue;
            }
            for (const UnitPattern& pattern : unitPatterns()) {
                if (pattern.regex.captureCount() == 0) {
                    continue; // fixed names ("PreviewDeck") aren't markers
                }
                const auto match = pattern.regex.match(name);
                if (!match.hasMatch()) {
                    continue;
                }
                QString label = pattern.label;
                for (int i = 1; i <= match.lastCapturedIndex(); ++i) {
                    label = label.arg(match.captured(i));
                }
                if (!unit.isEmpty() && label != unit) {
                    return QString();
                }
                unit = label;
                break;
            }
        }
        if (!unit.isEmpty()) {
            return unit;
        }
    }
    return QString();
}

int deckNumberOf(const QWidget* pWidget) {
    static const QRegularExpression deckRe(QStringLiteral("^Deck[A-Za-z]*?(\\d{1,2})(?:_|$)"));
    for (const QWidget* w = pWidget; w; w = w->parentWidget()) {
        const auto match = deckRe.match(w->objectName());
        if (match.hasMatch()) {
            return match.captured(1).toInt();
        }
    }
    return 0;
}

QString classChain(const QObject* pObject) {
    QStringList names;
    for (const QMetaObject* mo = pObject->metaObject(); mo; mo = mo->superClass()) {
        const QString name = QString::fromLatin1(mo->className());
        names << name;
        if (name == QLatin1String("QWidget")) {
            break;
        }
    }
    return names.join(QStringLiteral(" > "));
}

bool isMixxxWidget(const QObject* pObject) {
    // Mixxx widget classes are W-prefixed (WWidget, WLabel, WPushButton...).
    const char* name = pObject->metaObject()->className();
    return name[0] == 'W' && name[1] >= 'A' && name[1] <= 'Z';
}

// Effect unit assignment buttons that Tango and Deere don't number: one per
// effect unit, in unit order.
bool isUnnumberedAssignButton(const QWidget* pWidget) {
    const QString name = pWidget->objectName();
    return name == QLatin1String("FxAssignButton") || name == QLatin1String("FxMainButton") ||
            name == QLatin1String("FxAssignmentButton");
}

} // namespace

// The unit an assignment button stands for: its position among its twins in
// the widest container that still belongs to the same deck/output ("Deck 1",
// "Main"), or among the nearest twins if it has no such context.
static int assignButtonUnit(const QWidget* pWidget) {
    const QString context = unitContext(pWidget);
    const QWidget* pScope = nullptr;
    for (const QWidget* w = pWidget->parentWidget(); w && !w->isWindow(); w = w->parentWidget()) {
        if (context.isEmpty()) {
            if (w->findChildren<QWidget*>(pWidget->objectName()).size() >= 2) {
                pScope = w;
                break;
            }
        } else if (unitContext(w) == context) {
            pScope = w;
        } else {
            break;
        }
    }
    return pScope ? positionAmongTwins(pWidget, pScope) : 0;
}

QString unitContext(const QWidget* pWidget) {
    for (const QWidget* w = pWidget; w; w = w->parentWidget()) {
        const QString name = w->objectName();
        if (name.isEmpty()) {
            continue;
        }
        // Configured inputs live in "MicAuxUnit", unconfigured ones in "MicAuxAddFrame".
        // Deere: "MicAuxContainer".
        if (name == QLatin1String("MicAuxUnit") || name == QLatin1String("MicAuxAddFrame") ||
                name == QLatin1String("MicAuxContainer")) {
            const QString unit = micAuxUnitName(w);
            if (!unit.isEmpty()) {
                return unit;
            }
        } else if (name == QLatin1String("SamplerMini")) {
            if (const int number = miniSamplerNumber(w)) {
                return QStringLiteral("Sampler %1").arg(number);
            }
        } else if (name == QLatin1String("MicUnit") || name == QLatin1String("AuxUnit")) {
            // Tango: the caption "MicUnitLabel"/"AuxUnitLabel" holds the number.
            const QLabel* pCaption = w->findChild<QLabel*>(name + QStringLiteral("Label"));
            static const QRegularExpression digits(QStringLiteral("(\\d+)"));
            const auto match = digits.match(pCaption ? pCaption->text() : QString());
            if (match.hasMatch()) {
                return (name.startsWith(QLatin1String("Mic")) ? QStringLiteral("Mic %1")
                                                               : QStringLiteral("Aux %1"))
                        .arg(match.captured(1));
            }
        } else if (name == QLatin1String("DeckMixer") || name == QLatin1String("Sampler")) {
            // Deere: one unnumbered template per mixer strip / sampler, in
            // deck/sampler order on screen.
            if (const int number = positionAmongTwins(w, w->window())) {
                return (name == QLatin1String("Sampler") ? QStringLiteral("Sampler %1")
                                                         : QStringLiteral("Deck %1"))
                        .arg(number);
            }
        } else if (captionUnitRe().match(name).hasMatch()) {
            if (const int unit = effectUnitFromCaption(w)) {
                // Per-slot controls repeat once per slot: number them.
                const int slot = positionAmongTwins(pWidget, w);
                return slot ? QStringLiteral("Effect unit %1 slot %2").arg(unit).arg(slot)
                            : QStringLiteral("Effect unit %1").arg(unit);
            }
        }
        for (const UnitPattern& pattern : unitPatterns()) {
            const auto match = pattern.regex.match(name);
            if (match.hasMatch()) {
                QString label = pattern.label;
                for (int i = 1; i <= match.lastCapturedIndex(); ++i) {
                    label = label.arg(match.captured(i));
                }
                // A whole effect unit: controls repeated per slot (effect
                // chooser, enable button) are numbered by position.
                if (label.startsWith(QLatin1String("Effect unit")) &&
                        !label.contains(QLatin1String("slot")) && pWidget != w) {
                    if (const int slot = positionAmongTwins(pWidget, w)) {
                        label += QStringLiteral(" slot %1").arg(slot);
                    }
                }
                return label;
            }
        }
        if (const int deck = mixerStripDeck(pWidget, w)) {
            return QStringLiteral("Deck %1").arg(deck);
        }
    }
    for (const QWidget* w = pWidget->parentWidget(); w; w = w->parentWidget()) {
        if (w->objectName() == QLatin1String("MixerDecks")) {
            if (const int deck = nearestVuMeterDeck(pWidget)) {
                return QStringLiteral("Deck %1").arg(deck);
            }
            return QString();
        }
    }
    return subtreeMarkerUnit(pWidget);
}

QString tooltipTitle(const QWidget* pWidget) {
    const QString tip = pWidget->toolTip();
    if (tip.isEmpty()) {
        return QString();
    }
    // Tooltips may be rich text in some places; keep it plain.
    QString first = tip.section(QLatin1Char('\n'), 0, 0).trimmed();
    first.remove(QRegularExpression(QStringLiteral("<[^>]*>")));
    return first;
}

QString describe(const QWidget* pWidget) {
    QString title = tooltipTitle(pWidget);
    if (title.isEmpty()) {
        title = wordsFromName(pWidget->objectName());
    }
    if (title.isEmpty()) {
        title = QString::fromLatin1(pWidget->metaObject()->className());
    }
    // Numbered siblings that share one tooltip ("Hotcue", "Assign Effect Unit").
    static const QRegularExpression fxAssignRe(QStringLiteral("^FxAssignButton(\\d+)$"));
    if (pWidget->inherits("WHotcueButton")) {
        if (const int number = hotcueNumber(pWidget)) {
            title += QLatin1Char(' ') + QString::number(number);
        }
    } else if (const auto match = fxAssignRe.match(pWidget->objectName()); match.hasMatch()) {
        title += QLatin1Char(' ') + match.captured(1);
    } else if (isUnnumberedAssignButton(pWidget)) {
        if (const int unit = assignButtonUnit(pWidget)) {
            title += QLatin1Char(' ') + QString::number(unit);
        }
    } else if (const QString position = orientationIconPosition(pWidget); !position.isEmpty()) {
        title += QLatin1Char(' ') + position;
    } else if (!title.contains(QLatin1String("up"), Qt::CaseInsensitive) &&
            !title.contains(QLatin1String("down"), Qt::CaseInsensitive)) {
        // Pairs like KeyUp/KeyDown share the tooltip ("Pitch Control").
        if (pWidget->objectName().endsWith(QLatin1String("Up"))) {
            title += QStringLiteral(" up");
        } else if (pWidget->objectName().endsWith(QLatin1String("Down"))) {
            title += QStringLiteral(" down");
        }
    }
    const QString context = unitContext(pWidget);
    // Avoid "Main Main Output Gain" / "Headphone Headphone Gain".
    if (context.isEmpty() || title.startsWith(context, Qt::CaseInsensitive)) {
        return title;
    }
    return context + QLatin1Char(' ') + title;
}

QJsonArray deckTrackLabels(int deck) {
    QJsonArray result;
    QSet<QString> seenLabels;
    const auto widgets = QApplication::allWidgets();
    for (QWidget* pWidget : widgets) {
        if (!pWidget->inherits("WTrackProperty") || !pWidget->isVisible()) {
            continue;
        }
        if (deckNumberOf(pWidget) != deck) {
            continue;
        }
        const auto* pLabel = qobject_cast<QLabel*>(pWidget);
        if (!pLabel) {
            continue;
        }
        const QString text = pLabel->text().trimmed();
        const QString label = tooltipTitle(pWidget);
        if (text.isEmpty() || seenLabels.contains(label)) {
            continue;
        }
        seenLabels.insert(label);
        QJsonObject entry;
        entry.insert(QStringLiteral("label"), label);
        entry.insert(QStringLiteral("text"), text);
        result.append(entry);
    }
    return result;
}

int visibleEffectIndex(const QString& effectId) {
    const auto widgets = QApplication::allWidgets();
    for (QWidget* pWidget : widgets) {
        if (!pWidget->inherits("WEffectSelector")) {
            continue;
        }
        const auto* pCombo = qobject_cast<const QComboBox*>(pWidget);
        if (!pCombo) {
            continue;
        }
        // Item 0 is "no effect"; item i is visible effect i (1-based), the
        // same numbering loaded_effect uses.
        // Item data is EffectManifest::uniqueId(): "<id> <backend>", e.g.
        // "org.mixxx.effects.metronome Built-In".
        for (int i = 1; i < pCombo->count(); ++i) {
            const QString uniqueId = pCombo->itemData(i).toString();
            if (uniqueId.section(QLatin1Char(' '), 0, 0).compare(effectId, Qt::CaseInsensitive) ==
                    0) {
                return i;
            }
        }
        return 0; // all selectors list the same effects
    }
    return 0;
}

QString visibleEffectName(int index) {
    const auto widgets = QApplication::allWidgets();
    for (QWidget* pWidget : widgets) {
        const auto* pCombo = qobject_cast<const QComboBox*>(pWidget);
        if (pCombo && pWidget->inherits("WEffectSelector")) {
            return index > 0 && index < pCombo->count() ? pCombo->itemText(index) : QString();
        }
    }
    return QString();
}

QJsonObject selectedTrack() {
    // Mixxx's TrackModel::kHeaderNameRole: the column's database name.
    constexpr int kHeaderNameRole = Qt::UserRole + 1;
    QAbstractItemView* pView = nullptr;
    const auto widgets = QApplication::allWidgets();
    for (QWidget* pWidget : widgets) {
        auto* pCandidate = qobject_cast<QAbstractItemView*>(pWidget);
        if (!pCandidate || !pWidget->inherits("WTrackTableView") || !pWidget->isVisible()) {
            continue;
        }
        if (!pView || pCandidate->hasFocus()) {
            pView = pCandidate;
        }
    }
    if (!pView || !pView->model()) {
        return QJsonObject();
    }
    const QAbstractItemModel* pModel = pView->model();
    QModelIndex current = pView->currentIndex();
    if (!current.isValid() && pView->selectionModel()) {
        const auto rows = pView->selectionModel()->selectedRows();
        if (!rows.isEmpty()) {
            current = rows.first();
        }
    }
    if (!current.isValid()) {
        return QJsonObject();
    }
    QJsonObject fields;
    for (int column = 0; column < pModel->columnCount(); ++column) {
        const QString id = pModel->headerData(column, Qt::Horizontal, kHeaderNameRole).toString();
        if (id.isEmpty()) {
            continue;
        }
        const QString text =
                pModel->data(pModel->index(current.row(), column), Qt::DisplayRole).toString();
        if (!text.isEmpty()) {
            fields.insert(id, text);
        }
    }
    QJsonObject result;
    result.insert(QStringLiteral("fields"), fields);
    result.insert(QStringLiteral("row"), current.row() + 1);
    result.insert(QStringLiteral("rows"), pModel->rowCount());
    // What Mixxx's "add to Auto DJ" works on; the current row can exist
    // without a selection.
    result.insert(QStringLiteral("selected"),
            pView->selectionModel() ? pView->selectionModel()->selectedRows().size() : 0);
    return result;
}

int dumpWidgets() {
    int count = 0;
    const auto widgets = QApplication::allWidgets();
    log(QStringLiteral("--- widget dump begin"));
    for (QWidget* pWidget : widgets) {
        if (!isMixxxWidget(pWidget)) {
            continue;
        }
        ++count;
        QString line = classChain(pWidget) + QStringLiteral(" | name=") +
                pWidget->objectName() + QStringLiteral(" | unit=") + unitContext(pWidget) +
                QStringLiteral(" | tip=") + tooltipTitle(pWidget) +
                QStringLiteral(" | described=") + describe(pWidget) +
                QStringLiteral(" | visible=") +
                (pWidget->isVisible() ? QStringLiteral("1") : QStringLiteral("0"));
        const QVariant value = pWidget->property("value");
        if (value.isValid()) {
            line += QStringLiteral(" | value=") + QString::number(value.toDouble());
        }
        if (const auto* pLabel = qobject_cast<QLabel*>(pWidget)) {
            line += QStringLiteral(" | text=") + pLabel->text();
        }
        QStringList path;
        for (const QWidget* w = pWidget->parentWidget(); w; w = w->parentWidget()) {
            if (!w->objectName().isEmpty()) {
                path.prepend(w->objectName());
            }
        }
        line += QStringLiteral(" | path=") + path.join(QLatin1Char('/'));
        log(line);
    }
    log(QStringLiteral("--- widget dump end (%1 widgets)").arg(count));
    return count;
}

} // namespace mixxxaccess
