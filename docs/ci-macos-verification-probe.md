# macOSで検証できる範囲の試験

`make mac-verification-probe` は ARM64 macOS の単体テストを実行する。Rustのホストビルド、プロジェクト生成、Xcodeのテストビルド、XCTest実行のログと秒数を `DerivedData/MacVerification/result.*/` に記録する。試験ブランチのActionsでは、このディレクトリを同じPRのiOS検証と同じcheckout SHAにひもづけて保存する。キュー時間は各ジョブの作成からrunner割り当てまでとし、実行時間と別に集計する。

- 外部取り込みは `ExternalImportStagingTests` の既存2件を同じテストソースで実行する。アプリ本体と同じ `ExternalImportStaging`、`ExternalImportInspection`、Rustの `FileHashRequest` を使う。既存のケースで新しい所有者から同じバイト列を読めることと、シンボリックリンク・空ファイルが拒否されることを確認する。追加の対照は同じ長さのデータを壊して拒否を確認し、元ファイルも照合する。`AppleShell` のキャンセルと実PhotoKit取り込みは既存のiOSゲートで検証する。
- 進捗表示は準備中／転送中と標準／AX3の4組を、実際の `PhotoOperationStatusContent` とiOSプレビューで使うfixtureから描画する。AppKitのオフスクリーン描画を用い、幅402 pt・高さ270 pt・3倍・日本語ロケール・ライト外観で固定する。Macの画像は `mac-viewer-*.png` としてiOS基準画像とは別の成果物に保存する。AX3では同じラベルをスクロール領域の外でも描画し、文字行の高さを照合する。最終行が全て欠ける対照と末尾3ピクセルが欠ける対照を別のPNGに保存する。
- macOSではAX3のスクロール配置を描画できる。ローカルで標準とAX3の文字自体は同じ高さだった。iOSでの文字拡大、スクロール操作、停止ボタンへの到達、UIKit、画面全体、実再生は既存iOSの検証範囲。Mac側は部品の描画とテキスト配置の試験に限定する。

## 次の候補

下表の秒数はローカルの合格済み `cba4ba2`、Xcode 27.2、iOS 26.4.1のXCResultを整数秒に丸めたもの。時間は優先順位の参考に使った。各行の左欄は将来下位層でも検証できる部分。第一段階では全件を従来のiOSゲートで実行する。

| ImmichVisibilityUITests | 秒 | 下位層・直接描画の候補 | iOSに残す確認 |
| --- | ---: | --- | --- |
| `testAX3LinkedSelectedObservationGuidanceAndActionsRemainReachable` | 73 | 選択原本の表示先ラベルと操作結果の独立性 | AX3で案内と操作に到達できること |
| `testAX3SelectedVideoDisclosureCancelLockAndExplicitArchive` | 130 | 開示文と対象原本、ロックとアーカイブの別契約 | AX3でスクロールし、取消と各操作を実行できること |
| `testAX3UnsupportedWriteServerKeepsPreviewAndCloseReachableAfterScrolling` | 30 | 書き込み不可かつ読み取り可能という状態 | AX3でスクロール後にプレビュー・閉じる操作が届くこと |
| `testActualAX3NativeDisclosureAndBothActionsRemainReachable` | 91 | 開示文、継続アクセスの意味、物理原本の範囲 | ネイティブ確認の両ボタン、文字の重なりと到達性 |
| `testBackgroundDuringConfirmationCancelsNativeSheetAndDoesNotCreateIntent` | 32 | 取消後の意図なし・遅着コールバック無効 | 実際のバックグラウンド移行でシートが消え、復帰後に露出しないこと |
| `testGalleryDisplayedSourceLockThenExplicitArchiveNeverRestoresAlbums` | 64 | 表示中の原本だけが対象、アルバム復元なし | 表示中の原本に対するネイティブのロックと明示アーカイブ |
| `testInteractiveConfirmationDismissalDoesNotCreateIntentOrMutation` | 33 | 永続意図・変更なし | シートをジェスチャで閉じる操作 |
| `testLinkedSelectedObservationDoesNotReplaceTheUnknownOperationResult` | 43 | 観測を追加しても未確定の元操作を置換しないこと | 一覧から原本を検査する経路と再実行ボタンの不在 |
| `testLiveSourceHasVisibleUnsupportedReasonAndCannotOpenMutation` | 7 | Live原本の非対応判定と開示文 | 理由の実画面表示と変更シートが開かないこと |
| `testLostResponseHistoryIsInspectOnlyAndBackgroundHidesVisiblePrivateRaster` | 39 | 不明結果の再送禁止と検査のみの状態 | 実際の背景化で保護画像と名前が消えること |
| `testNativeConfirmationCancelLeavesOriginalAndHasNoDurableIntent` | 30 | 原本・永続意図・送信の不変性 | ネイティブの取消が原本表示へ戻る経路 |
| `testSelectedVideoCancelThenLockAndExplicitArchive` | 93 | 選択動画の操作対象、取消、送信順 | 動画フォームの本物の操作と取消 |
| `testSelectedVideoExplicitTimelineDoesNotChooseAdjacentArchive` | 36 | TimelineとArchiveの別ルートを表にして検証 | 隣接したボタンを取り違えない実タップ |
| `testSelectedVideoLostResponseKeepsUnknownInspectOnlyWithoutReplay` | 35 | 永続結果・HTTP再送なし・検査のみ | 動画の画面で再生ボタンが出ず、検査ができること |
| `testTimelineDestinationDoesNotInvokeTheAdjacentArchiveAction` | 60 | TimelineとArchiveの命令の境界 | ネイティブ画面で実タップがTimelineを選ぶこと |
| `testUnsupportedWriteServerDisablesOrdinaryLockBeforeAnyPIN` | 12 | 書き込み能力とPIN要求のガード | 通常画面でボタンが無効でありPINが出ないこと |
| `testUnsupportedWriteServerKeepsPINReadingAndLockedPreviewAvailable` | 36 | 書き込み不可でも認証・読み取りを保つ状態 | PIN入力とロック済み原本プレビューの実経路 |

| OrganizationUITests | 秒 | 下位層・直接描画の候補 | iOSに残す確認 |
| --- | ---: | --- | --- |
| `testAX3ActualOrganizationNavigationAndRevocation` | 132 | グループ投影、座標・原本判定、取消後の名称や項目欠落 | AX3の閲覧と各グループの遷移、表示中の権限取消で隠れること |
| `testActualOrganizationNavigationAndRevocation` | 84 | 上と同じ。地図の座標は投影契約にも保持 | 通常文字のグループ遷移・プレビュー・取消 |
| `testAX3ActualOpenReviewRevocationRejectsOldRaster` | 31 | 古いラスターと別の物理原本へのフォールバックの拒否 | AX3で閲覧を開け、取消時の実画面に画像が出ないこと |
| `testActualOpenReviewRevocationRejectsOldRaster` | 17 | 上と同じ | 通常文字の閲覧時に実画面から画像が消えること |
| `testAX3ActualPeopleReadFailureHiddenExclusionAndPendingLeave` | 76 | 暗黙取得なし、非表示・保護人物の除外、離脱後の遅着拒否 | AX3の人物リスト・閲覧への到達と取消・離脱 |
| `testActualPeopleReadFailureHiddenExclusionAndPendingLeave` | 64 | 上と同じ | 通常文字での読込、エラー、離脱・再入場の動作 |
