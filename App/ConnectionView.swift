import SuwopShell
import SwiftUI

struct ConnectionView: View {
    @ObservedObject var model: LibraryModel
    @Environment(\.dismiss) private var dismiss
    @State private var address = ""
    @State private var key = ""
    @State private var allowHTTP = false
    @State private var showAmazonLogin = false
    @State private var reconnectingAmazonScope: String?
    @State private var copyDestination: GalleryDestinationKey?
    @State private var renaming: GalleryDestinationKey?
    @State private var connectionName = ""
    @State private var loadingSavedKey = false
    @State private var loadingAmazon = false
    @State private var amazonError: String?
    @State private var keyError: String?
    @State private var connecting: String?
    var body: some View {
        NavigationStack {
            Form {
                Section("Amazon Photos（日本）") {
                    Button(model.amazonConnections.isEmpty ? "Amazon Photosにログイン" : "別のアカウントを追加") {
                        reconnectingAmazonScope = nil
                        showAmazonLogin = true
                    }
                    .disabled(model.isBusy).accessibilityIdentifier("connectAmazonPhotos")
                    #if SUWOP_PROVIDER_CONFIG_ACCEPTANCE
                        .disabled(true)
                    #endif
                    if model.amazonConnections.isEmpty {
                        Button("保存済みのAmazon認証で再接続") { reconnectAmazon() }
                            .disabled(model.isBusy || loadingAmazon)
                            .accessibilityIdentifier("reconnectSavedAmazonPhotos")
                        #if SUWOP_PROVIDER_CONFIG_ACCEPTANCE
                            .disabled(true)
                        #endif
                    }
                    if let amazonError {
                        Text(amazonError).foregroundStyle(.red)
                    }
                    ForEach(model.amazonConnections, id: \.scope) { connection in
                        let destination = GalleryDestinationKey(provider: .amazon, scope: connection.scope)
                        connectionRow(destination) {
                            if !model.isActiveConnection(destination) {
                                Button("標準の接続に設定") {
                                    sendConnectionAction("activateAmazonConnection", destination.scope)
                                }
                            }
                            Button("このアカウントに再ログイン") {
                                reconnectingAmazonScope = destination.scope
                                showAmazonLogin = true
                            }
                            Button("接続を解除", role: .destructive) {
                                sendConnectionAction("disconnectAmazonConnection", destination.scope)
                            }
                        }
                    }
                    if !model.amazonConnections.isEmpty, model.view?.amazonConnection == nil {
                        Text("標準のAmazon Photosアカウントがありません。アカウントの「標準の接続に設定」を選んでください。")
                            .font(.caption).foregroundStyle(.orange)
                    }
                    if model.view?.amazonConnection != nil {
                        Text("CookieはKeychainに保存されています。").font(.caption)
                        Button("標準の接続のアップロード結果を再確認") {
                            model.send(["type": .string("resolveAmazonUploads"), "id": .string(UUID().uuidString)])
                        }.disabled(model.isBusy)
                    }
                    Text("原本の閲覧・コピーとお気に入りに対応します。非対応形式は変換せず停止し、元の原本を残します。Live Photoの組や補助データはAmazon側での保持を確認できるまで転送しません。")
                        .font(.caption).foregroundStyle(.secondary)
                }
                Section("Immich") {
                    TextField("https://immich.example.com", text: $address)
                    #if os(iOS)
                        .textInputAutocapitalization(.never).autocorrectionDisabled().keyboardType(.URL)
                    #endif
                    SecureField("API キー", text: $key)
                    if let settings = model.connection, key.isEmpty {
                        Button(loadingSavedKey ? "保存済みのキーを読込中…" : "保存済みのImmich APIキーを読み込む") {
                            loadSavedKey(settings.credentialID)
                        }.disabled(loadingSavedKey || model.isBusy)
                        #if SUWOP_PROVIDER_CONFIG_ACCEPTANCE
                            .disabled(true)
                        #endif
                    }
                    if let keyError {
                        Text(keyError).font(.caption).foregroundStyle(.red)
                    }
                    Toggle("HTTP 接続を許可（暗号化なし）", isOn: $allowHTTP)
                    if allowHTTP {
                        Text("HTTP では API キーと写真が暗号化されません。信頼できるネットワークでのみ使用してください。")
                            .font(.caption).foregroundStyle(.orange)
                    }
                    if model.connection != nil {
                        Button("別のImmich接続として追加") { saveImmich(adding: true) }
                            .accessibilityIdentifier("addImmichConnection").disabled(immichInputDisabled)
                    }
                    Button(model.connection == nil ? "接続を確認して保存" : "選択中の接続を置き換える") {
                        saveImmich(adding: false)
                    }
                    .accessibilityIdentifier("immichSave").disabled(immichInputDisabled)
                    if connecting != nil, model.isBusy {
                        HStack(spacing: 10) {
                            ProgressView()
                            Text("接続を確認中…").foregroundStyle(.secondary)
                        }
                    }
                    if let version = model.serverVersion {
                        Text("接続中: Immich \(version)").font(.caption)
                    }
                }
                if !model.configuredImmich.isEmpty {
                    Section("Immich の保存先") {
                        ForEach(model.configuredImmich, id: \.scope) { connection in
                            let destination = GalleryDestinationKey(provider: .immich, scope: connection.scope)
                            connectionRow(destination) {
                                if !model.isActiveConnection(destination) {
                                    Button("標準の接続に設定") {
                                        model.changeImmichConnection(
                                            "activateImmichConnection",
                                            scope: destination.scope
                                        )
                                    }
                                }
                                Button("接続を解除", role: .destructive) {
                                    model.changeImmichConnection("disconnectImmichConnection", scope: destination.scope)
                                }
                            }
                        }
                    }
                }
                Section {
                    Button("写真へのアクセスを許可・一覧を更新") { model.refresh(requestPermission: true) }.disabled(model.isBusy)
                    #if SUWOP_PROVIDER_CONFIG_ACCEPTANCE
                        .disabled(true)
                    #endif
                } header: {
                    Text("Apple Photos")
                } footer: {
                    Text("この端末の写真ライブラリを参照します。iCloud へのログインは不要です。初回はメタデータのみ取得し、原本照合はメニューから実行します。")
                }
                DisclosureGroup("必要な権限と保存先") {
                    Group {
                        Text(
                            "API キーには写真の検索・表示・原本取得、ユーザー情報・サーバーバージョン参照の権限が必要です。コピーにはアップロードとメタデータ更新の権限も必要です。"
                        )
                        Text("Immich からの移動には削除と assetFile.read の権限も必要です。assetFile.read がない場合はコピーのみです。")
                        Text("Immichの編集後の画像を共有するには、原本取得に加えて編集系列の参照権限が必要です。画像と撮影日時・位置をPNGへ書き出します。")
                        Text("Immich 3.2以降のゴミ箱操作には、写真の参照・削除・検索とユーザー設定の参照権限が必要です。保持設定を確認できない場合は削除を止めます。")
                        Text("API キーは Keychain、照合結果と転送記録はアプリ内に保存します。RAW・JPEG・動画は原本のまま転送します。")
                        Text("Live Photo、編集・補助データ付き、バースト、Immich External Library はコピーのみです。永久削除は行いません。")
                    }.font(.caption).foregroundStyle(.secondary)
                }
                if model.connection != nil {
                    Section {
                        Button("Immich の接続を解除", role: .destructive) { model.disconnect()
                            key = ""
                        }
                        .disabled(model.isBusy)
                    }
                }
            }
            .formStyle(.grouped).navigationTitle("接続設定")
            .sheet(isPresented: $showAmazonLogin) {
                AmazonLoginView { account in
                    model.configureAmazon(account, replacing: reconnectingAmazonScope)
                }
                .libraryErrorAlert(model)
            }
            .alert(
                "接続の名前",
                isPresented: Binding(
                    get: { renaming != nil },
                    set: {
                        if !$0 {
                            renaming = nil
                        }
                    }
                ),
                presenting: renaming
            ) { destination in
                TextField("名前", text: $connectionName)
                Button("保存") { model.updateConnectionName(destination, name: connectionName) }
                    .disabled(connectionName.trimmingCharacters(in: .whitespacesAndNewlines).unicodeScalars.count > 60)
                Button("キャンセル", role: .cancel) {}
            } message: { _ in
                Text("60文字以内で入力します。空欄にすると標準の表示名に戻ります。")
            }
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("閉じる") { dismiss() } } }
            .sheet(isPresented: Binding(
                get: { copyDestination != nil }, set: {
                    if !$0 {
                        copyDestination = nil
                    }
                }
            )) {
                if let copyDestination {
                    AutomaticCopySettings(model: model, destination: copyDestination)
                }
            }
            .onChange(of: isConnected) { _, connected in
                if connected {
                    dismiss()
                }
            }
            .onChange(of: model.isBusy) { _, busy in
                if !busy {
                    connecting = nil
                }
            }
            .onAppear {
                if let settings = model.connection {
                    address = settings.address
                    allowHTTP = settings.allowHTTP
                }
            }
        }
        .libraryErrorAlert(model)
        #if os(macOS)
            .frame(minWidth: 540, minHeight: 600)
        #endif
    }

    private var immichInputDisabled: Bool {
        model.isBusy || address.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ||
            key.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private var isConnected: Bool {
        model.configuredImmich.contains { $0.settings.credentialID == connecting }
    }

    private func saveImmich(adding: Bool) {
        connecting = model.configure(address: address, apiKey: key, allowHTTP: allowHTTP, adding: adding)
    }

    private func sendConnectionAction(_ type: String, _ scope: String) {
        model.send(["type": .string(type), "scope": .string(scope)])
    }

    private func connectionRow(
        _ destination: GalleryDestinationKey,
        @ViewBuilder actions: () -> some View
    ) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 3) {
                Text(model.connectionTitle(destination))
                if model.isActiveConnection(destination) {
                    Text("標準の接続").font(.caption).foregroundStyle(.secondary)
                }
            }
            Spacer()
            Menu {
                Button("自動コピーと原本の確認…") { copyDestination = destination }
                    .accessibilityIdentifier("automaticCopySettings")
                Button("名前を変更") {
                    connectionName = model.view?.connectionNames.first { $0.key == destination }?.name ?? ""
                    renaming = destination
                }
                actions()
            } label: {
                Image(systemName: "ellipsis.circle")
            }
            .accessibilityLabel(model.connectionTitle(destination) + "の接続操作")
            .accessibilityIdentifier("connectionOptions")
            .disabled(model.isBusy)
        }
    }

    private func reconnectAmazon() {
        loadingAmazon = true
        amazonError = nil
        Task {
            defer { loadingAmazon = false }
            do {
                let account = try await NativeKeychainRead.run { try AmazonCredentials.unambiguousSavedAccount() }
                model.configureAmazon(account)
            } catch { amazonError = error.userFacingMessage }
        }
    }

    private func loadSavedKey(_ account: String) {
        loadingSavedKey = true
        keyError = nil
        Task {
            defer { loadingSavedKey = false }
            do {
                key = try await NativeKeychainRead.run { try Credentials.read(account) }
            } catch { keyError = error.userFacingMessage }
        }
    }
}
