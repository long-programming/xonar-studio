import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

ColumnLayout {
    id: row
    required property string label
    required property string value
    property bool divider: true
    Layout.fillWidth: true
    spacing: Kirigami.Units.smallSpacing
    RowLayout {
        Layout.fillWidth: true
        spacing: Kirigami.Units.largeSpacing
        Controls.Label {
            text: row.label
            color: Qt.tint(Kirigami.Theme.backgroundColor, Qt.alpha(Kirigami.Theme.textColor, 0.73))
            Layout.fillWidth: true
            Layout.preferredWidth: 100
            wrapMode: Text.Wrap
        }
        Controls.Label {
            text: row.value
            textFormat: Text.PlainText
            horizontalAlignment: Text.AlignRight
            Layout.fillWidth: true
            Layout.preferredWidth: 138
            wrapMode: Text.Wrap
            Accessible.name: row.label + " " + row.value
        }
    }
    Kirigami.Separator { visible: row.divider; Layout.fillWidth: true; opacity: 0.55 }
}
