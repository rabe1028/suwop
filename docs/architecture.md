# 設計

## Crux と実装境界

`crates/suwop-core` の `Suwop` は Crux の `App` を実装します。Swift から Event を受け、Rust の Model を更新し、ViewModel と ShellOperation の effect を返します。Swift は effect の入出力を実行して応答を Rust に戻します。状態の判断と操作の順序は Rust にあります。

- `crates/suwop-domain`: 写真・転送記録の型、同じ写真の統合、保存状態の判定、操作の禁止の種類、ハッシュの引き継ぎ条件、RAW/JPEG の多重度、削除条件、PhotoKit 入出力計画、意味検索のモデルとトークン化。入出力と他の suwop クレートに依存しません。
- `crates/suwop-domain/src/transfer_lifecycle.rs`: 転送記録の遷移表。ワークフローの状態変更とカタログへの保存が同じ `receipt_change` を通ります。
- `crates/suwop-domain/src/operability.rs`: 写真を表示できるか、操作できるか、選択できるかの判定。一覧の問い合わせは `suwop-repository/src/operable.rs` の SQL 条件を使い、両者の一致をテストで確認します。
- `crates/suwop-domain/src/scan.rs` / `analysis_target.rs`: スキャンを終えてよい条件と変更トークンを使える条件、意味検索の対象にする条件と写真の識別子。
- `crates/suwop-domain/src/journal.rs`: 操作記録が満たす条件。保存済みの記録は `JournalFacts` を通して参照し、カタログが保存と同じトランザクションの中で答えます。
- `workflow.rs`: 接続、走査、照合、コピー、移動、履歴保存。
- `sharing.rs` / `workflow/sharing.rs`: 共有元の選択、原本の検証、共有ファイルの名前と作業領域の寿命。
- `metadata.rs` / `workflow/metadata.rs`: 保存先ごとの日時・位置情報、入力・権限の検証、保存結果の再取得。
- `editing/` / `workflow/editing.rs` / `workflow/reversion.rs`: 整数の編集幾何、開始状態と履歴、保存先・調整データ・保存結果の検証、編集の破棄確認、native session と作業領域の寿命。
- `immich.rs`: URL／origin 検証、API、ページング、multipart の仕様、レスポンス解釈。
- `crates/suwop-ffi`: Crux の JSON FFI と C ABI、ファイルをストリームでハッシュするネイティブ入出力。
- `Sources/SuwopShell`: FFI actor、JSON、生成された DTO、表示用の補助値。
- `App/AppleShell.swift`: 汎用 effect の振り分け、原子的なファイル保存。
- `App/ApplePhotos.swift`: PhotoKit の観測とリソース入出力。削除直前にも Rust に観測結果を渡す。
- `App/ApplePhotosMetadata.swift`: Rust が指定した変更だけを PhotoKit の変更キューで実行し、全 ID の最新の結果を返す。
- `App/ApplePhotoEditing.swift` / `ContentInputRequest.swift`: PhotoKit 編集入力と出力を保持し、保存直前の観測を Rust に渡し、保存後の実データを読み直す。
- `App/ApplePhotoReversion.swift` / `SystemReversion.swift`: Rust が指定する1件の編集破棄を確認し、PhotoKit の復元 API と native 事実の再読込を実行する。
- `Sources/SuwopShell/NativeImageRenderer.swift`: Rust が作った描画計画を Core Image / ImageIO で実行し、ネイティブの画像情報と符号化バイトを返す。
- `App/SystemImageEditing.swift` / `ImageEditorModel.swift`: Rust の編集履歴を表示し、プレビューの完了と画面終了を待つ。
- `App/Credentials.swift` / `HTTPExecutor.swift`: Keychain と汎用 HTTP の入出力。
- `App/SystemSharing.swift`: iOS の activity controller と macOS の sharing service。完了またはキャンセルまで effect を返さない。
- `App/LibraryModel.swift` / `SuwopApp.swift`: ViewModel の公開、画像キャッシュ、SwiftUI。

PoC では Crux の `JsonFfiFormat` を小さな C ABI で公開します。Rust の JSON Schema から Swift DTO を生成し、生成差分と実ライブラリをリンクしたテストを CI に含めます。FFI の unsafe は `suwop-ffi` の ABI 境界に限定します。原本のハッシュ計算は Rust の atomic なキャンセル状態を各読み取り前後に確認し、Swift の Task キャンセルを停止要求へ伝えます。PhotoKit 原本はキャンセル可能な `requestData` でチャンクごとに書き込み、停止時には native request の停止と途中ファイルの削除を行います。Swift 側は actor を使います。PhotoKit の画像キャンセル用ゲートはロック、編集入力は読取専用の callback から MainActor への移譲、編集出力は構築完了後に不変・1回の変更キューで読取という不変条件と寿命を明記した private `@unchecked Sendable` に限定します。CI の Swift 6 strict concurrency と警告のエラー化は維持します。

接続先ごとの能力と共通転送処理の分離は [provider-abilities.md](provider-abilities.md)、
移動ライフサイクルの形式モデルと検査範囲は [formal/README.md](../formal/README.md) に記載します。

## 写真と保存先

`AssetKey = provider + scope + assetID`。Apple の scope はアプリデータ生成時の UUID、Immich は正規化した API URL と利用者 ID です。別アカウントの照合を流用しません。

`StoredAsset` は各サービス上の一枚、`PhotoResource` は原本・補助リソース、`UnifiedPhoto` は同じ原本を持つ写真をまとめた表示単位です。ファイル名や撮影日では同一判定しません。SHA-1 は Immich の互換照合用、削除前の原本検証は SHA-256 とバイト長です。RAW、JPEG、動画は個数も比較します。未照合、権限制限、オフラインを「片側に存在しない」証拠として扱いません。

## SQLite カタログ

`suwop-repository` が SQLite の起動処理・表示用の索引・操作記録・変更通知を管理します。同一性と保存状態は `suwop-domain` の関数で判定し、結果を同じトランザクションで保存します。
クレート間で許可する依存は `scripts/repo/check_architecture.py` の `CRATE_LAYERS` に列挙し、`make check` で検査します。
同じ保存先を開く画面は書き込み接続を共有します。画面ごとにカーソルと表示範囲を持ち、変更番号を用いて必要なページを取り直します。
`suwop-repository/src/analysis_store` は同じデータベースの解析専用テーブルだけを更新します。Swift からの要求は `suwop-core/src/local_store.rs` が受け付けます。写真の変更と解析ジョブの登録は同一トランザクションで確定します。

Immich と Amazon の走査で確認済みの ID は書き込み接続の一時テーブルで管理し、接続を閉じると破棄します。Apple の確認済み ID は、他の接続からも読み込み途中の写真を表示できるようにカタログ内に記録します。

Apple Photos の全件走査では、`AppleScanOpen` が最初のページを返します。残りがある間は `AppleScanNext` で最大256件ずつ渡し、終了時はキャンセル後でも `AppleScanClose` で解放します。初回や権限変更後は、その走査で確認した写真だけを順に表示します。全件走査の最後に未確認の行を整理し、完了した範囲にだけ操作を許可します。

iOS と macOS では `apple-history` を標準で有効にしています。完全アクセスで保存済みトークンがあるとき、`AppleChanges` で差分を照会します。更新対象のうち非表示を除いた取得結果にない ID はカタログから外します。変更が1万件を超える場合、履歴が取得できない場合、制限付きアクセスでは全件走査に戻ります。全件走査の開始時に以前のトークンを無効化します。差分の適用中は以前のトークンを保持し、最後の確定時だけ進めます。Rustのブリッジ操作29でビルドの差分取得可否を確認します。無効な場合は変更通知の時点で表示を無効化して全件取得します。有効な場合は通知から2秒以内に対象が確定しなければAppleの表示を無効化します。差分取得が有効で同じ完全アクセスのまま通知が届いた場合は、差分の照会中も検証済みの一覧を保持します。権限の変化や全件走査への切り替え時には表示を制限します。

開発版の世代番号は `suwop-repository/src/epoch.rs` にあります。古い世代ではカタログを再作成し、接続・保護・操作履歴を引き継ぎません。新しい世代の読み込みは拒否します。検証用の保存先は実データと分離してください。

## 移動と永続化

1. 転送元の全原本をエクスポートし、実バイトの署名を記録。
2. `copying` と Copy / Move の意図を保存してからアップロード。
3. 転送先の原本を再取得し、署名を検証。Move では位置情報も確認。
4. `copied` を保存。元データは残す。
5. Move として準備された履歴だけ、別操作で完了できる。
6. 両側の原本、revision、位置情報、保存先の利用者、削除条件を再検証。
7. `deletingSource` の保存成功後だけゴミ箱操作を実行。
8. 成功は `moved`、応答が不明なら `deletionUncertain`。終端状態は再試行しない。

Apple Photos の1アセットに RAW と通常画像の原本が1つずつある場合、Immich へ両方を転送し、読み戻した原本の署名を検証してからスタックを作成します。ファイル名や並び順からペアを推定しません。既に同じ2件が組になっていれば再作成せず、別のスタックに属する場合や所属が不明な場合は停止します。新規作成時は通常画像を先頭にし、両側から同じ2件の所属を確認してから `copied` を保存します。移動完了時にも構成を再確認します。Live Photo は既存の動画関連付けを使用します。

一覧への反映前に作成した原本は、転送先 ID に限定した `DestinationReadback` で検証します。通常の閲覧権限とアクセス世代の検査は維持します。読み戻し中に Immich の更新時刻だけが変化した場合は、250 ms 間隔で最大3回、情報だけを再取得します。内容の変化や不安定な応答では停止します。転送履歴では、同じ転送元の状態・署名・操作種別・転送先で後から検証が完了した場合だけ、先行する `copying` を非表示にします。記録自体は保持します。

日時は UNIX 秒で記録します。Move の意図が明示されていない履歴では原本を削除できません。


独立 asset が同じバイト列を持つ場合、編集・補助データ、Live Photo、バースト、External Library、未確認の保存種別、sidecar がある場合はコピーのみです。Immich の公開 API に `isExternal` がない場合は `libraryId` を確認します。フィールド欠落と明示的な null を区別し、欠落を内部保存の証拠にしません。

Immich への新規アップロード後に調整済みの位置情報を PUT します。既存の重複写真の独立メタデータは変更しません。位置情報が一致しない場合、Move の検証は失敗します。Immich の API は位置情報の null 更新を受け付けないため、位置情報なしの原本と EXIF 付き転送先が一致しない場合も削除を止めます。

## お気に入り

Rust は選択した全保存先の現在の scope、snapshot のフルアクセスと全 asset key を最初の書込み前に確認する。PhotoKit の変更キューでも権限、全 ID と properties の変更可否を再確認する。保存結果は件数、重複のない ID の完全一致とお気に入り値を検証する。成功した同一の原本構成だけ既知の指紋を維持し、最新の revision を保存する。元の転送履歴を作り替えず、古い Move の revision では削除できない。

応答不明、結果の欠落・重複・値の不一致、永続化失敗では、その保存先への変更を再読込まで止める。自動で再試行しない。両保存先を変更する操作は一つの transaction ではなく、先に確認できた Apple の変更を、後の Immich の失敗で巻き戻さない。正常な一覧更新で実際の状態を確認する。

## 原本の共有

共有は写真や転送履歴を変更しない操作です。統合された写真につき全原本を提供できる保存先を選び、同じ完全な構成なら Apple Photos を優先します。Live Photo 本体で付随動画を含められる場合は単独の動画 asset を重複選択せず、RAW / JPEG が別々の Immich asset の場合は両方を選びます。完全な組にアクセスできない場合は一方だけを共有しません。Immich が選ばれた場合だけ再接続を要求します。原本を取得した後、作業領域内へ元の名前でコピーし、SHA-1 / SHA-256 / バイト長を再検証してシステム共有画面へ渡します。位置情報を含む原本のメタデータや関連動画を保持することを UI で案内します。

Rust は native service の応答まで作業領域を保持し、その後に削除します。共有先が読み取る間に Swift Task のキャンセルでファイルを消さないようにします。native delegate は操作ごとに独立させ、以前の callback が後の共有を完了扱いにしない構成です。取得・コピー・検証が失敗した場合も作業領域を片付け、片付けの失敗は表示します。強制終了では完了 callback を受け取れず、OS の一時領域にファイルが残る場合があります。再起動時の回収は継続作業です。

## 原本の再生

Crux の `Play` が1件の catalog photo と scope / access を検証し、必要な場合だけ Immich の現在の session を取得する。Live Photo は親 asset を選び、単独の付随動画へ代替しない。プレビューの保存先も Rust が選び、Swift は指定された asset の取得だけを行う。既存の原本 export と hash 検証を経て、再生用にコピーした動画1ファイルまたは Live Photo の静止画 / 動画2ファイルを `PlayMedia` effect へ渡す。取得中に構成が変わった場合や、コピーの内容・パスを確認できない場合は再生しない。

Swift は `PlaybackPlan` の AVKit / PhotosUI 表示だけを担当する。終了時にプレーヤーを停止し、画面を閉じてから応答を返す。Rust はこの応答まで workspace を保持し、終了・失敗後に cleanup を実行する。写真と転送履歴には書き込まない。原本の再生と編集後の再生は別であり、画面に原本であることを示す。

## 日時・位置情報

情報画面で保存先を選び、その provider / scope にある関連原本の組へ1項目ずつ反映する。Rust が1件の catalog photo の完全な組、現在の scope、フルアクセス、日時と IANA time zone、有限かつ範囲内の座標を検証する。別の保存先、日時以外のメタデータ、転送履歴、原本ファイルのバイト列は変更しない。PhotoKit の creationDate は絶対日時として保存する。UI は端末のタイムゾーンを使用する。

Swift は PhotoKit の変更キュー内で権限と全 ID・properties の変更可否を再確認してから、creationDate または location だけを変更する。Immich は全 ID の所有者と状態を先に確認してから bulk PUT を1回実行する。撮影日時は UTC の dateTimeOriginal と IANA timeZone を渡す。読込でも、元ファイルの timestamp より調整後の EXIF 日時を優先する。不正な調整日時を元の日時へ置き換えず、不明として表示する。

Rust が変更後の全 ID、日時または座標と Immich の timeZone を再取得して確認し、最新のレコードを保存する。応答の欠落・重複・値の不一致・保存失敗は変更済みの可能性を表示し、保存先への変更を一覧の再読込まで無効にする。自動で再試行しない。成功を確認できた PhotoKit の属性変更では、同一の原本構成の既知の hash / byte count を維持し、写真の統合を保つ。原本の構成が変わった場合や新しい hash が得られた場合は旧 hash を流用しない。独立したメタデータ変更は新しい削除用の証拠を作らず、古い revision から削除を許可しない。

位置情報の削除は PhotoKit の location = nil のみ対応する。Immich v3.2.4 の更新 DTO は null 座標を受け付けないため、削除を提供しない。0 / 0 は実在する座標として保存する。ライブラリの位置情報を変更しても、共有する原本ファイルの EXIF を除去したことにはならない。地名検索・地図、任意タイムゾーンの選択、取り消し・元の値への復元は継続作業。

コピー先の Immich で `created` が確定し、抽出された日時がライブラリの既知の絶対撮影日時と異なる場合だけ `dateTimeOriginal` を設定する。Rust は読取りだけで抽出を確認し、未完了なら250msのキャンセル可能な Wait effectを最大120回実行する。読取りの失敗・停止・回数上限ではメタデータを書き込まない。日時が一致する場合は EXIF 更新を送らず、日時変更による不要な XMP sidecar とその削除ブロッカーを作らない。日時の実際の調整や従来の位置情報設定に必要な sidecar は保護し、Move の条件を緩めない。multipart の `fileCreatedAt` だけでは原本の EXIF 日時が優先される場合がある。UTC 表現で小数秒を保持し、元のタイムゾーンなど原本内の EXIF はバイト列ごと保持する。ライブラリで日時が不明なら EXIF の変更は送らない。有限で1年〜9999年の日時だけをアップロード前に受け付け、`duplicate` の既存写真へ独立した日時・位置・お気に入りを上書きしない。アップロードやメタデータ設定の結果が不明な場合に書込みを再試行しない。

コピー処理では Apple ライブラリの元のタイムゾーンを取得できないため、絶対時刻を引き継ぐことと Immich の元の時計表示を再現することを区別する。日時の照合許容差は1msであり、任意の小数秒精度をサーバーが保持するとは扱わない。日時変更画面の明示的な IANA timeZone の指定とは別の契約である。

新規コピーは POST の前に `uploadIntents` を永続化し、native の UUID を Rust が検証して原本と保存先に結び付ける。multipart の custom metadata `suwop.upload-origin.v1` に version と固有 ID を添付する。Immich 2.0 / 3.2.4 の作成処理では新規アセットにだけ添付され、重複応答では既存の値を変更しない。`created` 応答で確定した ID は、開始記録から `pendingUploads` への置換を一度の保存で確定し、メタデータ抽出を待つ前に永続化する。置換の保存失敗ではメモリ内も開始記録へ戻す。保存先 scope、転送元の全記録、リソース名・種類・SHA-1・SHA-256・バイト長と Live Photo 関連 ID を結び付け、既存形式には空の記録を補う。一時ファイルのパスや認証情報は保存しない。抽出の失敗・停止・回数上限の後、ユーザーが元の写真から同じコピー操作を選ぶと、新しい POST を送らず作成済み ID を検証する。別 scope・変化した転送元・重複 ID はその記録から書込みを許可しない。

再開では、現在の所有者・原本の種類・名前・チェックサムと internal／未編集の状態を確認し、原本を再ダウンロードして SHA-256 とバイト長も照合する。メタデータをまだ送っていない場合だけ、Rust の要求した native 確認で、コピー先の独立したメタデータを上書きする可能性を提示する。確認後もコピー先の revision とメタデータを再読取りし、不一致なら書き込まない。初回のメタデータ反映前も原本の名前・種類・チェックサムと Live 関連 ID を検証する。

PUT の直前に `metadataStarted` を永続化し、送信開始と結果不明を安全側で扱う。この状態では PUT を自動再送しない。再開時に原本と既知の日時・座標・お気に入りが既に一致している場合だけ、読取りで反映済みを確認して続行する。不一致ならコピー先の情報画面で確認するよう案内し、元の写真は残す。新規作成 ID の保存または送信前の記録が失敗した場合は PUT を開始しない。重複応答だけでは独立した既存写真のメタデータを変更しない。

コピー先を手動で削除した場合や続行をやめる場合は、転送画面から対象の再開記録だけを明示的に解除できる。Rust は記録の実在と保存先のキーを確認し、native 確認後にローカルへ保存する。HTTP・原本取得・認証・写真の変更や削除は要求しない。写真一覧と転送履歴、別の保存先の記録は保持し、保存失敗ではメモリ内の記録も戻す。確認の停止・失敗では解除しない。通信の失敗や 400 / 404 を写真の削除の証拠にして自動解除しない。解除後に改めて選ぶコピーは通常の新しい操作として扱い、重複応答から既存のメタデータを書き換えない。

## API 基準

Immich v3.2.4 を実通信テストに使用します。3.2 以降は filter / orderBy / cursor、旧 2.x / 3.0–3.1 は flat fields / page を使います。旧 API 形状は契約テストでも確認します。不明なメジャー、ページ情報の欠落・循環は拒否します。

- [Crux Apple shell](https://redbadger.github.io/crux/part-1/shell/apple/index.html)
- [Immich asset DTO](https://github.com/immich-app/immich/blob/v3.2.4/server/src/dtos/asset.dto.ts)
- [Immich search DTO](https://github.com/immich-app/immich/blob/v3.2.4/server/src/dtos/search.dto.ts)
- [PhotoKit resources](https://developer.apple.com/documentation/photos/phassetresource)

統合した写真のプレビューの保存先は `media/preview.rs` が選ぶ。現在の snapshot の一意な実レコードと scope / session を索引にし、表示元の選択、選択した保存先が使えない場合の保持、内容とアクセスを含む cache identity は Rust が管理する。Swift はこの identity で画像要求を再開し、選択肢と表示中のコピーの日時を表示する。PhotoKit の編集を検証・保存した後も Rust がそのコピーを表示元に選ぶ。Immich の preview URI と version に応じた edited 指定は `Session::preview_request` が組み立てる。表示元の設定は現段階では起動中の状態に保持する。

Immich の通常一覧とビューアでは、表示用の画像が HTTP 404 の場合だけ、DNG の埋め込み JPEG で表示を補う。
先読み・解析・保護された写真・ロック解除画面ではこの処理を実行しない。表示要求からの同時実行は最大 2 件。
Rust が同じ接続の本人・写真 ID・公開範囲を確認し、未編集かつオンラインでゴミ箱外の DNG に限り、
先頭 4 KiB と IFD0 の単一 JPEG の範囲を指定する。JPEG は最大 24 MiB、6,400 万画素までとする。
Swift は HTTP 206 の範囲、応答長、総サイズ、応答にある識別子を照合し、縮小と向きの補正を行う。
表示用の結果を原本の転送や削除の証拠には使わない。

日付検索と日付順の並べ替えも Rust が選んだコピーの日時を使い、日時不明を別コピーの値で補わない。Swift の日／月／年のグループ分けと情報画面の見出しは同じ選択済み DTO の日時を表示する。`PhotoViewerCursor` は直前の Rust のグループのキーを保持する表示用カーソルで、片方が削除された後も残ったコピーを参照する。照合や表示元の選択は行わない。

アップロードの応答消失や作成 ID の保存失敗後は、同じコピー操作から `assets/bulk-upload-check` と custom metadata の GET を使って読み取りで照合する。保存先・転送元全記録・リソース・SHA-256 とバイト長・Live の関連づけが一致した開始記録の固有 ID だけを受け付ける。作成した ID を記録してから、既存の原本再ダウンロードと native 確認を行う。チェックサムが同じでも固有 ID がない／異なる既存写真や、ゴミ箱内・照合の欠落／重複・読取失敗ではメタデータを書かない。サーバーが新しいアップロードを許可した場合も、不明な POST は自動再送せず、開始記録の明示的な解除を案内する。開始記録の解除も native 確認とローカル保存だけを使い、保存失敗では記録を戻す。custom metadata の識別子は完了後もサーバーに残し、追加の削除書込みを行わない。

## 原本への復元

Rust の `RevertImage` は、現在の Apple scope・フルアクセス・一意な snapshot と asset ID・原本構成を検証する。編集／復元の候補は一覧全体で1回作る索引を使い、実レコードとの一致を求める。Native の編集能力と調整データの有無を読み、実際の保存先と名前を持つ `ConfirmReversion` を提示する。確認のキャンセル・失敗では原本をダウンロードせず書き込まない。

確認後に原本を export してハッシュを取り、確認した revision とメタデータを再検証する。`AppleRevert` は変更キュー内でも Rust に最新の観測を渡し、[PhotoKit の revertAssetContentToOriginal](https://developer.apple.com/documentation/photos/phassetchangerequest/revertassetcontenttooriginal()) を1回実行する。事前の resource export は iCloud の原本を端末に取得するためにも必要。画素のデコードや再符号化をせず、他アプリの調整データを解釈できるとも扱わない。確認は他アプリの編集を含むすべての画像編集の破棄を明示する。

保存後は native resource と content editing input の調整データがないことを読み、全原本を再 export する。Rust が RAW／JPEG を含む各原本の種別・名前・SHA-256・バイト長と、撮影日時・位置・お気に入りを検証してから記録し、復元したコピーを表示元にする。別のコピーや転送履歴は変更しない。確認後の並行編集は破棄せず停止する。書込み前の失敗と、開始後の結果不明を区別し、結果不明・原本不一致・永続化失敗では Apple の書込み権限を一覧更新まで無効化する。自動再試行は行わず、作業領域の cleanup 失敗も表示する。動画／Live Photo、Immich の復元、実 PhotoKit・端末・iCloud の動作確認は継続作業。

### Immich 旧 API の写真一覧とアルバム

2.7 系のライブラリ一覧には、スタック情報と EXIF をまとめて取得できる
`POST sync/full-sync` を使います。Swift はこの応答を UTF-8 のまま渡し、Rust が解析します。
1 回に 500 件を要求し、除外対象を含む末尾の UUID を `lastId` として空のページまで進みます。
同期中の編集で既存の写真が抜けないように `updatedUntil` は十分未来の日時とし、
登録日時の上限は Rust で走査開始時に固定します。本人の timeline と archive だけを採用し、
ゴミ箱内・非表示・ロック中の写真は登録しません。所有者や順序の不一致、不正な応答では走査を完了しません。

この API は非推奨です。初回に非対応や権限不足の応答を受けた場合だけ、従来の検索に切り替えます。
途中の失敗では 2 種類の一覧を混ぜません。アルバムは従来どおり検索を使います。

3.2 より前の検索では同じ撮影時刻の順序が安定しないため、検索の 1 ページ目だけを使います。
続きがある範囲は、サーバーへの登録日時（`createdAt`）を基に分割します。
`createdAfter` と `createdBefore` はともに境界を含むため、境界と同じミリ秒は
新しい側でのみ採用します。撮影順や EXIF 日時には依存しません。
一度に 500 件を取得し、分割できない場合にだけ 1,000 件まで広げます。
それでも分割できない場合や範囲外の応答は未完了として扱います。
timeline と archive は独立に取得し、アルバムの表示順は取得後に適用します。

## 一覧の原本表示と両方からの削除

RAW バッジのあるタイルだけ、同じ閲覧可能なグループに JPEG 原本が含まれるかを
カタログのリソース名と役割で確認します。RAW+JPEG の表示は削除や原本一致の根拠には使いません。

両方からの削除は通常のゴミ箱操作を二段階で行います。選択した写真ごとに、現在の
Apple Photos と接続中の Immich の全原本の照合結果と種類を確認します。未照合、指紋候補のみ、
対象の一部の欠落、重複、Live Photo、別アカウントが混ざる場合は書き込みません。
Immich 側の確認後、Apple 原本を取得して再照合し、Immich の所有者・識別情報・保持設定も
再確認します。Immich のゴミ箱への移動結果を読み戻してから Apple の削除確認を別に出します。
最後の確認後にも Immich の状態と Apple の対象を再検証します。PhotoKit への送信時には
グローバルな権限の失効、保護状態の変更、対象の変更、不明な通知は引き続き停止条件です。
成功した通常の Apple 削除では該当する写真だけを一覧から除きます。

操作はサービス別に記録します。二つの確認の間に中断すると Immich 側だけがゴミ箱に残ります。
Apple 側は自動で再開しません。結果不明の書き込みを再送せず、復元も本人の明示操作に限ります。
コピーや移動の記録でこの処理の削除を許可することはありません。
Immich 2.7.5 のゴミ箱には server/features と server/config の両方を確認し、
timeline と archive を分けて検索します。3.2 以降の 3.x では従来のカーソルを使います。

Mac の任意の計測については[ローカル診断](local-observability.md)を参照してください。

macOS の [RAW＋JPEG 診断](raw-savings.md)は、両サービスの原本と Apple の通常アルバムの所属を再確認する読み取り専用の処理です。結果から削除許可や移動記録を作成する経路はありません。
