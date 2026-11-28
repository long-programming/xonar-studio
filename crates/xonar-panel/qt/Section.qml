import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Controls.Pane {
    id: section
    required property string heading
    required property string iconName
    default property alias rows: stack.data
    Layout.fillWidth: true
    Layout.alignment: Qt.AlignTop
    padding: Kirigami.Units.largeSpacing * 2
    background: Rectangle {
        color: Kirigami.Theme.backgroundColor
        border.color: Qt.alpha(Kirigami.Theme.textColor, 0.16)
        radius: Kirigami.Units.cornerRadius
    }
    contentItem: ColumnLayout {
        spacing: Kirigami.Units.largeSpacing
        RowLayout {
            spacing: Kirigami.Units.smallSpacing * 2
            Kirigami.Icon { source: section.iconName; implicitWidth: 20; implicitHeight: 20; color: Kirigami.Theme.activeTextColor }
            Kirigami.Heading { text: section.heading; level: 3; font.pointSize: 13; font.weight: Font.DemiBold; Layout.fillWidth: true }
        }
        ColumnLayout { id: stack; Layout.fillWidth: true; spacing: Kirigami.Units.smallSpacing * 1.5 }
    }
}
