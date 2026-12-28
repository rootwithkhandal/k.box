import QtCore
import QtQuick
import QtQuick.Layouts
import KBox
import KBox.Ui

// Settings › Integrations: honest catalog of all 28 services from kbox_integrations::registry::CATALOG.
// Non-secret enable flags and the Obsidian vault path live in QtCore.Settings.
// API tokens, keys, and webhook URLs are stored strictly in the OS keyring through `Integrations`.
SettingsPage {
    id: root
    objectName: "integrationsPage"

    // Seam for tests: avoids opening an external browser or app.
    property var openUrl: url => Qt.openUrlExternally(url)
    signal addAccountRequested()
    signal notice(string text, bool error)

    title: qsTr("Integrations")
    lede: qsTr("Enable supported tools and store their API keys in your system keyring. Services without a public desktop API are marked clearly.")

    readonly property var catalog: {
        try { return JSON.parse(Integrations.catalogJson || "[]") } catch (e) { return [] }
    }
    readonly property var savedKeys: {
        try { return JSON.parse(Integrations.savedKeysJson || "{}") } catch (e) { return ({}) }
    }
    property var enabledMap: ({})
    property string expandedId: ""
    property string query: ""
    property string vaultDraft: ""
    property string linkError: ""
    property string linkErrorId: ""

    Settings {
        id: store
        location: AppInfo.settingsFile
        category: "integrations"
        property string enabledIds: "[]"
        property string obsidianVault: ""
    }

    function loadPrefs() {
        const map = {}
        try {
            const ids = JSON.parse(store.enabledIds || "[]")
            if (Array.isArray(ids)) {
                for (const id of ids) map[String(id)] = true
            }
        } catch (e) {}
        enabledMap = map
        vaultDraft = store.obsidianVault
    }

    function setEnabled(id, on) {
        const next = Object.assign({}, enabledMap)
        if (on) next[id] = true
        else delete next[id]
        enabledMap = next
        store.enabledIds = JSON.stringify(Object.keys(next).sort())
    }

    function isEnabled(id) {
        return enabledMap[id] === true
    }

    function isSaved(id) {
        return savedKeys[id] === true
    }

    function matchesQuery(entry) {
        const q = query.trim().toLowerCase()
        if (q === "") return true
        return entry.name.toLowerCase().includes(q)
            || entry.category.toLowerCase().includes(q)
            || entry.notes.toLowerCase().includes(q)
    }

    function itemsWithStatus(status) {
        return catalog.filter(entry => entry.status === status && matchesQuery(entry))
    }

    function badgeInfo(entry) {
        if (entry.status === "built_in") return { tone: "success", text: qsTr("Built in") }
        if (entry.status === "external") return { tone: "outline", text: qsTr("External app") }
        if (entry.status === "link") return { tone: "neutral", text: qsTr("Quick link") }
        if (entry.secretLabel !== "" && isSaved(entry.id)) return { tone: "success", text: qsTr("Key saved") }
        if (entry.needsVaultPath && store.obsidianVault.trim() !== "") return { tone: "success", text: qsTr("Configured") }
        if (isEnabled(entry.id)) return { tone: "accent", text: qsTr("Enabled") }
        return { tone: "neutral", text: qsTr("Ready") }
    }

    function openValidatedLink(entry, raw) {
        const url = Integrations.validateLink(entry.id, raw)
        if (url === "") {
            linkErrorId = entry.id
            linkError = qsTr("Enter a valid link or value for %1.").arg(entry.name)
            return
        }
        linkErrorId = ""
        linkError = ""
        openUrl(url)
    }

    onVisibleChanged: {
        if (visible) {
            loadPrefs()
            Integrations.refreshKeys()
        }
    }
    Component.onCompleted: {
        loadPrefs()
        Integrations.refreshKeys()
    }

    Connections {
        target: Integrations
        function onSecretResult(id, ok, message) {
            root.notice(message, !ok)
            if (ok && root.expandedId === id) {
                root.expandedId = ""
            }
        }
    }

    // Search filter
    SearchField {
        Layout.fillWidth: true
        placeholderText: qsTr("Filter integrations")
        text: root.query
        onTextChanged: root.query = text
    }

    // Built-in services
    SettingGroup {
        visible: root.itemsWithStatus("built_in").length > 0
        title: qsTr("Built in")
        subtitle: qsTr("Included directly inside k.box. Add email accounts from Settings › Accounts.")
        SettingCard {
            Repeater {
                model: root.itemsWithStatus("built_in")
                delegate: SettingRow {
                    required property var modelData
                    readonly property var badge: root.badgeInfo(modelData)
                    title: modelData.name
                    description: modelData.notes
                    tags: Badge { tone: badge.tone; text: badge.text }
                    Button {
                        visible: modelData.usesAccountFlow
                        size: "sm"
                        text: qsTr("Add account")
                        onClicked: root.addAccountRequested()
                    }
                }
            }
        }
    }

    // Library-ready integrations (connectable)
    SettingGroup {
        visible: root.itemsWithStatus("ready").length > 0
        title: qsTr("Ready to connect")
        subtitle: qsTr("Toggle an integration on or off. Secrets are saved in your system keyring, never in plain text settings.")
        SettingCard {
            Repeater {
                model: root.itemsWithStatus("ready")
                delegate: ColumnLayout {
                    id: readyWrap
                    required property int index
                    required property var modelData
                    readonly property var badge: root.badgeInfo(modelData)
                    readonly property bool expanded: root.expandedId === modelData.id
                    readonly property bool configurable: modelData.secretLabel !== "" || modelData.needsVaultPath
                    Layout.fillWidth: true
                    spacing: 0

                    SettingRow {
                        divider: readyWrap.index > 0
                        title: readyWrap.modelData.name
                        description: readyWrap.modelData.notes
                        tags: Badge { tone: readyWrap.badge.tone; text: readyWrap.badge.text }
                        Button {
                            visible: readyWrap.configurable
                            size: "sm"
                            variant: readyWrap.expanded ? "primary" : "secondary"
                            text: readyWrap.expanded ? qsTr("Hide")
                                : (readyWrap.modelData.secretLabel !== "" && root.isSaved(readyWrap.modelData.id)) ? qsTr("Manage key")
                                : qsTr("Connect")
                            onClicked: root.expandedId = readyWrap.expanded ? "" : readyWrap.modelData.id
                        }
                        Switch {
                            text: qsTr("Enable %1").arg(readyWrap.modelData.name)
                            hideLabel: true
                            checked: root.isEnabled(readyWrap.modelData.id)
                            onToggled: root.setEnabled(readyWrap.modelData.id, checked)
                        }
                    }

                    // Full-width keyring / vault editor below the row when expanded.
                    ColumnLayout {
                        visible: readyWrap.expanded && readyWrap.configurable
                        Layout.fillWidth: true
                        Layout.leftMargin: 16
                        Layout.rightMargin: 16
                        Layout.bottomMargin: 14
                        spacing: 8

                        // Keyring secret editor
                        RowLayout {
                            visible: readyWrap.modelData.secretLabel !== ""
                            Layout.fillWidth: true
                            spacing: 8
                            TextField {
                                id: secretInput
                                Layout.fillWidth: true
                                hideLabel: true
                                label: readyWrap.modelData.secretLabel
                                placeholderText: readyWrap.modelData.secretHint
                                echoMode: TextInput.Password
                                enabled: !Integrations.busy
                            }
                            Button {
                                size: "sm"
                                variant: "primary"
                                text: qsTr("Save in keyring")
                                enabled: !Integrations.busy && secretInput.text.trim() !== ""
                                onClicked: {
                                    const value = secretInput.text
                                    secretInput.text = ""
                                    Integrations.saveSecret(readyWrap.modelData.id, value)
                                }
                            }
                            Button {
                                visible: root.isSaved(readyWrap.modelData.id)
                                size: "sm"
                                variant: "danger"
                                text: qsTr("Remove")
                                enabled: !Integrations.busy
                                onClicked: Integrations.clearSecret(readyWrap.modelData.id)
                            }
                        }

                        // Obsidian local vault path (non-secret)
                        RowLayout {
                            visible: readyWrap.modelData.needsVaultPath
                            Layout.fillWidth: true
                            spacing: 8
                            TextField {
                                id: vaultInput
                                Layout.fillWidth: true
                                hideLabel: true
                                label: qsTr("Obsidian vault folder")
                                placeholderText: qsTr("Path to your local Obsidian vault folder")
                                text: root.vaultDraft
                                onTextChanged: root.vaultDraft = text
                            }
                            Button {
                                size: "sm"
                                variant: "primary"
                                text: qsTr("Save path")
                                onClicked: {
                                    store.obsidianVault = root.vaultDraft.trim()
                                    root.notice(qsTr("Obsidian vault path saved."), false)
                                    root.expandedId = ""
                                }
                            }
                        }

                        Label {
                            visible: readyWrap.modelData.secretLabel !== ""
                            Layout.fillWidth: true
                            wrapMode: Text.WordWrap
                            style: Theme.text.caption
                            color: Theme.fgSubtle
                            text: qsTr("Stored in your system keyring. k.box never writes API tokens to plain text files.")
                        }
                    }
                }
            }
        }
    }

    // Validated link launchers
    SettingGroup {
        visible: root.itemsWithStatus("link").length > 0
        title: qsTr("Quick links")
        subtitle: qsTr("Validated links that open the official website or app outside k.box.")
        SettingCard {
            Repeater {
                model: root.itemsWithStatus("link")
                delegate: ColumnLayout {
                    id: linkWrap
                    required property int index
                    required property var modelData
                    readonly property var badge: root.badgeInfo(modelData)
                    readonly property bool hasPrompt: modelData.linkPrompt !== ""
                    readonly property bool expanded: root.expandedId === modelData.id
                    Layout.fillWidth: true
                    spacing: 0

                    SettingRow {
                        divider: linkWrap.index > 0
                        title: linkWrap.modelData.name
                        description: linkWrap.modelData.notes
                        tags: Badge { tone: linkWrap.badge.tone; text: linkWrap.badge.text }
                        Button {
                            visible: linkWrap.modelData.launchUrl !== ""
                            size: "sm"
                            text: qsTr("Open")
                            trailingIcon: "external"
                            onClicked: root.openUrl(linkWrap.modelData.launchUrl)
                        }
                        Button {
                            visible: linkWrap.hasPrompt
                            size: "sm"
                            variant: linkWrap.expanded ? "primary" : "secondary"
                            text: linkWrap.expanded ? qsTr("Hide") : qsTr("Open link")
                            onClicked: {
                                root.linkErrorId = ""
                                root.linkError = ""
                                root.expandedId = linkWrap.expanded ? "" : linkWrap.modelData.id
                            }
                        }
                    }

                    RowLayout {
                        visible: linkWrap.expanded && linkWrap.hasPrompt
                        Layout.fillWidth: true
                        Layout.leftMargin: 16
                        Layout.rightMargin: 16
                        Layout.bottomMargin: 14
                        spacing: 8
                        TextField {
                            id: linkInput
                            Layout.fillWidth: true
                            hideLabel: true
                            label: linkWrap.modelData.name
                            placeholderText: linkWrap.modelData.linkPrompt
                            error: root.linkErrorId === linkWrap.modelData.id ? root.linkError : ""
                        }
                        Button {
                            size: "sm"
                            variant: "primary"
                            text: qsTr("Open")
                            trailingIcon: "external"
                            onClicked: root.openValidatedLink(linkWrap.modelData, linkInput.text)
                        }
                    }
                }
            }
        }
    }

    // External-only apps (no fake stubs)
    SettingGroup {
        visible: root.itemsWithStatus("external").length > 0
        title: qsTr("External apps only")
        subtitle: qsTr("These services do not offer a public standard desktop API yet. Use their official app directly.")
        SettingCard {
            Repeater {
                model: root.itemsWithStatus("external")
                delegate: SettingRow {
                    required property var modelData
                    readonly property var badge: root.badgeInfo(modelData)
                    title: modelData.name
                    description: modelData.notes
                    tags: Badge { tone: badge.tone; text: badge.text }
                }
            }
        }
    }
}
