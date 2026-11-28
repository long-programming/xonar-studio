#pragma once

#include <QDBusAbstractAdaptor>
#include <QDBusConnection>
#include <KStatusNotifierItem>

class Observer;

class StatusAdaptor final : public QDBusAbstractAdaptor {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.xonarstudio.Studio.Status1")
    Q_PROPERTY(QString Source READ source CONSTANT)
    Q_PROPERTY(qulonglong Revision READ revision)
    Q_PROPERTY(QString State READ state)
    Q_PROPERTY(QStringList CardIds READ cardIds)
    Q_PROPERTY(QString SnapshotJson READ snapshotJson)

public:
    StatusAdaptor(QObject *endpoint, Observer &observer, const QDBusConnection &bus);
    QString source() const;
    qulonglong revision() const { return m_revision; }
    QString state() const { return m_state; }
    QStringList cardIds() const { return m_cardIds; }
    QString snapshotJson() const { return m_json; }

private:
    void update();
    Observer &m_observer;
    QDBusConnection m_bus;
    qulonglong m_revision = 0;
    QString m_state = QStringLiteral("starting");
    QStringList m_cardIds;
    QString m_json = QStringLiteral("{}");
};

class PanelTray final : public KStatusNotifierItem {
    Q_OBJECT
public:
    PanelTray(Observer &observer, QWindow &window, QDBusConnection bus);
private Q_SLOTS:
    void restoreHiddenPanel();
private:
    void update();
    Observer &m_observer;
    QWindow &m_window;
};

// Export only the explicitly declared, read-only adaptor on this object.
bool exportStatus(QObject &endpoint, Observer &observer, QDBusConnection &bus);
