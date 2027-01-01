import SwiftUI

struct PhotoPlacesSection: View {
    @ObservedObject var places: InsightWorker

    var body: some View {
        Section {
            InsightProgressRow(worker: places, unit: "調べ済み", failure: "調べられなかった写真")
            InsightControls(
                worker: places,
                start: "撮影地の名前を調べる",
                resume: "続きを調べる",
                stop: "停止",
                identifier: "PlaceNames"
            )
        } header: {
            Text("撮影地の名前")
        } footer: {
            Text("""
            開始すると、写真の撮影場所の座標を Apple に送り、国、都道府県、市区町村などの名前を受け取ります。\
            送るのは約 500 m ごとに区切った範囲の中心で、写真は送りません。\
            開始するまでは何も送らず、調べ終えるか停止すると送信も終わります。
            """)
            .accessibilityIdentifier("placeNamesExplanation")
        }
        .task { await places.refresh() }
    }
}
