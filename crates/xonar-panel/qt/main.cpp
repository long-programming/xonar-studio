#include "Desktop.h"
#include "Observer.h"
#include <QApplication>
#include <QCommandLineParser>
#include <QFileInfo>
#include <QIcon>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <memory>

static void initResources() { Q_INIT_RESOURCE(panel); }

extern "C" int panel_run(int argc, char **argv) {
    QApplication app(argc, argv);
    app.setApplicationName("xonar-studio");
    app.setApplicationDisplayName("Xonar Studio");
    app.setApplicationVersion(QStringLiteral(XONAR_STUDIO_VERSION));
    QIcon::setFallbackThemeName("breeze");
    if (QIcon::themeName().isEmpty()) QIcon::setThemeName("breeze");
    app.setWindowIcon(QIcon::fromTheme("audio-card"));
    QCommandLineParser parser;
    parser.setApplicationDescription("Essence STX status, hardware settings and offline controls for KDE Plasma");
    parser.addHelpOption();
    parser.addVersionOption();
    parser.addOption({"mock", "Operate a private copy of the built-in STX fixture."});
    parser.addOption({"mock-file", "Follow a schema-v1 mock report and simulate controls in memory.", "path"});
    parser.process(app);
    if (!parser.positionalArguments().isEmpty() || (parser.isSet("mock") && parser.isSet("mock-file")))
        parser.showHelp(2);
    const auto file = parser.value("mock-file");
    if (parser.isSet("mock-file") && file.isEmpty()) parser.showHelp(2);
    Observer observer(parser.isSet("mock") || !file.isEmpty(), file.isEmpty() ? QString{} : QFileInfo(file).absoluteFilePath());
    auto bus = QDBusConnection::sessionBus();
    QObject endpoint;
    if (bus.isConnected()) {
        if (!exportStatus(endpoint, observer, bus)) return 1;
    } else {
        qWarning() << "Session bus unavailable; opening the standalone status window.";
    }
    QQmlApplicationEngine engine;
    engine.rootContext()->setContextProperty("observer", &observer);
    initResources();
    engine.load(QUrl(QStringLiteral(XONAR_PANEL_QML_URL)));
    if (engine.rootObjects().isEmpty()) return 1;
    auto *window = qobject_cast<QWindow *>(engine.rootObjects().first());
    if (!window) return 1;
    std::unique_ptr<PanelTray> tray;
    if (bus.isConnected()) tray = std::make_unique<PanelTray>(observer, *window, bus);
    QObject::connect(&app, &QGuiApplication::lastWindowClosed, &app, &QCoreApplication::quit);
    return app.exec();
}
