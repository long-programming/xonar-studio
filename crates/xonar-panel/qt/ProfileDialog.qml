import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Controls.Dialog {
    id: editor
    required property var controller
    required property var card
    readonly property var options: controller?.choices[card.slot]
    readonly property bool busy: !!controller?.phase
    property var previous: null
    property string slot
    property string cardId
    property double generation
    readonly property bool sameCard: !!options && slot === card.slot && cardId === card.id &&
                                     generation === controller?.generation
    readonly property var outputs: ["Headphones", "FP Headphones"]
    readonly property var bands: ["< 32 ohms", "32-64 ohms", "64-300 ohms", "300-600 ohms"]
    readonly property var entries: controller?.profiles ?? []
    readonly property var names: [qsTr("New profile")].concat(entries.map(p => p.name))
    readonly property var currentLimits: options?.limitsCdb ?? {speakers:-2000, rear_headphones:-3000, front_headphones:-3000}

    function limits() {
        return {speakers: speaker.value, rear_headphones: rear.value, front_headphones: front.value}
    }
    function profile() {
        const p = {schema_version:1, device:"xonar-essence-stx", name:nameField.text,
                   output:outputs[route.currentIndex], gain:bands[gain.currentIndex], limits_cdb:limits()}
        if (impedance.value > 0) p.impedance_ohms = impedance.value
        return p
    }
    function display(p, saved) {
        previous = saved || null
        libraryBox.currentIndex = saved ? entries.findIndex(x => x.name === saved.name) + 1 : 0
        nameField.text = p?.name ?? ""
        route.currentIndex = Math.max(0, outputs.indexOf(p?.output ?? card.output))
        gain.currentIndex = Math.max(0, bands.indexOf(p?.gain ?? card.gain))
        impedance.value = p?.impedance_ohms ?? 0
        const v = p?.limits_cdb ?? currentLimits
        speaker.value = v.speakers
        rear.value = v.rear_headphones
        front.value = v.front_headphones
    }
    Connections {
        target: editor.controller
        function onProfileOpened(p, saved) {
            if (editor.visible) editor.display(p, saved ? p : null)
        }
    }
    parent: Controls.Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(550, parent.width - Kirigami.Units.gridUnit)
    height: Math.min(implicitHeight, parent.height - Kirigami.Units.gridUnit)
    title: qsTr("Headphone profiles")
    modal: true
    standardButtons: Controls.Dialog.Close
    onAboutToShow: {
        slot = card.slot
        cardId = card.id
        generation = controller.generation
        display(null, null)
        controller.library({operation:"list"})
    }
    onAboutToHide: controller?.cancel()

    component LimitBox: Controls.SpinBox {
        from: -6000
        to: 0
        stepSize: 50
        editable: true
        validator: DoubleValidator { bottom: -60; top: 0; decimals: 1; notation: DoubleValidator.StandardNotation }
        textFromValue: (v, locale) => Number(v / 100).toLocaleString(locale, "f", 1)
        valueFromText: (text, locale) => Math.round(Number.fromLocaleString(locale, text) * 2) * 50
        Layout.fillWidth: true
    }
    Controls.Dialog {
        id: confirmDelete
        parent: Controls.Overlay.overlay
        anchors.centerIn: parent
        modal: true
        title: qsTr("Remove saved profile?")
        standardButtons: Controls.Dialog.Yes | Controls.Dialog.No
        Controls.Label { text: editor.previous?.name ?? ""; textFormat: Text.PlainText }
        onAccepted: editor.controller.library({operation:"delete", profile:editor.previous})
    }
    contentItem: ColumnLayout {
        Controls.ScrollView {
            id: scroll
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.preferredHeight: form.implicitHeight
            contentWidth: availableWidth
            ColumnLayout {
                id: form
                width: scroll.availableWidth
                spacing: Kirigami.Units.smallSpacing
                Controls.Label { text: qsTr("Library"); font.bold: true }
                RowLayout {
                    Layout.fillWidth: true
                    Controls.ComboBox {
                        id: libraryBox
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        model: editor.names
                        Accessible.name: qsTr("Saved headphone profiles")
                        enabled: !editor.busy
                        onActivated: i => {
                            const p = i > 0 ? editor.entries[i-1] : null
                            editor.display(p, p)
                        }
                    }
                    Controls.Button {
                        text: qsTr("Import…")
                        enabled: !editor.busy
                        onClicked: editor.controller.chooseProfileFile(true, null)
                    }
                }
                Controls.TextField {
                    id: nameField
                    Layout.fillWidth: true
                    placeholderText: qsTr("Profile name")
                    Accessible.name: placeholderText
                    maximumLength: 80
                }
                GridLayout {
                    columns: 2
                    Layout.fillWidth: true
                    enabled: !editor.busy
                    Controls.Label { text: qsTr("Headphone output") }
                    Controls.ComboBox {
                        id: route
                        Layout.fillWidth: true
                        Accessible.name: qsTr("Profile headphone output")
                        model: [qsTr("Rear headphones"), qsTr("Front headphones")]
                    }
                    Controls.Label { text: qsTr("Gain band") }
                    Controls.ComboBox { id: gain; Layout.fillWidth: true; Accessible.name: qsTr("Profile gain band"); model: editor.bands }
                    Controls.Label { text: qsTr("Nominal impedance") }
                    Controls.SpinBox {
                        id: impedance
                        Layout.fillWidth: true
                        Accessible.name: qsTr("Nominal impedance in ohms")
                        from: 0; to: 10000; editable: true
                        textFromValue: v => v ? qsTr("%1 Ω").arg(v) : qsTr("Unknown")
                        valueFromText: t => parseInt(t) || 0
                    }
                }
                Controls.Label { text: qsTr("DAC level limits (dB)"); font.bold: true; Layout.topMargin: Kirigami.Units.smallSpacing }
                GridLayout {
                    columns: 2
                    Layout.fillWidth: true
                    enabled: !editor.busy
                    Controls.Label { text: qsTr("Speakers") }
                    LimitBox { id: speaker; Accessible.name: qsTr("Speaker limit") }
                    Controls.Label { text: qsTr("Rear headphones") }
                    LimitBox { id: rear; Accessible.name: qsTr("Rear headphone limit") }
                    Controls.Label { text: qsTr("Front headphones") }
                    LimitBox { id: front; Accessible.name: qsTr("Front headphone limit") }
                }
                Controls.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    text: qsTr("Each channel keeps the quieter of its starting level, the route limit and the built-in gain ceiling. Applying a headphone profile finishes muted.")
                }
                Flow {
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.smallSpacing
                    Controls.Button {
                        text: qsTr("Save profile")
                        enabled: !editor.busy && nameField.text.length > 0
                        onClicked: editor.controller.library({operation:"save", profile:editor.profile(), previous:editor.previous})
                    }
                    Controls.Button {
                        text: qsTr("Export…")
                        enabled: !editor.busy && nameField.text.length > 0
                        onClicked: editor.controller.chooseProfileFile(false, editor.profile())
                    }
                    Controls.Button {
                        text: qsTr("Remove…")
                        enabled: !editor.busy && !!editor.previous && editor.entries.some(p => p.name === editor.previous.name)
                        onClicked: confirmDelete.open()
                    }
                }
            }
        }
        Flow {
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing
            Controls.Button {
                text: qsTr("Apply profile")
                highlighted: true
                enabled: editor.sameCard && !editor.busy && nameField.text.length > 0 &&
                         (editor.options?.outputs ?? []).includes(editor.outputs[route.currentIndex])
                onClicked: editor.controller.request(editor.slot, editor.cardId, "profile", editor.profile())
            }
            Controls.Button {
                text: qsTr("Apply limits only")
                enabled: editor.sameCard && !editor.busy
                onClicked: editor.controller.request(editor.slot, editor.cardId, "limits", editor.limits())
            }
            Controls.Button {
                text: qsTr("Cancel change")
                visible: editor.busy
                onClicked: editor.controller.cancel()
            }
        }
        Controls.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            text: !editor.sameCard ? qsTr("Mock source changed. Reopen profiles to apply to the current card.") :
                  editor.controller?.phase || editor.controller?.message || ""
        }
    }
}
