#include "controls.h"

#include <QCoreApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QVariantMap>

#include "log.h"

namespace mixxxaccess {

namespace {

const char kComponentSource[] =
        "import Mixxx 1.0 as Mixxx\n"
        "Mixxx.ControlProxy {}\n";

QString mapKey(const QString& group, const QString& key) {
    return group + QLatin1Char(',') + key;
}

const char* propertyName(ControlProperty prop) {
    return prop == ControlProperty::Parameter ? "parameter" : "value";
}

} // namespace

ControlRegistry::ControlRegistry(QObject* parent)
        : QObject(parent) {
}

bool ControlRegistry::ensureComponent() {
    if (m_pComponent) {
        return true;
    }
    if (m_componentFailed) {
        return false;
    }
    m_pEngine = new QQmlEngine(this);
    // Mixxx's own QML module lives in its resources; Qt's QML modules
    // (QtQuick, imported by the Mixxx module) are shipped in <app>/Qt6/qml.
    m_pEngine->addImportPath(QStringLiteral("qrc:/mixxx.org/imports"));
    m_pEngine->addImportPath(
            QCoreApplication::applicationDirPath() + QStringLiteral("/Qt6/qml"));

    m_pComponent = new QQmlComponent(m_pEngine, this);
    m_pComponent->setData(QByteArray(kComponentSource), QUrl());
    if (m_pComponent->isError()) {
        log(QStringLiteral("ControlProxy component failed: ") + m_pComponent->errorString());
        delete m_pComponent;
        m_pComponent = nullptr;
        m_componentFailed = true;
        return false;
    }
    log(QStringLiteral("ControlProxy component ready"));
    return true;
}

QObject* ControlRegistry::proxy(const QString& group, const QString& key) {
    const QString k = mapKey(group, key);
    if (QObject* existing = m_proxies.value(k)) {
        return existing;
    }
    if (!ensureComponent()) {
        return nullptr;
    }
    QVariantMap initial;
    initial.insert(QStringLiteral("group"), group);
    initial.insert(QStringLiteral("key"), key);
    QObject* pProxy = m_pComponent->createWithInitialProperties(initial);
    if (!pProxy) {
        log(QStringLiteral("Creating ControlProxy failed for ") + k + QStringLiteral(": ") +
                m_pComponent->errorString());
        return nullptr;
    }
    // Missing controls (unknown key, or not created yet during startup) are
    // not cached, so a later request can retry.
    if (!pProxy->property("initialized").toBool()) {
        delete pProxy;
        return nullptr;
    }
    pProxy->setParent(this);

    auto* pRelay = new ControlRelay(group, key, pProxy);
    connect(pProxy, SIGNAL(valueChanged(double)), pRelay, SLOT(onValueChanged(double)));
    connect(pRelay, &ControlRelay::relayed, this, &ControlRegistry::valueChanged);

    m_proxies.insert(k, pProxy);
    return pProxy;
}

std::optional<double> ControlRegistry::get(
        const QString& group, const QString& key, ControlProperty prop) {
    QObject* pProxy = proxy(group, key);
    if (!pProxy) {
        return std::nullopt;
    }
    return pProxy->property(propertyName(prop)).toDouble();
}

bool ControlRegistry::set(
        const QString& group, const QString& key, ControlProperty prop, double value) {
    QObject* pProxy = proxy(group, key);
    if (!pProxy) {
        return false;
    }
    return pProxy->setProperty(propertyName(prop), value);
}

bool ControlRegistry::watch(const QString& group, const QString& key) {
    return proxy(group, key) != nullptr;
}

} // namespace mixxxaccess
