#include "formlabels.h"

#include <algorithm>

#include <QAbstractButton>
#include <QAbstractItemView>
#include <QAbstractSlider>
#include <QAbstractSpinBox>
#include <QAccessible>
#include <QApplication>
#include <QBoxLayout>
#include <QColor>
#include <QComboBox>
#include <QFormLayout>
#include <QGridLayout>
#include <QGroupBox>
#include <QJsonObject>
#include <QLabel>
#include <QLineEdit>
#include <QRegularExpression>
#include <QTabWidget>
#include <QWidget>

namespace mixxxaccess {

namespace {

// The name we set last, so a later pass can tell it from a name Mixxx set.
const char kAutoNameProperty[] = "mixxxaccessAutoName";

// Input widgets without text of their own. Mixxx's skin widgets (W...) are
// named elsewhere.
bool needsLabel(const QWidget* pWidget) {
    // Combo box popups are announced through their combo box.
    if (pWidget->metaObject()->className()[0] == 'W' || pWidget->inherits("QComboBoxListView")) {
        return false;
    }
    if (qobject_cast<const QLineEdit*>(pWidget)) {
        // The edit inside a combo box or spin box is named by its owner.
        const QWidget* pParent = pWidget->parentWidget();
        return !qobject_cast<const QComboBox*>(pParent) &&
                !qobject_cast<const QAbstractSpinBox*>(pParent);
    }
    return qobject_cast<const QComboBox*>(pWidget) ||
            qobject_cast<const QAbstractSpinBox*>(pWidget) ||
            (qobject_cast<const QAbstractSlider*>(pWidget) && !pWidget->inherits("QScrollBar")) ||
            qobject_cast<const QAbstractItemView*>(pWidget);
}

QString cleanLabel(QString text) {
    if (Qt::mightBeRichText(text)) {
        // Mixxx's "(?)" links to the manual are no part of the name.
        static const QRegularExpression helpLink(
                QStringLiteral("<a\\b[^>]*>\\s*\\(\\?\\)\\s*</a>"));
        text.remove(helpLink);
        text.replace(QRegularExpression(QStringLiteral("<[^>]*>")), QStringLiteral(" "));
        text.replace(QStringLiteral("&lt;"), QStringLiteral("<"));
        text.replace(QStringLiteral("&gt;"), QStringLiteral(">"));
        text.replace(QStringLiteral("&quot;"), QStringLiteral("\""));
        text.replace(QStringLiteral("&nbsp;"), QStringLiteral(" "));
        text.replace(QStringLiteral("&amp;"), QStringLiteral("&"));
    } else {
        // Mnemonic markers: "&Device" -> "Device", "&&" -> "&".
        text.replace(QRegularExpression(QStringLiteral("&(.)")), QStringLiteral("\\1"));
    }
    text = text.simplified();
    while (text.endsWith(QLatin1Char(':'))) {
        text.chop(1);
    }
    return text.trimmed();
}

QString labelText(const QWidget* pWidget) {
    const auto* pLabel = qobject_cast<const QLabel*>(pWidget);
    if (!pLabel || pLabel->isHidden()) {
        return QString();
    }
    return cleanLabel(pLabel->text());
}

// The innermost layout under `pLayout` that directly holds `pWidget`.
QLayout* layoutHolding(QLayout* pLayout, const QWidget* pWidget, int* pIndex) {
    if (!pLayout) {
        return nullptr;
    }
    const int index = pLayout->indexOf(const_cast<QWidget*>(pWidget));
    if (index >= 0) {
        *pIndex = index;
        return pLayout;
    }
    for (int i = 0; i < pLayout->count(); ++i) {
        if (QLayout* pFound = layoutHolding(pLayout->itemAt(i)->layout(), pWidget, pIndex)) {
            return pFound;
        }
    }
    return nullptr;
}

// "deviceComboBox" -> "device", "mainDelaySpinBox" -> "main delay".
QString wordsFromObjectName(const QString& objectName) {
    static const QRegularExpression suffix(QStringLiteral(
            "(ComboBox|SpinBox|DoubleSpinBox|LineEdit|Edit|Slider|Combo|Spin|Box)\\d*$"));
    QString base = objectName;
    base.remove(suffix);
    if (base.isEmpty() || base.startsWith(QLatin1String("qt_"))) {
        return QString();
    }
    QString words;
    for (const QChar c : base) {
        if (c.isUpper() && !words.isEmpty()) {
            words += QLatin1Char(' ');
        }
        words += c == QLatin1Char('_') ? QLatin1Char(' ') : c.toLower();
    }
    return words.simplified();
}

// What labelInLayout() found.
struct FoundLabel {
    QString text;
    QLabel* pLabel = nullptr;
    // A field between the label and ours, which the label may name instead.
    const QWidget* pSharedWith = nullptr;
    // Column header of a grid row with several fields ("Quick Effect").
    QString header;
};

int fieldsInGridRow(QGridLayout* pGrid, int row) {
    int fields = 0;
    for (int c = 0; c < pGrid->columnCount(); ++c) {
        QLayoutItem* pItem = pGrid->itemAtPosition(row, c);
        if (!pItem || !pItem->widget() || !needsLabel(pItem->widget())) {
            continue;
        }
        int r, column, rs, cs;
        pGrid->getItemPosition(pGrid->indexOf(pItem->widget()), &r, &column, &rs, &cs);
        if (column == c) { // count spanning widgets once
            ++fields;
        }
    }
    return fields;
}

FoundLabel labelInLayout(const QWidget* pWidget) {
    FoundLabel found;
    const QWidget* pParent = pWidget->parentWidget();
    if (!pParent) {
        return found;
    }
    int index = -1;
    QLayout* pLayout = layoutHolding(pParent->layout(), pWidget, &index);
    if (!pLayout) {
        return found;
    }
    auto take = [&found](QWidget* pCandidate) {
        found.text = labelText(pCandidate);
        if (!found.text.isEmpty()) {
            found.pLabel = static_cast<QLabel*>(pCandidate);
        }
        return !found.text.isEmpty();
    };
    if (auto* pForm = qobject_cast<QFormLayout*>(pLayout)) {
        take(pForm->labelForField(const_cast<QWidget*>(pWidget)));
        return found;
    }
    if (auto* pGrid = qobject_cast<QGridLayout*>(pLayout)) {
        int row, column, rowSpan, columnSpan;
        pGrid->getItemPosition(index, &row, &column, &rowSpan, &columnSpan);
        // The nearest label to the left in the row, past other fields (a
        // slider and its spin box share one label).
        for (int c = column - 1; c >= 0; --c) {
            QLayoutItem* pItem = pGrid->itemAtPosition(row, c);
            if (!pItem || !pItem->widget()) {
                continue;
            }
            if (take(pItem->widget())) {
                break;
            }
            if (needsLabel(pItem->widget()) && !found.pSharedWith) {
                found.pSharedWith = pItem->widget();
            }
        }
        if (found.pLabel) {
            // Rows of several fields under column headers (Mixer page:
            // "Deck 1" | EQ chooser | quick effect chooser).
            QLayoutItem* pTop = pGrid->itemAtPosition(0, column);
            if (row > 0 && pTop && pTop->widget() && fieldsInGridRow(pGrid, row) > 1) {
                int r, c, rs, cs;
                pGrid->getItemPosition(pGrid->indexOf(pTop->widget()), &r, &c, &rs, &cs);
                if (c == column && cs == 1) {
                    found.header = labelText(pTop->widget());
                }
            }
            return found;
        }
        // A label in the row above, spanning this column ("Label" over field).
        if (row > 0) {
            QLayoutItem* pAbove = pGrid->itemAtPosition(row - 1, column);
            if (pAbove && pAbove->widget() && qobject_cast<QLabel*>(pAbove->widget())) {
                int r, c, rs, cs;
                pGrid->getItemPosition(pGrid->indexOf(pAbove->widget()), &r, &c, &rs, &cs);
                if (cs >= columnSpan) {
                    take(pAbove->widget());
                }
            }
        }
        return found;
    }
    if (auto* pBox = qobject_cast<QBoxLayout*>(pLayout)) {
        const bool horizontal = pBox->direction() == QBoxLayout::LeftToRight ||
                pBox->direction() == QBoxLayout::RightToLeft;
        if (horizontal) {
            for (int i = index - 1; i >= 0; --i) {
                QWidget* pItemWidget = pBox->itemAt(i)->widget();
                if (!pItemWidget) {
                    continue;
                }
                if (take(pItemWidget)) {
                    break;
                }
                if (needsLabel(pItemWidget) && !found.pSharedWith) {
                    found.pSharedWith = pItemWidget;
                }
            }
        } else if (index > 0 && pBox->itemAt(index - 1)->widget()) {
            // Label stacked directly above the field.
            take(pBox->itemAt(index - 1)->widget());
        }
    }
    return found;
}

// The text of a button right after the field in its row ("Search").
QString followingButtonText(const QWidget* pWidget) {
    const QWidget* pParent = pWidget->parentWidget();
    int index = -1;
    auto* pBox = pParent
            ? qobject_cast<QBoxLayout*>(layoutHolding(pParent->layout(), pWidget, &index))
            : nullptr;
    if (!pBox || index + 1 >= pBox->count()) {
        return QString();
    }
    const auto* pButton = qobject_cast<const QAbstractButton*>(pBox->itemAt(index + 1)->widget());
    return pButton ? cleanLabel(pButton->text()) : QString();
}

// Title of the tab page holding the widget. With `onlyOfItsKind`, only if
// the widget is the one widget of its class there ("Input Mappings" for the
// mapping table).
QString tabTitle(const QWidget* pWidget, bool onlyOfItsKind) {
    for (const QWidget* pPage = pWidget->parentWidget(); pPage && !pPage->isWindow();
            pPage = pPage->parentWidget()) {
        const QWidget* pStack = pPage->parentWidget();
        const auto* pTabs = pStack ? qobject_cast<const QTabWidget*>(pStack->parentWidget()) : nullptr;
        const int tab = pTabs ? pTabs->indexOf(const_cast<QWidget*>(pPage)) : -1;
        if (tab < 0) {
            continue;
        }
        if (onlyOfItsKind) {
            const char* kind = pWidget->metaObject()->className();
            const QList<QWidget*> widgets = pPage->findChildren<QWidget*>();
            const auto same = std::count_if(widgets.begin(), widgets.end(), [kind](const QWidget* w) {
                return qstrcmp(w->metaObject()->className(), kind) == 0;
            });
            if (same != 1) {
                return QString();
            }
        }
        return cleanLabel(pTabs->tabText(tab));
    }
    return QString();
}

// Sets a name we derived, unless Mixxx named the widget itself.
void setAutoName(QWidget* pWidget, const QString& name) {
    const QString current = pWidget->accessibleName();
    if (name.isEmpty() || name == current ||
            (!current.isEmpty() && current != pWidget->property(kAutoNameProperty).toString())) {
        return;
    }
    pWidget->setAccessibleName(name);
    pWidget->setProperty(kAutoNameProperty, name);
}

// Rough name of a color swatch (Mixxx's cue color buttons only have "#rrggbb").
QString colorName(const QColor& color) {
    const float value = color.valueF();
    const float saturation = color.hsvSaturationF();
    if (value < 0.2f) {
        return QStringLiteral("Black");
    }
    if (saturation < 0.15f) {
        return value > 0.85f ? QStringLiteral("White") : QStringLiteral("Grey");
    }
    const int hue = color.hsvHue();
    if (hue < 15 || hue >= 335) {
        return QStringLiteral("Red");
    }
    if (hue < 40) {
        return value < 0.6f ? QStringLiteral("Brown") : QStringLiteral("Orange");
    }
    if (hue < 70) {
        return QStringLiteral("Yellow");
    }
    if (hue < 165) {
        return QStringLiteral("Green");
    }
    if (hue < 200) {
        return QStringLiteral("Cyan");
    }
    if (hue < 255) {
        return QStringLiteral("Blue");
    }
    if (hue < 305) {
        return QStringLiteral("Purple");
    }
    return QStringLiteral("Pink");
}

// Buttons showing only a color or an icon: their tooltip says what they are.
void nameFromToolTip(QAbstractButton* pButton) {
    // Color buttons show "#rrggbb" as text or tooltip.
    QString name = pButton->text().isEmpty()
            ? cleanLabel(pButton->toolTip().section(QLatin1Char('\n'), 0, 0))
            : pButton->text();
    if (name.startsWith(QLatin1Char('#')) && QColor::isValidColorName(name)) {
        name = colorName(QColor::fromString(name)) + QLatin1Char(' ') + name; // "Blue #0044ff"
    } else if (!pButton->text().isEmpty()) {
        return; // Qt names it after its text
    }
    setAutoName(pButton, name);
}

} // namespace

QString formLabelName(const QWidget* pWidget) {
    const FoundLabel found = labelInLayout(pWidget);
    if (!found.text.isEmpty()) {
        if (!found.header.isEmpty()) {
            return found.text + QStringLiteral(", ") + found.header; // "Deck 1, Quick Effect"
        }
        // The label names another field of the same kind ("Main" names the
        // device chooser; the channel chooser next to it is "Main, channel").
        const QWidget* pOther = found.pSharedWith ? found.pSharedWith : found.pLabel->buddy();
        if (pOther && pOther != pWidget &&
                qstrcmp(pOther->metaObject()->className(), pWidget->metaObject()->className()) == 0) {
            const QString words = wordsFromObjectName(pWidget->objectName());
            // Skip words that only repeat the label ("High" + "high visual
            // gain", "Middle" + "mid visual gain").
            const QString first = words.section(QLatin1Char(' '), 0, 0);
            if (!words.isEmpty() && !words.contains(found.text, Qt::CaseInsensitive) &&
                    !found.text.startsWith(first, Qt::CaseInsensitive)) {
                return found.text + QStringLiteral(", ") + words;
            }
        }
        return found.text;
    }
    // A lone field in a titled group box takes the group's title.
    for (const QWidget* p = pWidget->parentWidget(); p && !p->isWindow(); p = p->parentWidget()) {
        if (const auto* pGroup = qobject_cast<const QGroupBox*>(p)) {
            const QList<QWidget*> fields = pGroup->findChildren<QWidget*>();
            const auto inputs = std::count_if(fields.begin(), fields.end(), [](const QWidget* f) {
                return needsLabel(f) && f->focusPolicy() != Qt::NoFocus;
            });
            if (inputs == 1 && !pGroup->title().isEmpty()) {
                return cleanLabel(pGroup->title());
            }
            break;
        }
    }
    if (const auto* pEdit = qobject_cast<const QLineEdit*>(pWidget)) {
        if (!pEdit->placeholderText().isEmpty()) {
            return cleanLabel(pEdit->placeholderText());
        }
        const QString button = followingButtonText(pWidget);
        if (!button.isEmpty()) {
            const QString tab = tabTitle(pWidget, false);
            return tab.isEmpty() ? button : tab + QStringLiteral(", ") + button;
        }
    }
    return tabTitle(pWidget, true);
}

void nameFromFormLabel(QWidget* pWidget) {
    if (!needsLabel(pWidget)) {
        if (auto* pButton = qobject_cast<QAbstractButton*>(pWidget)) {
            nameFromToolTip(pButton);
        }
        return;
    }
    const QString current = pWidget->accessibleName();
    if (!current.isEmpty() && current != pWidget->property(kAutoNameProperty).toString()) {
        return; // named by Mixxx
    }
    // Qt itself uses a label whose buddy this is.
    for (const QWidget* p = pWidget->parentWidget(); p; p = p->parentWidget()) {
        const QList<QLabel*> labels = p->findChildren<QLabel*>(Qt::FindDirectChildrenOnly);
        for (const QLabel* pLabel : labels) {
            if (pLabel->buddy() == pWidget) {
                // Qt takes the buddy's text as is, HTML tags and all.
                if (Qt::mightBeRichText(pLabel->text())) {
                    setAutoName(pWidget, cleanLabel(pLabel->text()));
                }
                return;
            }
        }
        if (p->layout()) {
            break; // the field's own container is enough
        }
    }
    const QString name = formLabelName(pWidget);
    if (!name.isEmpty() && name != current) {
        pWidget->setAccessibleName(name);
        pWidget->setProperty(kAutoNameProperty, name);
    }
}

void setDerivedName(QWidget* pWidget, const QString& name) {
    setAutoName(pWidget, name);
}

QJsonArray auditNames(const QString& windowTitle) {
    QJsonArray result;
    const QList<QWidget*> windows = QApplication::topLevelWidgets();
    for (QWidget* pWindow : windows) {
        if (pWindow->inherits("MixxxMainWindow") || pWindow->windowTitle().isEmpty()) {
            continue;
        }
        if (!windowTitle.isEmpty() && !pWindow->windowTitle().contains(windowTitle)) {
            continue;
        }
        const QList<QWidget*> widgets = pWindow->findChildren<QWidget*>();
        for (QWidget* pWidget : widgets) {
            const bool input = needsLabel(pWidget) ||
                    (qobject_cast<QAbstractButton*>(pWidget) && !pWidget->inherits("QComboBoxListView"));
            if (!input || pWidget->focusPolicy() == Qt::NoFocus || pWidget->isHidden()) {
                continue;
            }
            // Pages never shown yet aren't named yet: name them as showing
            // them would.
            pWidget->ensurePolished();
            nameFromFormLabel(pWidget);
            QStringList path;
            for (const QWidget* p = pWidget->parentWidget(); p && p != pWindow; p = p->parentWidget()) {
                if (!p->objectName().isEmpty() && !p->objectName().startsWith(QLatin1String("qt_"))) {
                    path.prepend(p->objectName());
                }
            }
            QAccessibleInterface* pInterface = QAccessible::queryAccessibleInterface(pWidget);
            QJsonObject entry;
            entry.insert(QStringLiteral("window"), pWindow->windowTitle());
            entry.insert(QStringLiteral("class"), QString::fromLatin1(pWidget->metaObject()->className()));
            entry.insert(QStringLiteral("object"), pWidget->objectName());
            entry.insert(QStringLiteral("path"), path.join(QLatin1Char('/')));
            if (const auto* pButton = qobject_cast<QAbstractButton*>(pWidget)) {
                entry.insert(QStringLiteral("text"), pButton->text());
                entry.insert(QStringLiteral("tooltip"), pButton->toolTip());
            }
            entry.insert(QStringLiteral("name"), pInterface ? pInterface->text(QAccessible::Name) : QString());
            result.append(entry);
        }
    }
    return result;
}

} // namespace mixxxaccess
