#pragma once

#include <QByteArray>
#include <QList>
#include <QObject>
#include <QPointer>
#include <QSet>

class QTcpServer;
class QTcpSocket;
class QJsonObject;
class QJsonValue;

namespace mixxxaccess {

class ControlRegistry;
enum class ControlProperty;

// Localhost bridge for the Mixxx Access companion app.
//
// Protocol: one JSON object per line (UTF-8), both directions.
//   -> {"id":1,"cmd":"hello","token":"..."}           must be first
//   -> {"id":2,"cmd":"get","group":"[Channel1]","key":"play","prop":"value"}
//   -> {"id":3,"cmd":"set","group":"[Channel1]","key":"play","value":1}
//   -> {"id":4,"cmd":"watch","group":"[Channel1]","key":"play"}
//   -> {"id":5,"cmd":"deckinfo","deck":1}
//   -> {"id":6,"cmd":"dumpwidgets"}
//   -> {"id":7,"cmd":"effectindex","effect":"org.mixxx.effects.metronome"}
//      <- {"id":7,"ok":true,"index":12}   (value for loaded_effect; 0 = not found)
//   <- {"id":2,"ok":true,"value":1}  /  {"id":2,"ok":false,"error":"..."}
//   <- {"event":"changed","group":"[Channel1]","key":"play","value":0}
//   -> {"id":8,"cmd":"selectedtrack"}   library row: {"fields":{"title":...},"row":3,"rows":120,"selected":1}
//   -> {"id":9,"cmd":"effectname","index":12}
//   -> {"id":10,"cmd":"getmany","controls":[["[Channel1]","beat_distance"],["[Channel2]","beat_distance"]]}
//      <- {"id":10,"ok":true,"values":[0.25,0.31]}   (read at one moment)
// Test hooks: "key" (send a key to a widget), "doaction", "focusinfo",
// "findwidgets" {"name"}, "auditnames" {"window"} (every focusable control
// of a dialog with its screen-reader name).
// "prop" is "value" (default) or "parameter" (normalized 0..1). A "set" is
// answered early if Mixxx opens a modal dialog while applying it.
class Bridge : public QObject {
    Q_OBJECT
  public:
    Bridge(ControlRegistry* pControls, quint16 port, QByteArray token, QObject* parent);

    bool listen();

  private slots:
    void onNewConnection();
    void onControlChanged(const QString& group, const QString& key, double value);

  private:
    struct Client {
        QTcpSocket* pSocket = nullptr;
        bool authenticated = false;
        QSet<QString> watches;
        QByteArray buffer;
    };

    void onReadyRead(Client* pClient);
    void onDisconnected(Client* pClient);
    void handle(Client* pClient, const QJsonObject& request);
    void applySet(const QPointer<QTcpSocket>& pSocket,
            const QJsonValue& id,
            const QString& group,
            const QString& key,
            ControlProperty prop,
            double value);
    Client* clientFor(const QPointer<QTcpSocket>& pSocket) const;
    static void send(Client* pClient, const QJsonObject& message);

    ControlRegistry* m_pControls;
    QTcpServer* m_pServer;
    quint16 m_port;
    QByteArray m_token;
    QList<Client*> m_clients;
};

} // namespace mixxxaccess
