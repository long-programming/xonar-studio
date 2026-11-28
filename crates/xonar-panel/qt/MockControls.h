#pragma once

#include <QJsonObject>
#include <QJSValue>
#include <QProcess>
#include <QPointer>
class QFileDialog;
#include <QTimer>
#include <QVariantMap>

// This object is constructed only for an explicitly selected mock backend.
class MockControls final : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap choices READ choices NOTIFY changed)
    Q_PROPERTY(QVariantList profiles READ profiles NOTIFY profilesChanged)
    Q_PROPERTY(qint64 generation READ generation NOTIFY changed)
    Q_PROPERTY(QString phase READ phase NOTIFY changed)
    Q_PROPERTY(QString message READ message NOTIFY changed)
public:
    explicit MockControls(QObject *parent);
    ~MockControls() override;
    void start(const QString &fixture);
    void refresh();
    QVariantMap choices() const { return m_choices; }
    QVariantList profiles() const { return m_profiles; }
    qint64 generation() const { return m_generation; }
    QString phase() const { return m_phase; }
    QString message() const { return m_message; }
    Q_INVOKABLE void request(const QString &slot, const QString &id, const QString &kind, const QJSValue &value);
    Q_INVOKABLE void cancel();
    Q_INVOKABLE void library(const QJSValue &action);
    Q_INVOKABLE void chooseProfileFile(bool importing, const QJSValue &profile);
signals:
    void changed();
    void profilesChanged();
    void profileOpened(const QVariantMap &profile, bool saved);
    void observed(const QVariantMap &snapshot);
private:
    void send(const QJsonObject &command);
    void receive();
    void lost();
    QProcess m_worker;
    QPointer<QFileDialog> m_picker;
    QTimer m_tick;
    QVariantList m_profiles;
    QVariantMap m_choices;
    QString m_phase, m_message;
    qint64 m_revision = 0, m_generation = 0;
};
