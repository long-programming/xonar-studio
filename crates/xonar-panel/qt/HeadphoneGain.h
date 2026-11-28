#pragma once
#include <QObject>
#include <QProcess>
#include <QSettings>
#include <QVariantMap>

// One controller per confirmed physical card, including while its window is hidden.
class HeadphoneGain final : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantMap context READ context NOTIFY changed FINAL)
    Q_PROPERTY(QVariantList preferences READ preferences NOTIFY changed FINAL)
    Q_PROPERTY(QString message READ message NOTIFY changed FINAL)
    Q_PROPERTY(bool busy READ busy NOTIFY changed FINAL)
public:
    HeadphoneGain(const QVariantMap &context, QObject *parent);
    QVariantMap context() const { return m_context; }
    QString message() const { return m_message; }
    bool busy() const { return m_worker.state() != QProcess::NotRunning; }
    QVariantList preferences() const { return {preference(1), preference(2)}; }
    Q_INVOKABLE void save(const QVariantMap &observed, int jack, int band);
    void observe(const QVariantMap &next);
    void cancel();
signals:
    void changed();
    void refresh();
private:
    int preference(int jack) const;
    QString key(int jack) const;
    void evaluate();
    void finish(bool ok, const QString &error);
    QVariantMap m_context;
    QSettings m_settings;
    QProcess m_worker;
    QString m_message;
    int m_route = -1;
    int m_expected = -1;
    int m_submittedFrom = -1;
    int m_submittedBand = -1;
    bool m_cancelled = false;
};
