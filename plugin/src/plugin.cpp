#include <QApplication>
#include <QElapsedTimer>
#include <QGenericPlugin>
#include <QTimer>
#include <QWidget>

#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include "accessible.h"
#include "bridge.h"
#include "controls.h"
#include "log.h"
#include "navigation.h"

namespace {

constexpr quint16 kDefaultPort = 52764;
constexpr int kReadyPollMs = 250;
// Listen anyway if no skin shows up (e.g. a broken skin), so the companion
// app can at least report errors.
constexpr qint64 kReadyTimeoutMs = 60000;

// Mixxx shows its main window (launch image) before CoreServices creates the
// decks' ControlObjects, and builds the skin only after that. Skin widgets
// existing therefore means all controls exist.
bool skinLoaded() {
    const auto widgets = QApplication::allWidgets();
    for (const QWidget* pWidget : widgets) {
        if (pWidget->inherits("WWidget") || pWidget->inherits("WLabel")) {
            return true;
        }
    }
    return false;
}

// Owns everything we add to the Mixxx process. Qt keeps the object returned
// from create() for the lifetime of the application.
class Host : public QObject {
  public:
    Host() {
        mixxxaccess::installAccessibilityFactory();
        // create() runs while QGuiApplication is still being constructed, and
        // Mixxx's controls don't exist yet; wait for the skin.
        m_waited.start();
        auto* pPoll = new QTimer(this);
        connect(pPoll, &QTimer::timeout, this, [this, pPoll] {
            const bool ready = skinLoaded();
            if (!ready && m_waited.elapsed() < kReadyTimeoutMs) {
                return;
            }
            // stop() first: Mixxx runs nested event loops during startup, which
            // don't process deleteLater(), so the timer could fire again.
            pPoll->stop();
            pPoll->deleteLater();
            mixxxaccess::log(ready ? QStringLiteral("Skin loaded after %1 ms").arg(m_waited.elapsed())
                                : QStringLiteral("No skin after %1 ms, starting anyway")
                                          .arg(m_waited.elapsed()));
            start();
        });
        pPoll->start(kReadyPollMs);
    }

  private:
    QElapsedTimer m_waited;

    void start() {
        new mixxxaccess::KeyboardNavigation(this);
        bool ok = false;
        quint16 port = qEnvironmentVariableIntValue("MIXXXACCESS_PORT", &ok);
        if (!ok || port == 0) {
            port = kDefaultPort;
        }
        const QByteArray token = qgetenv("MIXXXACCESS_TOKEN");
        if (token.isEmpty()) {
            mixxxaccess::log(QStringLiteral("MIXXXACCESS_TOKEN not set, bridge disabled"));
            return;
        }
        auto* pControls = new mixxxaccess::ControlRegistry(this);
        auto* pBridge = new mixxxaccess::Bridge(pControls, port, token, this);
        pBridge->listen();
    }
};

} // namespace

// Loaded by Qt when QT_QPA_GENERIC_PLUGINS contains "mixxxaccess" and the DLL is
// in <QT_PLUGIN_PATH>/generic. The companion app sets both when it launches
// Mixxx, so nothing in the Mixxx installation is modified.
class MixxxAccessPlugin : public QGenericPlugin {
    Q_OBJECT
    Q_PLUGIN_METADATA(IID QGenericPluginFactoryInterface_iid FILE "mixxxaccess.json")
  public:
    QObject* create(const QString& key, const QString& specification) override {
        Q_UNUSED(specification);
        if (key.compare(QLatin1String("mixxxaccess"), Qt::CaseInsensitive) != 0) {
            return nullptr;
        }
        mixxxaccess::log(QStringLiteral("Plugin loaded into %1 (Qt %2)")
                              .arg(QCoreApplication::applicationFilePath(),
                                      QString::fromLatin1(qVersion())));
        signalLoaded();
        return new Host;
    }

  private:
    // Tells the companion app that Qt accepted the plugin: it waits for this
    // named event and reports an unsupported Mixxx if it never appears.
    // The name must match plugin_loaded_event_name() in app/src/launcher.rs.
    static void signalLoaded() {
        const QByteArray token = qgetenv("MIXXXACCESS_TOKEN");
        if (token.isEmpty()) {
            return;
        }
        const QString name = QStringLiteral("Local\\MixxxAccessPluginLoaded-") +
                QString::fromLatin1(token.left(16));
        // Kept open for the life of the process; Windows closes it on exit.
        CreateEventW(nullptr, TRUE, TRUE, reinterpret_cast<LPCWSTR>(name.utf16()));
    }
};

#include "plugin.moc"
