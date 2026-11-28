#include "Desktop.h"
#include "Observer.h"

#include <QApplication>
#include <QDBusError>
#include <QDBusMessage>
#include <QDBusServiceWatcher>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMenu>
#include <QVariantMap>
#include <algorithm>

namespace {
constexpr auto statusPath = "/org/xonarstudio/Studio/Status";
constexpr auto statusInterface = "org.xonarstudio.Studio.Status1";
constexpr auto watcher = "org.kde.StatusNotifierWatcher";
constexpr auto watcherPath = "/StatusNotifierWatcher";

QString summaryState(const QVariantList &cards, const QStringList &errors)
{
    if (!errors.isEmpty()) return cards.isEmpty() ? QStringLiteral("unavailable") : QStringLiteral("partial");
    return cards.isEmpty() ? QStringLiteral("no-device") : QStringLiteral("ready");
}

QString routeLabel(const QString &value)
{
    if (value == QStringLiteral("Headphones")) return QObject::tr("Rear headphones");
    if (value == QStringLiteral("FP Headphones")) return QObject::tr("Front headphones");
    return value.isEmpty() ? QObject::tr("Output unavailable") : value.toHtmlEscaped();
}

QString cardSummary(const QVariantMap &card)
{
    QStringList details{card.value("id").toString().toHtmlEscaped(), routeLabel(card.value("output").toString())};
    const QVariant master = card.value("masterOn");
    if (!master.isNull() && !master.toBool()) details << QObject::tr("Hardware muted");
    const auto outputs = card.value("session").toMap().value("outputs").toList();
    for (const auto &v : outputs) {
        const auto sink = v.toMap();
        QStringList percentages;
        for (const auto &level : sink.value("percent").toList())
            percentages << QString::number(level.toLongLong());
        if (!percentages.isEmpty()) {
            const bool same = std::all_of(percentages.cbegin(), percentages.cend(),
                                          [&](const QString &n) { return n == percentages.first(); });
            const QString volume = same ? percentages.first() : percentages.join(QStringLiteral(" / "));
            details << QObject::tr("Desktop %1%").arg(volume);
        }
        const auto mute = sink.value("muted");
        if (!mute.isNull() && mute.toBool()) details << QObject::tr("Desktop muted");
    }
    return details.join(QStringLiteral(" · "));
}
} // namespace

StatusAdaptor::StatusAdaptor(QObject *endpoint, Observer &observer, const QDBusConnection &bus)
    : QDBusAbstractAdaptor(endpoint), m_observer(observer), m_bus(bus)
{
    connect(&observer, &Observer::changed, this, &StatusAdaptor::update);
    if (!observer.snapshot().isEmpty()) update();
}

QString StatusAdaptor::source() const
{
    return m_observer.mock() ? QStringLiteral("mock") : QStringLiteral("live");
}

void StatusAdaptor::update()
{
    const auto snapshot = m_observer.snapshot();
    const auto cards = snapshot.value("cards").toList();
    const auto state = summaryState(cards, snapshot.value("errors").toStringList());
    QStringList ids;
    for (const auto &v : cards) ids << v.toMap().value("id").toString();
    QVariantMap changes;
    if (state != m_state) changes.insert("State", state);
    if (ids != m_cardIds) changes.insert("CardIds", ids);
    m_state = state;
    m_cardIds = ids;
    m_json = QString::fromUtf8(QJsonDocument(QJsonObject::fromVariantMap(snapshot)).toJson(QJsonDocument::Compact));
    changes.insert("SnapshotJson", m_json);
    changes.insert("Revision", QVariant::fromValue(++m_revision));
    auto signal = QDBusMessage::createSignal(statusPath, "org.freedesktop.DBus.Properties", "PropertiesChanged");
    signal << QString::fromLatin1(statusInterface) << changes << QStringList{};
    m_bus.send(signal);
}

bool exportStatus(QObject &endpoint, Observer &observer, QDBusConnection &bus)
{
    new StatusAdaptor(&endpoint, observer, bus);
    const auto service = observer.mock() ? QStringLiteral("org.xonarstudio.Studio.Mock")
                                         : QStringLiteral("org.xonarstudio.Studio");
    if (!bus.registerObject(statusPath, &endpoint, QDBusConnection::ExportAdaptors)
        || !bus.registerService(service)) {
        qCritical().noquote() << "Cannot export" << service << "on the session bus:"
                              << bus.lastError().message() << "(only one panel per source).";
        return false;
    }
    return true;
}

PanelTray::PanelTray(Observer &observer, QWindow &window, QDBusConnection bus)
    : KStatusNotifierItem(observer.mock() ? QStringLiteral("mock") : QStringLiteral("live")),
      m_observer(observer), m_window(window)
{
    setCategory(KStatusNotifierItem::Hardware);
    setTitle(observer.mock() ? tr("Xonar Studio (Mock)") : tr("Xonar Studio"));
    setAssociatedWindow(&window);
    setStandardActionsEnabled(false);
    setStatus(KStatusNotifierItem::Active);
    auto *menu = contextMenu();
    auto *toggle = menu->addAction(tr("Hide panel"));
    const auto updateAction = [this, toggle] {
        const bool shown = m_window.isVisible() && m_window.visibility() != QWindow::Minimized;
        toggle->setText(shown ? tr("Hide panel") : tr("Show panel"));
        toggle->setIcon(QIcon::fromTheme(shown ? QStringLiteral("window-minimize") : QStringLiteral("window-restore")));
    };
    connect(&window, &QWindow::visibilityChanged, this, updateAction);
    updateAction();
    connect(toggle, &QAction::triggered, this, [this] {
        if (m_window.isVisible() && m_window.visibility() != QWindow::Minimized) {
            m_window.hide();
        } else {
            m_window.showNormal();
            m_window.raise();
            m_window.requestActivate();
        }
    });
    menu->addSeparator();
    menu->addAction(QIcon::fromTheme("application-exit"), tr("Quit"), qApp, &QCoreApplication::quit);

    auto *hostWatcher = new QDBusServiceWatcher(watcher, bus, QDBusServiceWatcher::WatchForOwnerChange, this);
    connect(hostWatcher, &QDBusServiceWatcher::serviceOwnerChanged, this,
            [this](const QString &, const QString &previous, const QString &) {
                if (!previous.isEmpty()) restoreHiddenPanel();
            });
    bus.connect(watcher, watcherPath, watcher, "StatusNotifierHostUnregistered", this, SLOT(restoreHiddenPanel()));
    connect(&observer, &Observer::changed, this, &PanelTray::update);
    update();
}

void PanelTray::restoreHiddenPanel()
{
    if (!m_window.isVisible()) m_window.show();
}

void PanelTray::update()
{
    const auto snapshot = m_observer.snapshot();
    const auto cards = snapshot.value("cards").toList();
    const auto errors = snapshot.value("errors").toStringList();
    QStringList lines;
    for (const auto &v : cards) lines << cardSummary(v.toMap());
    if (snapshot.isEmpty()) lines << tr("Reading device status…");
    else if (!errors.isEmpty()) lines << (cards.isEmpty() ? tr("Status unavailable") : tr("Some readings unavailable"));
    else if (cards.isEmpty()) lines << tr("No Essence STX found");

    QString icon = QStringLiteral("audio-card");
    if (cards.size() == 1) {
        const auto card = cards.first().toMap();
        if (card.value("output").toString().contains("Headphones")) icon = QStringLiteral("audio-headphones");
        else if (card.value("output").toString() == QStringLiteral("Speakers")) icon = QStringLiteral("audio-speakers");
    }
    setIconByName(icon);
    setToolTip(icon, title(), lines.join(QStringLiteral("<br/>")));
}
