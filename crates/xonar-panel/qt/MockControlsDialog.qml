import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Controls.Dialog {
    id: dialog
    required property var controller
    required property var card
    readonly property var options: controller?.choices[card.slot] ?? null
    readonly property bool busy: !!controller?.phase
    function request(kind, value) { controller.request(card.slot, card.id, kind, value) }
    function setMixer(control, value) { request("setting", {control: control, value: value}) }
    function outputName(value) {
        return value === "Headphones" ? qsTr("Rear headphones") : value === "FP Headphones" ? qsTr("Front headphones") : value
    }
    parent: Controls.Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(520, parent.width - Kirigami.Units.gridUnit)
    modal: true
    title: qsTr("Mock controls")
    standardButtons: Controls.Dialog.Close
    onAboutToHide: controller?.cancel()

    ProfileDialog {
        id: profileEditor
        controller: dialog.controller
        card: dialog.card
    }
    contentItem: ColumnLayout {
        spacing: Kirigami.Units.largeSpacing
        Controls.TabBar {
            id: tabs
            Layout.fillWidth: true
            Controls.TabButton { text: qsTr("Output"); Accessible.onPressAction: tabs.setCurrentIndex(0) }
            Controls.TabButton { text: qsTr("DAC"); Accessible.onPressAction: tabs.setCurrentIndex(1) }
            Controls.TabButton { text: qsTr("Monitoring"); Accessible.onPressAction: tabs.setCurrentIndex(2) }
        }
        ColumnLayout {
            visible: tabs.currentIndex === 0
            Layout.fillWidth: true
            RowLayout {
                Layout.fillWidth: true
                Controls.Label { text: qsTr("Analog output"); font.bold: true; Layout.fillWidth: true }
                Controls.Button {
                    text: qsTr("Profiles and limits…")
                    enabled: !!dialog.options && !dialog.busy
                    onClicked: profileEditor.open()
                }
            }
            Flow {
                Layout.fillWidth: true
                spacing: Kirigami.Units.smallSpacing
                Repeater {
                    model: dialog.options?.outputs ?? []
                    Controls.Button {
                        required property string modelData
                        text: dialog.outputName(modelData)
                        Accessible.name: qsTr("Switch to %1").arg(text)
                        highlighted: modelData === dialog.card.output
                        enabled: !dialog.busy
                        onClicked: dialog.request("output", modelData)
                    }
                }
            }
            Controls.Label {
                Layout.fillWidth: true
                visible: !!dialog.options
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: (dialog.options?.activeProfile ? qsTr("Profile %1 · ").arg(dialog.options.activeProfile) : "") +
                    qsTr("Current route limit %1 dB").arg(((dialog.options?.effectiveLimitCdb ?? 0) / 100).toFixed(1))
            }
            Controls.Label { text: qsTr("Headphone gain"); font.bold: true }
            Controls.Label {
                Layout.fillWidth: true
                text: qsTr("Choose a headphone output to change gain.")
                visible: dialog.card.output === "Speakers"
                wrapMode: Text.Wrap
            }
            Flow {
                Layout.fillWidth: true
                spacing: Kirigami.Units.smallSpacing
                Repeater {
                    model: dialog.options?.bands ?? []
                    Controls.Button {
                        required property string modelData
                        text: modelData
                        Accessible.name: qsTr("Select gain %1").arg(text)
                        highlighted: modelData === dialog.card.gain
                        enabled: !dialog.busy
                        onClicked: dialog.request("gain", modelData)
                    }
                }
            }
        }
        ColumnLayout {
            visible: tabs.currentIndex === 1
            Layout.fillWidth: true
            Controls.Label { text: qsTr("DAC reconstruction filter"); font.bold: true }
            Flow {
                Layout.fillWidth: true
                spacing: Kirigami.Units.smallSpacing
                Repeater {
                    model: dialog.options?.filters ?? []
                    Controls.Button {
                        required property string modelData
                        text: modelData
                        Accessible.name: qsTr("Select %1 filter").arg(modelData)
                        highlighted: modelData === dialog.card.filter
                        enabled: !dialog.busy
                        onClicked: dialog.setMixer("filter", modelData)
                    }
                }
                Controls.Label { visible: !dialog.options?.filters?.length; text: qsTr("Filter control unavailable") }
            }
            Controls.Button {
                text: dialog.card.deemphasis === true ? qsTr("Disable de-emphasis") : qsTr("Enable de-emphasis")
                enabled: !dialog.busy && dialog.options?.deemphasis === true
                onClicked: dialog.setMixer("deemphasis", !dialog.card.deemphasis)
            }
        }
        ColumnLayout {
            visible: tabs.currentIndex === 2
            Layout.fillWidth: true
            Repeater {
                model: ["analog", "digital"]
                ColumnLayout {
                    id: inputRow
                    required property string modelData
                    readonly property var reading: dialog.card.inputMonitors?.[modelData]
                    readonly property var available: dialog.options?.monitors?.[modelData]
                    readonly property string mixer: modelData + "Monitor"
                    Layout.fillWidth: true
                    Controls.Label { text: inputRow.modelData === "analog" ? qsTr("Analog input") : qsTr("Digital input"); font.bold: true }
                    Flow {
                        Layout.fillWidth: true
                        spacing: Kirigami.Units.smallSpacing
                        Controls.Button {
                            text: inputRow.reading?.enabled === true ? qsTr("Disable monitor") : qsTr("Enable monitor")
                            Accessible.name: inputRow.reading?.enabled === true
                                ? qsTr("Disable %1 monitor").arg(inputRow.modelData) : qsTr("Enable %1 monitor").arg(inputRow.modelData)
                            enabled: !dialog.busy && inputRow.available?.toggle === true &&
                                (inputRow.reading?.enabled === true || typeof inputRow.reading?.levelCdb === "number")
                            onClicked: dialog.setMixer(inputRow.mixer, !inputRow.reading.enabled)
                        }
                        Repeater {
                            model: [-600, 0]
                            Controls.Button {
                                required property int modelData
                                text: modelData === 0 ? qsTr("0 dB") : qsTr("−6 dB")
                                Accessible.name: qsTr("Set %1 monitor to %2").arg(inputRow.modelData).arg(text)
                                highlighted: inputRow.reading?.levelCdb === modelData
                                enabled: !dialog.busy && inputRow.available?.level === true &&
                                    (modelData <= inputRow.reading?.levelCdb || typeof inputRow.reading?.enabled === "boolean")
                                onClicked: dialog.setMixer(inputRow.mixer + "Level", modelData)
                            }
                        }
                    }
                }
            }
        }
        RowLayout {
            Controls.Button {
                readonly property bool mute: dialog.busy || dialog.card.masterOn === true
                text: mute ? qsTr("Mute master") : qsTr("Unmute master")
                enabled: !!dialog.options && (mute || dialog.options.canUnmute)
                onClicked: dialog.request("mute", mute)
            }
            Controls.Button {
                visible: dialog.busy
                text: qsTr("Cancel transition")
                onClicked: dialog.controller.cancel()
            }
        }
        Controls.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            text: dialog.controller?.phase || dialog.controller?.message ||
                (!dialog.options ? qsTr("Controls unavailable for this fixture.") :
                 tabs.currentIndex === 2 ? qsTr("Enabling a monitor or raising its active level leaves the master muted.") :
                 qsTr("Switching mutes the mock output. Higher headphone gain requires an explicit unmute."))
        }
    }
}
