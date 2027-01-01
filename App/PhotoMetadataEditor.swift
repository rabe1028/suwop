import MapKit
import SuwopShell
import SwiftUI

struct PhotoMetadataEditor: View {
    let target: MetadataTarget
    @ObservedObject var model: LibraryModel
    var placeSearch: (@MainActor (String) async throws -> [MKMapItem])?
    @Environment(\.dismiss) private var dismiss
    @State private var field = "date"
    @State private var localDate: String
    @State private var zone = "UTC"
    @State private var occurrence = ""
    @State private var latitude: String
    @State private var longitude: String
    @State private var descriptions: DescriptionDrafts
    @State private var submitting = false
    @State private var showMap = false
    @Environment(\.colorScheme) private var colorScheme
    @State private var failure: String?

    init(
        target: MetadataTarget,
        model: LibraryModel,
        placeSearch: (@MainActor (String) async throws -> [MKMapItem])? = nil
    ) {
        self.target = target
        self.model = model
        self.placeSearch = placeSearch
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = TimeZone(secondsFromGMT: 0)
        formatter.dateFormat = "yyyy-MM-dd'T'HH:mm:ss"
        _localDate = State(initialValue: formatter.string(from: target.capturedAt ?? Date()))
        _latitude = State(initialValue: target.location.map { String($0.latitude) } ?? "")
        _longitude = State(initialValue: target.location.map { String($0.longitude) } ?? "")
        _descriptions = State(initialValue: model.descriptionDrafts(of: target))
    }

    var body: some View {
        NavigationStack {
            Form {
                Section("変更する保存先") {
                    Text(target.provider.title)
                    Text("選択した保存先だけに反映します。原本ファイルのEXIFを書き換える操作ではありません。")
                        .font(.caption)
                    if let reason = target.disabledReason {
                        Text(reason).foregroundStyle(.orange)
                    }
                }
                Section("変更する情報") {
                    Picker("項目", selection: $field) {
                        Text("日時").tag("date")
                        Text("位置情報").tag("location")
                        Text("説明").tag("description")
                    }.pickerStyle(.segmented).accessibilityIdentifier("metadataField")
                    if field == "date" {
                        dateFields
                    } else if field == "location" {
                        locationFields
                    } else {
                        DescriptionFields(provider: target.provider, drafts: $descriptions, read: readDescription)
                    }
                }.disabled(submitting || model.isBusy || target.disabledReason != nil)
                MetadataHistorySection(target: target, model: model) {
                    if $0.changesDescription {
                        descriptions.discard()
                    }
                }
                if let failure {
                    Text(failure).foregroundStyle(.red)
                }
                if submitting || model.isBusy {
                    ProgressView(model.status)
                }
            }.scrollDismissesKeyboard(.immediately)
                .navigationTitle("メタデータ")
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("閉じる") { dismiss() }.disabled(submitting) }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("保存") { save() }.disabled(!canSave)
                            .accessibilityIdentifier("saveMetadata")
                    }
                }
                .sheet(isPresented: $showMap) {
                    MetadataLocationPicker(selected: { lat, lon in
                        latitude = String(lat)
                        longitude = String(lon)
                    }, searchPlaces: placeSearch).preferredColorScheme(colorScheme)
                }
                .onChange(of: model.thumbnailGeneration) {
                    let keys = Set(target.keys)
                    if model.details.first(where: { keys.isSubset(of: $0.members.map(\.key)) }) == nil {
                        descriptions = DescriptionDrafts(DescriptionSource(target, in: []))
                        localDate = ""
                        latitude = ""
                        longitude = ""
                        showMap = false
                        dismiss()
                    }
                }
        }
        .onChange(of: model.descriptionSource(of: target)) { _, reported in
            if let reported {
                descriptions.follow(reported)
            }
        }
        #if os(macOS)
        .frame(minWidth: 520, minHeight: 520)
        #endif
    }

    @ViewBuilder
    private var dateFields: some View {
        TextField("現地日時 YYYY-MM-DDTHH:MM:SS", text: $localDate).accessibilityIdentifier("metadataDate")
        TextField("IANAタイムゾーン（例 Asia/Tokyo）", text: $zone).accessibilityIdentifier("metadataTimeZone")
        Picker("夏時間で二度ある時刻", selection: $occurrence) {
            Text("重複時は保存せず確認").tag("")
            Text("先の時刻").tag("earlier")
            Text("後の時刻").tag("later")
        }.accessibilityIdentifier("metadataOccurrence")
        Text("入力した現地日時を指定の地域で解釈します。存在しない日時や未指定の重複時刻は保存しません。")
            .font(.caption)
        if target.provider == .apple {
            Text("Photosには絶対日時を保存します。タイムゾーン名はこのアプリの変更記録に保存します。")
                .font(.caption)
        } else if target.provider == .immich {
            Text("指定した地域で解釈した撮影時刻を保存します。Immichのタイムゾーン表示はGPSから再計算される場合があります。入力した地域名は変更記録に残し、保存先の表示とは区別します。")
                .font(.caption).accessibilityIdentifier("metadataDateZoneNotice")
        }
    }

    @ViewBuilder
    private var locationFields: some View {
        TextField("緯度（-90〜90）", text: $latitude).accessibilityIdentifier("metadataLatitude")
        TextField("経度（-180〜180）", text: $longitude).accessibilityIdentifier("metadataLongitude")
        Button("地図・地名から選ぶ") { showMap = true }.accessibilityIdentifier("metadataChoosePlace")
        if target.canRemoveLocation {
            Button("ライブラリの位置情報を削除", role: .destructive) { submit(["type": .string("removeLocation")]) }
        }
        if target.provider == .immich {
            Text("Immichは位置変更に伴いタイムゾーン表示を再計算する場合があります。撮影した瞬間は変更しません。位置を戻しても以前のタイムゾーン表示には戻らない場合があります。")
                .font(.caption).accessibilityIdentifier("metadataLocationZoneNotice")
        }
        Text("ライブラリの位置情報を変更します。共有する原本のEXIFには元の位置情報が残る場合があります。")
            .font(.caption)
    }

    private var canSave: Bool {
        !submitting && !model.isBusy && target.disabledReason == nil
            && (field != "description" || descriptions.selected.change != nil)
    }

    private func save() {
        switch field {
        case "date": submit([
                "type": .string("capturedAt"),
                "local": .string(localDate),
                "zone": .string(zone),
                "occurrence": occurrence.isEmpty ? .null : .string(occurrence),
            ])
        case "location": submit([
                "type": .string("location"),
                "latitude": .string(latitude),
                "longitude": .string(longitude),
            ])
        default:
            if let edit = descriptions.edit(for: target) {
                submit(edit) { [text = descriptions.selected.text] in descriptions.selected.saved(text) }
            }
        }
    }

    private func submit(_ values: [String: JSONValue]) {
        do {
            var payload = values
            let type = payload.removeValue(forKey: "type") ?? .null
            let wire: JSONValue = .object(["type": type, "data": payload.isEmpty ? .null : .object(payload)])
            try submit(wire.decode(MetadataEdit.self))
        } catch { failure = error.userFacingMessage }
    }

    private func submit(_ edit: MetadataEdit, saved: @escaping @MainActor () -> Void = {}) {
        failure = nil
        submitting = true
        model.editMetadata(target, edit: edit) { success in
            submitting = false
            if success {
                saved()
            } else {
                failure = model.errorMessage ?? "保存結果を確認してください。再送は行いません。"
            }
        }
    }

    private func readDescription() {
        failure = nil
        submitting = true
        model.readMetadata(target) { success in
            submitting = false
            if success {
                descriptions.finishedReading()
            } else {
                failure = model.errorMessage ?? "保存先の説明を読み込めませんでした。"
            }
        }
    }
}
