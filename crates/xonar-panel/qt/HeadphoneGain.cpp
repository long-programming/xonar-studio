#include "HeadphoneGain.h"
#include <QCoreApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <csignal>
#include <sys/prctl.h>
#include <unistd.h>

HeadphoneGain::HeadphoneGain(const QVariantMap &context, QObject *parent)
    : QObject(parent), m_settings(QSettings::IniFormat, QSettings::UserScope,
                                 "xonar-studio", "headphone-gain")
{
    const pid_t owner = getpid();
    m_worker.setChildProcessModifier([owner] {
        if (prctl(PR_SET_PDEATHSIG, SIGTERM) != 0 || getppid() != owner) _exit(1);
    });
    connect(&m_worker, &QProcess::finished, this, [this](int code, QProcess::ExitStatus status) {
        finish(code == 0 && status == QProcess::NormalExit,
               QString::fromUtf8(m_worker.readAllStandardError()).trimmed());
    });
    connect(&m_worker, &QProcess::errorOccurred, this, [this](QProcess::ProcessError error) {
        if (error == QProcess::FailedToStart) finish(false, m_worker.errorString());
    });
    observe(context);
}

QString HeadphoneGain::key(int jack) const {
    const auto target = m_context.value("target").toMap();
    return QStringLiteral("v1/%1/%2/%3").arg(target.value("slot").toString(),
        target.value("id").toString(), jack == 1 ? "rear" : "front");
}

int HeadphoneGain::preference(int jack) const {
    const auto bands = m_context.value("bands").toStringList();
    return bands.indexOf(m_settings.value(key(jack)).toString());
}

void HeadphoneGain::cancel() {
    m_expected = -1;
    if (busy()) {
        m_cancelled = true;
        m_worker.kill();
    }
}

void HeadphoneGain::observe(const QVariantMap &next) {
    const auto before = m_context;
    const auto message = m_message;
    m_context = next;
    const int output = next.value("output").toInt();
    if (next.value("desktop").toInt() != output) {
        cancel();
        m_message = tr("Waiting for KDE and the mixer to agree on the output.");
    } else {
        if (m_route != output) {
            cancel();
            // A first observation establishes the baseline, including after a
            // device or graph reconnect. Only subsequent transitions recall gain.
            if (m_route >= 0 && output != 0 && preference(output) >= 0)
                m_expected = next.value("band").toInt();
            m_route = output;
            m_message.clear();
        } else if (before.value("desktop") != before.value("output")) {
            m_message.clear();
        }
        evaluate();
    }
    if (before != next || message != m_message) emit changed();
}

void HeadphoneGain::save(const QVariantMap &observed, int jack, int band) {
    const auto bands = m_context.value("bands").toStringList();
    if (jack < 1 || jack > 2 || band < -1 || band >= bands.size() || busy()) return;
    if (observed.value("target") != m_context.value("target") ||
        observed.value("output") != m_context.value("output") ||
        observed.value("band") != m_context.value("band") ||
        m_context.value("desktop").toInt() != m_context.value("output").toInt()) {
        m_message = tr("The card or output changed. Review the current band.");
    } else {
        if (band < 0) m_settings.remove(key(jack));
        else m_settings.setValue(key(jack), bands.at(band));
        m_settings.sync();
        if (m_settings.status() != QSettings::NoError) {
            m_message = tr("Could not save the headphone preference.");
        } else {
            m_message = band < 0 ? tr("Saved band cleared.") : tr("Headphone preference saved.");
            if (jack == m_route) {
                m_expected = band < 0 ? -1 : m_context.value("band").toInt();
                evaluate();
            }
        }
    }
    emit changed();
}

void HeadphoneGain::evaluate() {
    if (busy() || m_expected < 0) return;
    const int band = preference(m_route);
    if (band < 0 || band == m_expected || m_settings.status() != QSettings::NoError) {
        m_expected = -1;
        return;
    }
    if (m_context.value("band").toInt() != m_expected) {
        m_expected = -1;
        m_message = tr("Gain changed externally. Recall skipped.");
        return;
    }
    if (band > m_expected && !m_context.value("idle").toBool()) {
        m_message = tr("Higher gain will apply when playback closes.");
        return;
    }
    const QVariantMap request{{"target", m_context.value("target")}, {"jack", m_route},
                              {"expected", m_expected}, {"band", band}};
    m_submittedFrom = m_expected;
    m_submittedBand = band;
    m_expected = -1;
    m_cancelled = false;
    m_message = tr("Applying headphone gain…");
    m_worker.start(QCoreApplication::applicationFilePath(), {"--apply-headphone-gain"});
    m_worker.write(QJsonDocument(QJsonObject::fromVariantMap(request)).toJson(QJsonDocument::Compact));
    m_worker.closeWriteChannel();
}

void HeadphoneGain::finish(bool ok, const QString &error) {
    const auto result = m_worker.readAllStandardOutput().trimmed();
    if (!m_cancelled) {
        if (!ok) {
            m_message = error.isEmpty() ? tr("Gain request interrupted. Check the current band.") : error;
        } else if (result == "waiting-for-idle") {
            // Playback can open after the observer sampled it. The worker only
            // returns this response before writing, with route and band checked.
            m_expected = m_submittedFrom;
            m_context.insert("idle", false);
            m_message = tr("Higher gain will apply when playback closes.");
        } else {
            if (m_context.value("band").toInt() == m_submittedFrom)
                m_context.insert("band", m_submittedBand);
            m_message = tr("Headphone gain applied and verified.");
        }
    }
    emit changed();
    emit refresh();
}
