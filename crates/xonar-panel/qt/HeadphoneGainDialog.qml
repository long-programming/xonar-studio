import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Controls.Dialog {
    id: dialog
    required property var controller
    parent: Controls.Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(480, parent.width - Kirigami.Units.gridUnit)
    modal: true
    title: qsTr("Headphone gain")
    standardButtons: Controls.Dialog.Close
    onControllerChanged: if (visible) close()
    contentItem: ColumnLayout {
        spacing: Kirigami.Units.largeSpacing
        Controls.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            text: qsTr("Save a band for each jack. Xonar Studio recalls it when you switch outputs in KDE while the panel or tray is running.")
        }
        Controls.Label {
            readonly property var reading: dialog.controller?.context ?? ({})
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            text: reading.output === 0 ? qsTr("Active output · Speaker")
                : qsTr("Active gain · %1 · %2").arg(reading.output === 1 ? qsTr("Headphones 1") : qsTr("Headphones 2"))
                                              .arg(reading.bands?.[reading.band] ?? "")
        }
        Repeater {
            model: dialog.visible && dialog.controller ? 2 : 0
            delegate: ColumnLayout {
                id: row
                required property int index
                readonly property int jack: index + 1
                readonly property var current: dialog.controller?.context ?? ({})
                property var observed: null
                property int draft: -2
                readonly property string label: index === 0 ? qsTr("Headphones 1 · Rear jack") : qsTr("Headphones 2 · Front-panel jack")
                Controls.Label { text: row.label; font.bold: true }
                RowLayout {
                    Controls.Button {
                        id: band
                        Layout.fillWidth: true
                        readonly property int selected: row.draft >= -1 ? row.draft : (dialog.controller?.preferences[row.index] ?? -1)
                        text: selected < 0 ? qsTr("Leave gain unchanged") : row.current.bands?.[selected] ?? ""
                        icon.name: "arrow-down"
                        Accessible.name: qsTr("Choose band for %1").arg(row.label)
                        Accessible.description: text
                        onClicked: choices.open()
                        Controls.Menu {
                            id: choices
                            y: band.height
                            Instantiator {
                                model: 1 + (row.current.bands?.length ?? 0)
                                delegate: Controls.MenuItem {
                                    required property int index
                                    text: index === 0 ? qsTr("Leave gain unchanged") : row.current.bands[index - 1]
                                    checkable: true
                                    checked: band.selected === index - 1
                                    onTriggered: { row.draft = index - 1; row.observed = row.current }
                                }
                                onObjectAdded: (index, item) => choices.insertItem(index, item)
                                onObjectRemoved: (index, item) => choices.removeItem(item)
                            }
                        }
                    }
                    Controls.Button {
                        text: qsTr("Save")
                        Accessible.name: qsTr("Save band for %1").arg(row.label)
                        enabled: !!dialog.controller && !dialog.controller.busy &&
                                 row.current.output === row.current.desktop
                        onClicked: {
                            dialog.controller.save(row.observed ?? row.current, row.jack, band.selected)
                            row.draft = -2
                            row.observed = null
                        }
                    }
                }
            }
        }
        Controls.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            text: qsTr("Driver default: < 32 ohms. Higher bands can increase loudness. Increases wait until playback closes.")
        }
        Controls.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            text: dialog.controller?.message ?? ""
            visible: text.length > 0
        }
    }
}
