#include "Observer.h"
#include <QCoreApplication>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QSocketNotifier>
#include <alsa/asoundlib.h>
extern "C" {
#include <alsa/control_plugin.h>
}
#include <cerrno>
#include <memory>
#include <csignal>
#include <sys/prctl.h>
#include <unistd.h>

// A hardware-plugin open avoids ALSA config expansion opening another descriptor.
class AlsaWatch final : public QObject {
public:
    static AlsaWatch *open(int index, const QString &expectedId, Observer *parent,
                           const std::function<void()> &notify) {
        auto self = std::make_unique<AlsaWatch>();
        if (snd_ctl_hw_open(&self->ctl, "hw", index, SND_CTL_READONLY | SND_CTL_NONBLOCK) < 0)
            return nullptr;
        snd_ctl_card_info_t *info;
        snd_ctl_card_info_alloca(&info);
        if (snd_ctl_card_info(self->ctl, info) < 0 || expectedId != QString::fromLatin1(snd_ctl_card_info_get_id(info)))
            return nullptr;
        pollfd fd{};
        if (snd_ctl_subscribe_events(self->ctl, 1) < 0 || snd_ctl_poll_descriptors(self->ctl, &fd, 1) != 1)
            return nullptr;
        self->notifier = new QSocketNotifier(fd.fd, QSocketNotifier::Read, self.get());
        auto *watch = self.get();
        connect(self->notifier, &QSocketNotifier::activated, self.get(), [watch, notify] {
            snd_ctl_event_t *event;
            snd_ctl_event_alloca(&event);
            // A bounded drain returns to Qt even during a control-event storm.
            for (int i = 0; i < 128; ++i) {
                const int rc = snd_ctl_read(watch->ctl, event);
                if (rc == -EAGAIN || rc == 0) break;
                if (rc < 0) { watch->notifier->setEnabled(false); break; }
            }
            notify();
        });
        self->setParent(parent);
        return self.release();
    }
    ~AlsaWatch() override {
        delete notifier;
        if (ctl) snd_ctl_close(ctl);
    }
    bool usable() const { return notifier && notifier->isEnabled(); }
private:
    snd_ctl_t *ctl = nullptr;
    QSocketNotifier *notifier = nullptr;
};

Observer::Observer(bool mockMode, const QString &fixture)
    : m_mock(mockMode), m_fixture(fixture)
{
    // If the desktop forcibly closes the app, its observers must go away too.
    const pid_t owner = getpid();
    const auto endWithParent = [owner] {
        if (prctl(PR_SET_PDEATHSIG, SIGTERM) != 0 || getppid() != owner) _exit(1);
    };
    m_monitor.setChildProcessModifier(endWithParent);
    m_query.setChildProcessModifier(endWithParent);
    m_hardware.setChildProcessModifier(endWithParent);
    connect(&m_hardware, &QProcess::stateChanged, this, &Observer::hardwareBusyChanged);
    connect(&m_hardware, &QProcess::errorOccurred, this, [this](QProcess::ProcessError e) {
        if (e == QProcess::FailedToStart)
            emit hardwareResult(m_writing, false, m_hardware.errorString());
    });
    connect(&m_hardware, &QProcess::finished, this, [this](int code, QProcess::ExitStatus status) {
        auto error = QString::fromUtf8(m_hardware.readAllStandardError()).trimmed();
        const auto data = QJsonDocument::fromJson(m_hardware.readAllStandardOutput());
        if (code != 0 || status != QProcess::NormalExit || (!m_writing && !data.isObject())) {
            if (error.isEmpty()) error = tr("Hardware settings request interrupted. Refresh to check the card.");
            emit hardwareResult(m_writing, false, error);
        } else if (m_writing) {
            emit hardwareResult(true, true, tr("Applied and verified on the mixer."));
        } else {
            emit hardwareRead(data.object().toVariantMap());
        }
        if (m_writing) invalidate();
    });
    m_debounce.setSingleShot(true);
    m_debounce.setInterval(180);
    connect(&m_debounce, &QTimer::timeout, this, &Observer::collect);
    connect(&m_query, &QProcess::finished, this, &Observer::delivered);
    connect(&m_query, &QProcess::errorOccurred, this, [this](QProcess::ProcessError e) {
        if (e == QProcess::FailedToStart) failure(m_query.errorString());
    });
    connect(&m_files, &QFileSystemWatcher::fileChanged, this, [this] { invalidate(); });
    connect(&m_files, &QFileSystemWatcher::directoryChanged, this, [this] { invalidate(); });
    if (!m_fixture.isEmpty()) m_files.addPath(QFileInfo(m_fixture).absolutePath());
    connect(&m_monitor, &QProcess::readyReadStandardOutput, this, &Observer::readMonitor);
    m_monitor.setStandardErrorFile(QProcess::nullDevice());
    connect(&m_monitor, &QProcess::finished, this, [this] {
        m_graphObjects.clear();
        m_batch.clear();
        invalidate();
    });
    // Reconcile procfs/sysfs-only changes and recover lost handles or session restarts.
    m_reconcile.setInterval(5000);
    connect(&m_reconcile, &QTimer::timeout, this, [this] { startMonitor(); invalidate(); });
    if (!m_mock || !m_fixture.isEmpty()) m_reconcile.start();
    if (m_mock) {
        m_controls = new MockControls(this);
        connect(m_controls, &MockControls::observed, this, &Observer::publish);
        m_controls->start(m_fixture);
        collect();
    } else {
        startMonitor();
        collect();
    }
}

Observer::~Observer() {
    m_reconcile.stop();
    m_debounce.stop();
    m_monitor.disconnect(this);
    m_query.disconnect(this);
    m_hardware.disconnect(this);
    if (hardwareBusy()) {
        m_hardware.kill();
        m_hardware.waitForFinished(1500);
    }
    if (m_monitor.state() != QProcess::NotRunning) {
        m_monitor.kill();
        m_monitor.waitForFinished(1500);
    }
    if (m_query.state() != QProcess::NotRunning && !m_query.waitForFinished(7500)) {
        m_query.kill();
        m_query.waitForFinished(1500);
    }
}

void Observer::startMonitor() {
    if (!m_mock && m_monitor.state() == QProcess::NotRunning) {
        m_batch.clear();
        m_graphObjects.clear();
        m_monitor.start("pw-dump", {"-m", "-N", "-i", "2"});
    }
}

void Observer::readMonitor() {
    // pw-dump's explicitly indented stream has one root array per notification.
    // A top-level closing bracket is alone at column zero. JSON strings are escaped.
    while (m_monitor.canReadLine()) {
        auto line = m_monitor.readLine();
        m_batch += line;
        if (m_batch.size() > 16 * 1024 * 1024) { m_batch.clear(); m_monitor.kill(); return; }
        if (line != "]\n" && line != "]\r\n") continue;
        const auto doc = QJsonDocument::fromJson(m_batch);
        m_batch.clear();
        if (!doc.isArray()) { invalidate(); continue; }
        bool dirty = false;
        for (const auto &value : doc.array()) {
            const auto o = value.toObject();
            const int id = o["id"].toInt(-1);
            if (id < 0) continue;
            if (o.contains("info") && o["info"].isNull()) {
                dirty |= m_graphObjects.remove(id);
                continue;
            }
            const auto type = o["type"].toString().section(':', -1);
            const auto props = o["info"].toObject()["props"].toObject();
            // Snapshot workers also create PipeWire clients. Ignore those clients
            // and their removals, or every observation causes another observation.
            const bool relevant = type == "Device" || type == "Node" || type == "Metadata" ||
                type == "Link" || (type == "Client" && props["application.name"] == "WirePlumber");
            if (relevant) m_graphObjects.insert(id);
            dirty |= m_graphObjects.contains(id);
        }
        if (dirty) invalidate();
    }
}

void Observer::invalidate() {
    if (m_query.state() != QProcess::NotRunning) { m_again = true; return; }
    if (!m_debounce.isActive()) m_debounce.start();
}

void Observer::collect() {
    if (m_query.state() != QProcess::NotRunning) { m_again = true; return; }
    if (m_controls) {
        if (!m_fixture.isEmpty() && !m_files.files().contains(m_fixture) && QFileInfo::exists(m_fixture))
            m_files.addPath(m_fixture);
        m_controls->refresh();
        return;
    }
    m_query.start(QCoreApplication::applicationFilePath(), {"--observe"});
}

void Observer::delivered(int code, QProcess::ExitStatus status) {
    const auto doc = QJsonDocument::fromJson(m_query.readAllStandardOutput());
    const auto error = QString::fromUtf8(m_query.readAllStandardError()).trimmed();
    if (code == 0 && status == QProcess::NormalExit && doc.isObject() && doc.object()["cards"].isArray()) {
        auto data = doc.object().toVariantMap();
        auto cards = data.value("cards").toList();
        updateGain(cards);
        data.insert("cards", cards);
        syncWatches(cards);
        publish(data);
    } else {
        failure(error.isEmpty() ? tr("Could not read the status snapshot.") : error);
    }
    if (m_again) { m_again = false; invalidate(); }
}

void Observer::syncWatches(const QVariantList &cards) {
    QSet<QString> present;
    for (const auto &v : cards) {
        const auto card = v.toMap();
        const auto id = card.value("id").toString();
        const auto index = card.value("index").toInt();
        const auto key = QString("%1/%2/%3").arg(card.value("slot").toString(), id).arg(index);
        present.insert(key);
        auto *watch = m_watches.value(key);
        if (watch && watch->usable()) continue;
        delete m_watches.take(key);
        if (auto *w = AlsaWatch::open(index, id, this, [this] { invalidate(); }))
            m_watches.insert(key, w);
    }
    for (const auto &key : m_watches.keys()) {
        if (!present.contains(key)) delete m_watches.take(key);
    }
}

void Observer::failure(const QString &message) {
    QVariantList empty;
    updateGain(empty);
    publish({{"mock",m_mock},{"cards",QVariantList{}},{"errors",QStringList{message}}});
}

void Observer::publish(const QVariantMap &data) {
    if (m_snapshot == data) return;
    m_snapshot = data;
    emit changed();
}

void Observer::readHardware(const QString &slot, const QString &id) {
    if (m_mock || hardwareBusy() || slot.isEmpty() || id.isEmpty()) return;
    m_writing = false;
    m_hardware.start(QCoreApplication::applicationFilePath(), {"--hardware-settings", slot, id});
}

void Observer::applyHardware(const QVariantMap &request) {
    if (m_mock || hardwareBusy()) return;
    m_writing = true;
    m_hardware.start(QCoreApplication::applicationFilePath(), {"--apply-hardware-setting"});
    m_hardware.write(QJsonDocument(QJsonObject::fromVariantMap(request)).toJson(QJsonDocument::Compact));
    m_hardware.closeWriteChannel();
}

QVariantMap Observer::gainCards() const {
    QVariantMap result;
    for (auto it = m_gain.cbegin(); it != m_gain.cend(); ++it)
        result.insert(it.key(), QVariant::fromValue(it.value()));
    return result;
}

void Observer::updateGain(QVariantList &cards) {
    QSet<QString> present;
    bool changedControllers = false;
    for (auto &value : cards) {
        auto card = value.toMap();
        const auto context = card.take("gainContext").toMap();
        value = card; // Desktop status API keeps its existing public snapshot.
        if (context.isEmpty()) continue;
        const auto slot = card.value("slot").toString();
        present.insert(slot);
        auto *gain = m_gain.value(slot);
        if (gain && gain->context().value("target") == context.value("target")) {
            gain->observe(context);
        } else {
            if (gain) { gain->cancel(); gain->deleteLater(); }
            gain = new HeadphoneGain(context, this);
            connect(gain, &HeadphoneGain::refresh, this, &Observer::invalidate);
            m_gain.insert(slot, gain);
            changedControllers = true;
        }
    }
    for (const auto &slot : m_gain.keys()) {
        if (!present.contains(slot)) {
            auto *gain = m_gain.take(slot);
            gain->cancel();
            gain->deleteLater();
            changedControllers = true;
        }
    }
    if (changedControllers) emit gainCardsChanged();
}
