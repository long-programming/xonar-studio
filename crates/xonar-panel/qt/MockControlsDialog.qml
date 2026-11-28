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

    contentItem: ColumnLayout {
        spacing: Kirigami.Units.largeSpacing
        Controls.Label { text: qsTr("Analog output"); font.bold: true }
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
            text: dialog.controller?.phase || dialog.controller?.message || (dialog.options
                ? qsTr("Switching mutes the mock output. Higher headphone gain requires an explicit unmute.")
                : qsTr("Controls unavailable for this fixture."))
        }
    }
}
