import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Controls.Dialog {
    id: dialog
    required property var card
    property var target: null
    property var entries: []
    property var opening: ({})
    property var expected: ({})
    property var draft: []
    property string selected: ""
    property string message: ""
    property bool stale: false
    property bool readFailed: false
    readonly property var entry: entries.find(e => e.name === selected)
    function same(a, b) { return JSON.stringify(a) === JSON.stringify(b) }
    function values() {
        const result = {}
        for (const e of entries) result[e.name] = e.values.slice()
        return result
    }
    function select(name) {
        selected = name
        expected = values()
        draft = (expected[name] ?? []).slice()
        stale = false
    }
    function clearView() {
        target = null
        readFailed = false
        entries = []
        opening = ({})
        select("")
    }
    function read() {
        if (visible && card.slot && card.id) observer.readHardware(card.slot, card.id)
    }
    function receive(data) {
        if (!visible || data.target.slot !== card.slot || data.target.id !== card.id) return
        if (readFailed) { message = ""; readFailed = false }
        const changedCard = !target || target.instance !== data.target.instance
        const pending = !same(draft, expected[selected] ?? [])
        target = data.target
        if (changedCard || !same(entries, data.settings)) entries = data.settings
        if (changedCard) opening = values()
        if (changedCard || !entry) select(entries[0]?.name ?? "")
        else if (!pending) select(selected)
        else {
            const siblings = ["Mic Capture Switch", "Line Capture Switch", "Aux Capture Switch"]
            const keys = siblings.includes(selected) ? siblings : [selected]
            stale = keys.some(k => !same(expected[k], values()[k]))
        }
    }
    function change(channel, value) {
        const next = draft.slice()
        next[channel] = value
        draft = next
        message = ""
    }
    function formatValues(indices) {
        return (indices ?? []).map(i => entry?.choices[i] ?? "").join(" / ")
    }
    parent: Controls.Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(470, parent.width - Kirigami.Units.gridUnit)
    modal: true
    title: qsTr("Hardware settings")
    standardButtons: Controls.Dialog.Close
    onOpened: { clearView(); message = ""; read() }
    onClosed: clearView()
    onCardChanged: {
        if (visible && target && (target.slot !== card.slot || target.id !== card.id)) {
            clearView()
            message = qsTr("Selected card changed.")
            read()
        }
    }
    HeadphoneGainDialog {
        id: gainDialog
        controller: observer.gainCards[dialog.card.slot] ?? null
    }
    Timer { interval: 2500; repeat: true; running: dialog.visible; onTriggered: dialog.read() }
    Connections {
        target: observer
        function onHardwareRead(data) { dialog.receive(data) }
        function onHardwareResult(write, success, detail) {
            if (!dialog.visible) return
            dialog.message = detail
            if (write) {
                dialog.select(dialog.selected)
                dialog.stale = true
                Qt.callLater(dialog.read)
            } else {
                // Keep the opening values across a temporary mixer read failure.
                // receive() verifies the card instance before offering them again.
                dialog.readFailed = true
                dialog.entries = []
                dialog.select("")
            }
        }
    }
    contentItem: ColumnLayout {
        spacing: Kirigami.Units.largeSpacing
        Controls.Label {
            Layout.fillWidth: true
            visible: !dialog.entry
            text: observer.hardwareBusy ? qsTr("Reading mixer…") : qsTr("No editable settings available")
            wrapMode: Text.Wrap
        }
        Controls.Button {
            text: qsTr("Headphone gain…")
            visible: !!gainDialog.controller
            onClicked: gainDialog.open()
        }
        Controls.ComboBox {
            Layout.fillWidth: true
            visible: !!dialog.entry
            model: dialog.entries
            textRole: "label"
            currentIndex: dialog.entries.findIndex(e => e.name === dialog.selected)
            Accessible.name: qsTr("Hardware setting")
            onActivated: i => { dialog.select(dialog.entries[i].name); dialog.message = "" }
        }
        Repeater {
            model: dialog.entry?.values.length ?? 0
            RowLayout {
                required property int index
                Layout.fillWidth: true
                Controls.Label {
                    text: dialog.draft.length === 2 ? (index === 0 ? qsTr("Left") : qsTr("Right")) : qsTr("Value")
                }
                Controls.ComboBox {
                    Layout.fillWidth: true
                    model: dialog.entry?.choices ?? []
                    currentIndex: dialog.draft[index] ?? -1
                    Accessible.name: dialog.draft.length === 2 ? (index === 0 ? qsTr("Left value") : qsTr("Right value")) : qsTr("Setting value")
                    onActivated: i => dialog.change(index, i)
                }
            }
        }
        Controls.Label {
            visible: !!dialog.entry
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            text: dialog.entry?.default != null ? qsTr("Linux 7.0 driver default · %1").arg(dialog.entry.choices[dialog.entry.default])
                                                : qsTr("Driver default unverified")
        }
        Controls.Label {
            Layout.fillWidth: true
            visible: dialog.stale || dialog.message.length > 0
            text: dialog.stale && !dialog.message ? qsTr("Mixer changed. Reload the current value before editing.") : dialog.message
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
        }
        RowLayout {
            visible: !!dialog.entry
            Controls.Button {
                text: qsTr("Reset…")
                onClicked: resetMenu.open()
                Controls.Menu {
                    id: resetMenu
                    Controls.MenuItem {
                        text: qsTr("Use driver default")
                        enabled: dialog.entry?.default != null
                        onTriggered: { dialog.draft = dialog.entry.values.map(() => dialog.entry.default); dialog.message = "" }
                    }
                    Controls.MenuItem {
                        text: qsTr("When opened · %1").arg(dialog.formatValues(dialog.opening[dialog.selected]))
                        enabled: !!dialog.opening[dialog.selected]
                        onTriggered: { dialog.draft = dialog.opening[dialog.selected].slice(); dialog.message = "" }
                    }
                }
            }
            Controls.Button {
                text: qsTr("Reload")
                visible: dialog.stale
                onClicked: { dialog.select(dialog.selected); dialog.message = ""; dialog.read() }
            }
            Item { Layout.fillWidth: true }
            Controls.Button {
                text: qsTr("Apply")
                enabled: !!dialog.entry && !dialog.stale && !observer.hardwareBusy &&
                         !dialog.same(dialog.draft, dialog.expected[dialog.selected])
                onClicked: observer.applyHardware({target: dialog.target, name: dialog.selected,
                    expected: dialog.expected, values: dialog.draft})
            }
        }
    }
}
