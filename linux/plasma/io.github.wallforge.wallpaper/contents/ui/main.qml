import QtQuick
import org.kde.plasma.plasmoid
import org.kde.pipewire as PipeWire
import org.kde.taskmanager as TaskManager

WallpaperItem {
    id: root

    Rectangle {
        anchors.fill: parent
        color: "#0b0f17"
    }

    TaskManager.ScreencastingRequest {
        id: screencast
        uuid: root.configuration.windowUuid || ""
    }

    PipeWire.PipeWireSourceItem {
        id: pwItem
        anchors.fill: parent
        nodeId: screencast.nodeId
        objectSerial: screencast.objectSerial
        allowDmaBuf: true
        visible: nodeId > 0
    }
}
