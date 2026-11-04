#include "bridge.h"

#include <QHostAddress>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QTcpServer>
#include <QTcpSocket>
#include <QTimer>

#include "accessible.h"
#include "controls.h"
#include "formlabels.h"
#include "log.h"
#include "widgetinfo.h"

namespace mixxxaccess {

namespace {

// Guards against a misbehaving client growing the buffer without newlines.
constexpr int kMaxLineLength = 64 * 1024;

QString watchKey(const QString& group, const QString& key) {
    return group + QLatin1Char(',') + key;
}

QJsonObject reply(const QJsonValue& id, bool ok) {
    QJsonObject message;
    message.insert(QStringLiteral("id"), id);
    message.insert(QStringLiteral("ok"), ok);
    return message;
}

QJsonObject error(const QJsonValue& id, const QString& text) {
    QJsonObject message = reply(id, false);
    message.insert(QStringLiteral("error"), text);
    return message;
}

} // namespace

Bridge::Bridge(ControlRegistry* pControls, quint16 port, QByteArray token, QObject* parent)
        : QObject(parent),
          m_pControls(pControls),
          m_pServer(new QTcpServer(this)),
          m_port(port),
          m_token(std::move(token)) {
    connect(m_pServer, &QTcpServer::newConnection, this, &Bridge::onNewConnection);
    connect(m_pControls, &ControlRegistry::valueChanged, this, &Bridge::onControlChanged);
}

bool Bridge::listen() {
    if (!m_pServer->listen(QHostAddress::LocalHost, m_port)) {
        log(QStringLiteral("Bridge listen failed on port %1: %2")
                        .arg(m_port)
                        .arg(m_pServer->errorString()));
        return false;
    }
    log(QStringLiteral("Bridge listening on 127.0.0.1:%1").arg(m_port));
    return true;
}

void Bridge::onNewConnection() {
    while (QTcpSocket* pSocket = m_pServer->nextPendingConnection()) {
        auto* pClient = new Client;
        pClient->pSocket = pSocket;
        m_clients.append(pClient);
        connect(pSocket, &QTcpSocket::readyRead, this, [this, pClient] {
            onReadyRead(pClient);
        });
        connect(pSocket, &QTcpSocket::disconnected, this, [this, pClient] {
            onDisconnected(pClient);
        });
        log(QStringLiteral("Client connected"));
    }
}

void Bridge::onDisconnected(Client* pClient) {
    m_clients.removeOne(pClient);
    pClient->pSocket->deleteLater();
    delete pClient;
    log(QStringLiteral("Client disconnected"));
}

void Bridge::onReadyRead(Client* pClient) {
    pClient->buffer.append(pClient->pSocket->readAll());
    int newline;
    while ((newline = pClient->buffer.indexOf('\n')) >= 0) {
        const QByteArray line = pClient->buffer.left(newline).trimmed();
        pClient->buffer.remove(0, newline + 1);
        if (line.isEmpty()) {
            continue;
        }
        QJsonParseError parseError;
        const QJsonDocument doc = QJsonDocument::fromJson(line, &parseError);
        if (!doc.isObject()) {
            send(pClient, error(QJsonValue(), QStringLiteral("invalid JSON")));
            continue;
        }
        handle(pClient, doc.object());
        if (!m_clients.contains(pClient)) {
            return; // disconnected while handling
        }
    }
    if (pClient->buffer.size() > kMaxLineLength) {
        log(QStringLiteral("Client sent an oversized line, disconnecting"));
        pClient->pSocket->disconnectFromHost();
    }
}

void Bridge::handle(Client* pClient, const QJsonObject& request) {
    const QJsonValue id = request.value(QStringLiteral("id"));
    const QString cmd = request.value(QStringLiteral("cmd")).toString();

    if (!pClient->authenticated) {
        if (cmd == QLatin1String("hello") &&
                request.value(QStringLiteral("token")).toString().toUtf8() == m_token) {
            pClient->authenticated = true;
            QJsonObject message = reply(id, true);
            message.insert(QStringLiteral("protocol"), 1);
            send(pClient, message);
        } else {
            send(pClient, error(id, QStringLiteral("unauthorized")));
            pClient->pSocket->disconnectFromHost();
        }
        return;
    }

    const QString group = request.value(QStringLiteral("group")).toString();
    const QString key = request.value(QStringLiteral("key")).toString();
    const ControlProperty prop =
            request.value(QStringLiteral("prop")).toString() == QLatin1String("parameter")
            ? ControlProperty::Parameter
            : ControlProperty::Value;

    if (cmd == QLatin1String("get")) {
        const auto value = m_pControls->get(group, key, prop);
        if (!value) {
            send(pClient, error(id, QStringLiteral("unknown control")));
            return;
        }
        QJsonObject message = reply(id, true);
        message.insert(QStringLiteral("value"), *value);
        send(pClient, message);
    } else if (cmd == QLatin1String("getmany")) {
        // Several controls read at one moment, e.g. the beat positions of
        // two decks for beatmatching: separate gets would be milliseconds
        // apart, and the decks move on meanwhile.
        QJsonArray values;
        const QJsonArray controls = request.value(QStringLiteral("controls")).toArray();
        for (const QJsonValue& control : controls) {
            const QJsonArray pair = control.toArray();
            const auto value = m_pControls->get(pair.at(0).toString(), pair.at(1).toString(), prop);
            if (!value) {
                send(pClient, error(id, QStringLiteral("unknown control ") + pair.at(0).toString() +
                                QLatin1Char(',') + pair.at(1).toString()));
                return;
            }
            values.append(*value);
        }
        QJsonObject message = reply(id, true);
        message.insert(QStringLiteral("values"), values);
        send(pClient, message);
    } else if (cmd == QLatin1String("set")) {
        // Applied outside the socket's readyRead handler: Mixxx can open a
        // modal dialog while applying a value (talkover without a microphone
        // input), and Qt delivers no readyRead to this socket while its
        // handler is on the stack, so every later request would wait for the
        // user to close the dialog.
        const double value = request.value(QStringLiteral("value")).toDouble();
        QPointer<QTcpSocket> pSocket = pClient->pSocket;
        QMetaObject::invokeMethod(
                this,
                [this, pSocket, id, group, key, prop, value] {
                    applySet(pSocket, id, group, key, prop, value);
                },
                Qt::QueuedConnection);
    } else if (cmd == QLatin1String("watch")) {
        if (!m_pControls->watch(group, key)) {
            send(pClient, error(id, QStringLiteral("unknown control")));
            return;
        }
        pClient->watches.insert(watchKey(group, key));
        send(pClient, reply(id, true));
    } else if (cmd == QLatin1String("unwatch")) {
        pClient->watches.remove(watchKey(group, key));
        send(pClient, reply(id, true));
    } else if (cmd == QLatin1String("deckinfo")) {
        QJsonObject message = reply(id, true);
        message.insert(QStringLiteral("labels"),
                deckTrackLabels(request.value(QStringLiteral("deck")).toInt()));
        send(pClient, message);
    } else if (cmd == QLatin1String("dumpwidgets")) {
        QJsonObject message = reply(id, true);
        message.insert(QStringLiteral("count"), dumpWidgets());
        send(pClient, message);
    } else if (cmd == QLatin1String("doaction")) {
        // Test hook: run an accessible action ("Press", "Long press"...) on
        // the widget a screen reader knows by this name.
        const QString name = request.value(QStringLiteral("name")).toString();
        const QString action = request.value(QStringLiteral("action")).toString();
        if (!doAccessibleAction(name, action)) {
            send(pClient, error(id, QStringLiteral("no such widget or action")));
            return;
        }
        send(pClient, reply(id, true));
    } else if (cmd == QLatin1String("selectedtrack")) {
        const QJsonObject track = selectedTrack();
        if (track.isEmpty()) {
            send(pClient, error(id, QStringLiteral("no track selected")));
            return;
        }
        QJsonObject message = reply(id, true);
        for (auto it = track.begin(); it != track.end(); ++it) {
            message.insert(it.key(), it.value());
        }
        send(pClient, message);
    } else if (cmd == QLatin1String("effectname")) {
        QJsonObject message = reply(id, true);
        message.insert(QStringLiteral("name"),
                visibleEffectName(request.value(QStringLiteral("index")).toInt()));
        send(pClient, message);
    } else if (cmd == QLatin1String("key")) {
        // Test hook, see sendTestKey().
        if (!sendTestKey(request.value(QStringLiteral("target")).toString(),
                    request.value(QStringLiteral("key")).toString(),
                    request.value(QStringLiteral("shift")).toBool(),
                    request.value(QStringLiteral("ctrl")).toBool())) {
            send(pClient, error(id, QStringLiteral("no such target or key")));
            return;
        }
        send(pClient, reply(id, true));
    } else if (cmd == QLatin1String("findwidgets")) {
        QJsonObject message = reply(id, true);
        message.insert(QStringLiteral("widgets"),
                findWidgets(request.value(QStringLiteral("name")).toString()));
        send(pClient, message);
    } else if (cmd == QLatin1String("auditnames")) {
        QJsonObject message = reply(id, true);
        message.insert(QStringLiteral("widgets"),
                auditNames(request.value(QStringLiteral("window")).toString()));
        send(pClient, message);
    } else if (cmd == QLatin1String("focusinfo")) {
        QJsonObject message = reply(id, true);
        message.insert(QStringLiteral("focus"), focusInfo());
        send(pClient, message);
    } else if (cmd == QLatin1String("effectindex")) {
        QJsonObject message = reply(id, true);
        message.insert(QStringLiteral("index"),
                visibleEffectIndex(request.value(QStringLiteral("effect")).toString()));
        send(pClient, message);
    } else if (cmd == QLatin1String("ping")) {
        send(pClient, reply(id, true));
    } else {
        send(pClient, error(id, QStringLiteral("unknown command")));
    }
}

void Bridge::onControlChanged(const QString& group, const QString& key, double value) {
    const QString k = watchKey(group, key);
    QJsonObject event;
    event.insert(QStringLiteral("event"), QStringLiteral("changed"));
    event.insert(QStringLiteral("group"), group);
    event.insert(QStringLiteral("key"), key);
    event.insert(QStringLiteral("value"), value);
    for (Client* pClient : std::as_const(m_clients)) {
        if (pClient->watches.contains(k)) {
            send(pClient, event);
        }
    }
}

void Bridge::applySet(const QPointer<QTcpSocket>& pSocket,
        const QJsonValue& id,
        const QString& group,
        const QString& key,
        ControlProperty prop,
        double value) {
    // A modal dialog runs a nested event loop, which fires this timer: answer
    // then instead of when the user closes the dialog.
    bool replied = false;
    QTimer early;
    early.setSingleShot(true);
    connect(&early, &QTimer::timeout, this, [&] {
        replied = true;
        log(QStringLiteral("Setting %1,%2 opened a dialog").arg(group, key));
        if (Client* pClient = clientFor(pSocket)) {
            QJsonObject message = reply(id, true);
            message.insert(QStringLiteral("value"), value);
            send(pClient, message);
        }
    });
    early.start(0);
    const bool ok = m_pControls->set(group, key, prop, value);
    early.stop();
    Client* pClient = clientFor(pSocket);
    if (replied || !pClient) {
        return;
    }
    if (!ok) {
        send(pClient, error(id, QStringLiteral("unknown control")));
        return;
    }
    QJsonObject message = reply(id, true);
    // Report what the control actually took (Mixxx may clamp or ignore).
    message.insert(QStringLiteral("value"), m_pControls->get(group, key, prop).value_or(value));
    send(pClient, message);
}

Bridge::Client* Bridge::clientFor(const QPointer<QTcpSocket>& pSocket) const {
    for (Client* pClient : m_clients) {
        if (pSocket && pClient->pSocket == pSocket) {
            return pClient;
        }
    }
    return nullptr;
}

void Bridge::send(Client* pClient, const QJsonObject& message) {
    QByteArray line = QJsonDocument(message).toJson(QJsonDocument::Compact);
    line.append('\n');
    pClient->pSocket->write(line);
}

} // namespace mixxxaccess
