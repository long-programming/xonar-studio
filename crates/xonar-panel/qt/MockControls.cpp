#include "MockControls.h"
#include <QCoreApplication>
#include <QJsonDocument>
#include <QJsonArray>
#include <QFileDialog>
#include <QFileInfo>

MockControls::MockControls(QObject *parent) : QObject(parent) {
    m_tick.setSingleShot(true);
    m_tick.setInterval(100);
    connect(&m_tick, &QTimer::timeout, this, [this] {
        send({{"op","step"}, {"revision",m_revision}});
    });
    connect(&m_worker, &QProcess::readyReadStandardOutput, this, &MockControls::receive);
    connect(&m_worker, &QProcess::finished, this, &MockControls::lost);
    connect(&m_worker, &QProcess::errorOccurred, this, [this](QProcess::ProcessError e) {
        if (e == QProcess::FailedToStart) lost();
    });
}

MockControls::~MockControls() {
    delete m_picker.data();
    m_worker.disconnect(this);
    m_tick.stop();
    m_worker.closeWriteChannel();
    if (m_worker.state() != QProcess::NotRunning && !m_worker.waitForFinished(1000)) {
        m_worker.kill();
        m_worker.waitForFinished(1000);
    }
}

void MockControls::start(const QString &fixture) {
    QStringList args{"--mock-worker"};
    if (!fixture.isEmpty()) args << fixture;
    m_worker.start(QCoreApplication::applicationFilePath(), args);
}

void MockControls::send(const QJsonObject &command) {
    if (m_worker.state() == QProcess::Running)
        m_worker.write(QJsonDocument(command).toJson(QJsonDocument::Compact) + '\n');
}
void MockControls::refresh() { send({{"op","refresh"}}); }
void MockControls::cancel() { send({{"op","cancel"}, {"generation",m_generation}}); }
void MockControls::request(const QString &slot, const QString &id, const QString &kind, const QJSValue &value) {
    send({{"op","request"}, {"revision",m_revision}, {"generation",m_generation},
          {"slot",slot}, {"id",id}, {"action",QJsonObject{{"kind",kind},{"value",QJsonValue::fromVariant(value.toVariant())}}}});
}

void MockControls::library(const QJSValue &action) {
    send({{"op","library"}, {"action",QJsonValue::fromVariant(action.toVariant())}});
}

void MockControls::chooseProfileFile(bool importing, const QJSValue &profile) {
    if (m_picker) { m_picker->raise(); return; }
    const auto draft = QJsonValue::fromVariant(profile.toVariant());
    m_picker = new QFileDialog(nullptr, importing ? tr("Import headphone profile") : tr("Export headphone profile"));
    m_picker->setAttribute(Qt::WA_DeleteOnClose);
    m_picker->setWindowModality(Qt::ApplicationModal);
    m_picker->setNameFilter(tr("Headphone profiles (*.json)"));
    m_picker->setAcceptMode(importing ? QFileDialog::AcceptOpen : QFileDialog::AcceptSave);
    m_picker->setFileMode(importing ? QFileDialog::ExistingFile : QFileDialog::AnyFile);
    m_picker->setDefaultSuffix("json");
    connect(m_picker, &QFileDialog::fileSelected, this, [this, importing, draft](const QString &path) {
        QJsonObject action{{"operation", importing ? "import" : "export"}, {"path",path}};
        if (!importing) {
            action["profile"] = draft;
            action["replace"] = QFileInfo::exists(path);
        }
        send({{"op","library"}, {"action",action}});
    });
    m_picker->open();
}

void MockControls::receive() {
    while (m_worker.canReadLine()) {
        const auto reply = QJsonDocument::fromJson(m_worker.readLine()).object();
        if (!reply["snapshot"].isObject()) { m_worker.kill(); return; }
        m_revision = reply["revision"].toInteger();
        m_generation = reply["generation"].toInteger();
        m_choices = reply["choices"].toObject().toVariantMap();
        const auto profiles = reply["profiles"].toArray().toVariantList();
        if (m_profiles != profiles) { m_profiles = profiles; emit profilesChanged(); }
        m_phase = reply["phase"].toString();
        m_message = reply["message"].toString();
        emit observed(reply["snapshot"].toObject().toVariantMap());
        emit changed();
        if (reply["openedProfile"].isObject()) emit profileOpened(reply["openedProfile"].toObject().toVariantMap(), reply["openedSaved"].toBool());
        if (m_phase.isEmpty()) m_tick.stop();
        else if (!m_tick.isActive()) m_tick.start();
    }
}
void MockControls::lost() {
    m_tick.stop();
    m_choices.clear();
    m_phase.clear();
    m_message = tr("Mock session ended. Reopen the panel to start a new session.");
    emit observed({{"mock",true},{"cards",QVariantList{}},{"errors",QStringList{m_message}}});
    emit changed();
}
