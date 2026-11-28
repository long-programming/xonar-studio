import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Kirigami.ApplicationWindow {
    id: window
    title: qsTr("Xonar Studio")
    width: 890
    height: 620
    minimumWidth: 400
    minimumHeight: 420
    visible: true
    pageStack.globalToolBar.style: Kirigami.ApplicationHeaderStyle.None
    readonly property var data: observer.snapshot
    readonly property var cards: data.cards ?? []
    property string selectedKey: ""
    function key(c) { return c.slot || c.id }
    readonly property var card: cards.find(c => key(c) === selectedKey) ?? cards[0] ?? ({})
    readonly property var session: card.session ?? ({})
    readonly property var outputs: session.outputs ?? []
    readonly property var unknown: qsTr("Unavailable")
    function textOf(v) { return v === null || v === undefined || v === "" ? unknown : String(v) }
    function listOf(values) { return values?.length ? values.join(" · ") : unknown }
    function toggle(v) { return v === true ? qsTr("On") : v === false ? qsTr("Off") : unknown }
    function paired(values, unit) {
        if (!values?.length) return unknown
        return (values.every(x => x === values[0]) ? values[0] : values.join(" / ")) + unit
    }
    function formatRate(rate) { return Number(rate) > 0 ? (Number(rate) / 1000) + " kHz" : unknown }
    function pcmText(pcm) {
        const entries = Object.entries(pcm ?? {})
        if (!entries.length) return unknown
        const active = entries.filter(v => v[1] !== "closed")
        if (!active.length) return qsTr("Closed")
        return active.map(v => {
            const val = k => v[1].match(new RegExp("(?:^|\\n)" + k + ": (\\S+)"))?.[1]
            return [v[0], val("format"), val("channels") ? val("channels") + " ch" : "", val("rate") ? formatRate(val("rate")) : ""].filter(Boolean).join(" · ")
        }).join("\n")
    }
    function outputLabel(raw) {
        return raw === "Headphones" ? qsTr("Rear headphones") : raw === "FP Headphones" ? qsTr("Front headphones") : textOf(raw)
    }
    function sinkState(raw) {
        return raw === "suspended" ? qsTr("Suspended") : raw === "running" ? qsTr("Running") : raw === "idle" ? qsTr("Idle") : textOf(raw)
    }
    HardwareSettingsDialog {
        id: hardwareDialog
        card: window.card
    }
    MockControlsDialog {
        id: mockDialog
        controller: observer.mockControls
        card: window.card
    }
    pageStack.initialPage: Kirigami.ScrollablePage {
        id: page
        title: qsTr("Device status")
        padding: Kirigami.Units.largeSpacing * 2
        ColumnLayout {
            width: page.availableWidth
            spacing: Kirigami.Units.largeSpacing * 1.3
            RowLayout {
                Layout.fillWidth: true
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0
                    Kirigami.Heading { level: 1; text: qsTr("Essence STX"); font.bold: true; font.pointSize: 23 }
                    Controls.Label {
                        text: observer.mock ? qsTr("Offline mock") : qsTr("Live hardware")
                        color: Qt.tint(Kirigami.Theme.backgroundColor, Qt.alpha(Kirigami.Theme.textColor, 0.73))
                    }
                }
                Controls.Button {
                    visible: !observer.mock && window.cards.length > 0
                    text: qsTr("Hardware settings…")
                    onClicked: hardwareDialog.open()
                }
                Controls.Button {
                    visible: observer.mock
                    enabled: window.cards.length > 0
                    text: qsTr("Mock controls…")
                    onClicked: mockDialog.open()
                }
                Controls.ComboBox {
                    visible: window.cards.length > 1
                    model: window.cards
                    textRole: "id"
                    currentIndex: window.cards.findIndex(c => window.key(c) === window.key(window.card))
                    onActivated: i => window.selectedKey = window.key(window.cards[i])
                    Accessible.name: qsTr("Displayed sound card")
                }
            }
            Kirigami.InlineMessage {
                Layout.fillWidth: true
                visible: !!window.data.errors?.length
                type: Kirigami.MessageType.Warning
                text: (window.data.errors ?? []).join("\n")
            }
            Kirigami.PlaceholderMessage {
                Layout.fillWidth: true
                Layout.topMargin: Kirigami.Units.gridUnit * 3
                visible: !window.cards.length
                icon.name: "audio-card"
                text: !window.data.cards ? qsTr("Reading device status…") : window.data.errors?.length ? qsTr("Status unavailable") : qsTr("No Essence STX found")
            }
            Controls.Pane {
                Layout.fillWidth: true
                visible: window.cards.length > 0
                padding: Kirigami.Units.largeSpacing * 2
                background: Rectangle {
                    color: Qt.tint(Kirigami.Theme.backgroundColor, Qt.alpha(Kirigami.Theme.highlightColor, 0.10))
                    radius: Kirigami.Units.cornerRadius
                    border.color: Qt.alpha(Kirigami.Theme.highlightColor, 0.32)
                }
                contentItem: RowLayout {
                    spacing: Kirigami.Units.largeSpacing * 1.5
                    Kirigami.Icon {
                        source: window.card.output?.includes("Headphones") ? "audio-headphones" : "audio-speakers"
                        implicitWidth: 42; implicitHeight: 42
                        color: Kirigami.Theme.activeTextColor
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        Controls.Label { text: qsTr("Analog output"); color: Qt.tint(Kirigami.Theme.backgroundColor, Qt.alpha(Kirigami.Theme.textColor, 0.73)) }
                        Kirigami.Heading { level: 2; font.pointSize: 18; text: window.outputLabel(window.card.output); Layout.fillWidth: true; wrapMode: Text.Wrap }
                    }
                    ColumnLayout {
                        Layout.maximumWidth: page.availableWidth * 0.36
                        spacing: 0
                        Controls.Label { text: qsTr("ALSA master"); Layout.alignment: Qt.AlignRight; color: Qt.tint(Kirigami.Theme.backgroundColor, Qt.alpha(Kirigami.Theme.textColor, 0.73)) }
                        Kirigami.Heading {
                            level: 2; font.pointSize: 18
                            text: window.paired(window.card.masterCdb?.map(x => (x / 100).toFixed(1)), " dB")
                            Layout.fillWidth: true
                            horizontalAlignment: Text.AlignRight
                            wrapMode: Text.Wrap
                        }
                    }
                }
            }
            GridLayout {
                visible: window.cards.length > 0
                Layout.fillWidth: true
                columns: page.availableWidth >= 660 ? 2 : 1
                columnSpacing: Kirigami.Units.largeSpacing * 1.3
                rowSpacing: columnSpacing
                uniformCellWidths: true
                Section {
                    heading: qsTr("Desktop routing"); iconName: "audio-card"
                    Reading { label: qsTr("Profile"); value: window.listOf(window.session.profiles) }
                    Reading { label: qsTr("Output route"); value: window.listOf(window.session.routes) }
                    Reading { label: qsTr("Graph clock"); value: window.formatRate(window.data.clock); divider: false }
                }
                Section {
                    heading: qsTr("Playback"); iconName: "media-playback-start"
                    Repeater {
                        model: window.outputs
                        delegate: ColumnLayout {
                            required property var modelData
                            Layout.fillWidth: true
                            spacing: Kirigami.Units.smallSpacing * 1.5
                            Reading { label: qsTr("Desktop volume"); value: window.paired(modelData.percent, "%") }
                            Reading { label: qsTr("Desktop mute"); value: window.toggle(modelData.muted) }
                            Reading { label: qsTr("Sink"); value: window.sinkState(modelData.state) + (modelData.default === true ? qsTr(" · Default") : ""); divider: false }
                        }
                    }
                    Controls.Label { visible: !window.outputs.length; text: window.card.session ? qsTr("No output sink in this profile") : qsTr("Desktop sink unavailable"); wrapMode: Text.Wrap; Layout.fillWidth: true }
                }
                Section {
                    heading: qsTr("Hardware"); iconName: "preferences-desktop-sound"
                    Reading { label: qsTr("Master mute"); value: window.toggle(typeof window.card.masterOn === "boolean" ? !window.card.masterOn : null) }
                    Reading { label: qsTr("Headphone band"); value: window.textOf(window.card.gain) }
                    Reading { label: qsTr("DAC filter"); value: window.textOf(window.card.filter) }
                    Reading { label: qsTr("De-emphasis"); value: window.toggle(window.card.deemphasis) }
                    Reading { label: qsTr("Playback PCM"); value: window.pcmText(window.card.pcm); divider: false }
                }
                Section {
                    heading: qsTr("Driver"); iconName: "cpu"
                    Reading { label: qsTr("Kernel module"); value: window.textOf(window.card.driver) }
                    Reading { label: qsTr("ALSA / PCI"); value: [window.card.id, window.card.slot].filter(Boolean).join(" · ") || window.unknown }
                    Reading { label: qsTr("Anti-pop"); detail: window.card.antipop?.stx_relay_antipop !== undefined ? qsTr("Trial driver default: disabled.") : qsTr("The loaded driver does not expose this parameter."); value: window.card.antipop?.stx_relay_antipop === "Y" ? qsTr("Enabled") : window.card.antipop?.stx_relay_antipop === "N" ? qsTr("Disabled") : window.unknown }
                    Reading { label: qsTr("Pre-switch delay"); detail: window.card.antipop?.stx_antipop_pre_ms !== undefined ? qsTr("Trial driver default: 300 ms before switching.") : qsTr("The loaded driver does not expose this parameter."); value: window.card.antipop?.stx_antipop_pre_ms !== undefined ? window.card.antipop.stx_antipop_pre_ms + " ms" : window.unknown }
                    Reading { label: qsTr("Post-switch delay"); detail: window.card.antipop?.stx_antipop_post_ms !== undefined ? qsTr("Trial driver default: 300 ms after switching.") : qsTr("The loaded driver does not expose this parameter."); value: window.card.antipop?.stx_antipop_post_ms !== undefined ? window.card.antipop.stx_antipop_post_ms + " ms" : window.unknown; divider: false }
                }
            }
        }
    }
}
