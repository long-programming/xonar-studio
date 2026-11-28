#pragma once
#include "MockControls.h"
#include "HeadphoneGain.h"
#include <QFileSystemWatcher>
#include <QJsonObject>
#include <QMap>
#include <QObject>
#include <QProcess>
#include <QSet>
#include <QTimer>
#include <QVariantMap>

class AlsaWatch;
class Observer final : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap snapshot READ snapshot NOTIFY changed FINAL)
    Q_PROPERTY(QVariantMap gainCards READ gainCards NOTIFY gainCardsChanged FINAL)
    Q_PROPERTY(MockControls *mockControls READ mockControls CONSTANT FINAL)
    Q_PROPERTY(bool hardwareBusy READ hardwareBusy NOTIFY hardwareBusyChanged FINAL)
    Q_PROPERTY(bool mock READ mock CONSTANT FINAL)
public:
    Observer(bool mockMode, const QString &fixture);
    ~Observer() override;
    QVariantMap snapshot() const { return m_snapshot; }
    MockControls *mockControls() const { return m_controls; }
    QVariantMap gainCards() const;
    bool mock() const { return m_mock; }
    bool hardwareBusy() const { return m_hardware.state() != QProcess::NotRunning; }
    Q_INVOKABLE void readHardware(const QString &slot, const QString &id);
    Q_INVOKABLE void applyHardware(const QVariantMap &request);
signals:
    void hardwareBusyChanged();
    void hardwareRead(const QVariantMap &data);
    void hardwareResult(bool write, bool success, const QString &message);
    void changed();
    void gainCardsChanged();
private:
    void invalidate();
    void collect();
    void updateGain(QVariantList &cards);
    void delivered(int code, QProcess::ExitStatus status);
    void publish(const QVariantMap &data);
    void failure(const QString &message);
    void startMonitor();
    void readMonitor();
    void syncWatches(const QVariantList &cards);

    MockControls *m_controls = nullptr;
    const bool m_mock;
    const QString m_fixture;
    QVariantMap m_snapshot;
    QProcess m_query, m_monitor, m_hardware;
    bool m_writing = false;
    QTimer m_debounce, m_reconcile;
    QFileSystemWatcher m_files;
    QSet<int> m_graphObjects;
    QByteArray m_batch;
    bool m_again = false;
    QMap<QString, HeadphoneGain *> m_gain;
    QMap<QString, AlsaWatch *> m_watches;
};
