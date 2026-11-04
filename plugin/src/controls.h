#pragma once

#include <QHash>
#include <QObject>
#include <QString>
#include <optional>

class QQmlComponent;
class QQmlEngine;

namespace mixxxaccess {

// Which property of Mixxx's ControlProxy to read/write. "value" is the raw
// control value, "parameter" is the normalized 0..1 knob position.
enum class ControlProperty { Value, Parameter };

// Access to Mixxx ControlObjects without linking against Mixxx.
//
// mixxx.exe exports no symbols, but it registers the QML module "Mixxx 1.0"
// (statically linked, QML is ON in release builds). Its ControlProxy type only
// needs the global ControlObject registry, so it works in the legacy widget UI
// too. We instantiate it through our own QQmlEngine, which lives in the same
// Qt6Qml.dll as Mixxx's types.
class ControlRegistry : public QObject {
    Q_OBJECT
  public:
    explicit ControlRegistry(QObject* parent = nullptr);

    std::optional<double> get(const QString& group, const QString& key, ControlProperty prop);
    bool set(const QString& group, const QString& key, ControlProperty prop, double value);
    // Ensures a proxy exists so valueChanged fires for this control.
    bool watch(const QString& group, const QString& key);

  signals:
    void valueChanged(const QString& group, const QString& key, double value);

  private:
    QObject* proxy(const QString& group, const QString& key);
    bool ensureComponent();

    QQmlEngine* m_pEngine = nullptr;
    QQmlComponent* m_pComponent = nullptr;
    bool m_componentFailed = false;
    QHash<QString, QObject*> m_proxies;
};

// Relays a ControlProxy's valueChanged(double) with its key attached. Needed
// because the proxy type is only known at runtime, so we connect by signature.
class ControlRelay : public QObject {
    Q_OBJECT
  public:
    ControlRelay(QString group, QString key, QObject* parent)
            : QObject(parent), m_group(std::move(group)), m_key(std::move(key)) {
    }

  public slots:
    void onValueChanged(double value) {
        emit relayed(m_group, m_key, value);
    }

  signals:
    void relayed(const QString& group, const QString& key, double value);

  private:
    QString m_group;
    QString m_key;
};

} // namespace mixxxaccess
