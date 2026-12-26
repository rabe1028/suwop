# Mac のローカル診断

Apple Silicon Mac の署名済み Suwop で、明示的に有効化した場合だけ動作します。
一度起動してカタログを準備し、終了してからリポジトリのルートで実行します。

~~~sh
make setup
uv run --no-project python -m scripts.observability.setup enable
~~~

次回の起動から有効です。mise が OpenTelemetry Collector 0.167.0 を用意し、
ログインユーザーの LaunchAgent が Collector と監視処理を起動します。
外部サービスやチャットの定期確認は使いません。

~~~sh
OBS="$HOME/Library/Application Support/SuwopObservability"
uv run --no-project python "$OBS/monitor.py" status
launchctl print "gui/$(id -u)/jp.rabe1028.suwop.otelcol"
launchctl print "gui/$(id -u)/jp.rabe1028.suwop.diagnostics"
~~~

status は最終観測、PID、RSS、CPU 使用率（1コアで100%）、空き容量、受信バイト、
直近約15分の変化と異常履歴を表示します。時刻は Unix 秒、容量はバイトです。
監視が100秒以上遅れた場合と警告中は終了コード1です。PID が null なら対象プロセスがありません。
監視対象は ~/Applications/Suwop.app/Contents/MacOS/SuwopmacOS に限定します。
再起動時には写真ライブラリの再選択が必要な場合があります。

## 記録と上限

- アプリが約10秒ごとに OTLP/HTTP JSON を 127.0.0.1:14318 に送ります。
  待ち行列は最大256スパン、128ログです。失敗時は破棄して失敗数を記録し、
  再送待ちやディスクへの退避は行いません。
- metrics.jsonl はプロセス内の累計、現在値と区間最大時間のゲージです。
  visited は指紋の確認件数、candidates は候補数、pending は未照合の原本数です。
  候補は原本一致や削除許可を意味しません。件数は既存のサマリー読込時に更新します。
  hintAttempts は指紋確認を試みた回数、hintSteps はカタログが進んだ回数、
  hintHTTPStatus は最後に原本取得で受け取った HTTP ステータスです。
  応答本文、URL、ヘッダーは記録しません。
  hintDeferred は今回の走査で原本取得を保留した写真の数です。HTTP 404、410、500 が
  返った写真は候補に加えず、次の走査で再確認します。連続3件目は位置を進めず休止します。
  認証失敗、混雑や通信断でも位置を進めません。
  receivedBytes は BoundedHTTPData で受理した本文全体、temporaryBytes は現在の指紋確認用ファイル、
  catalogBytes は SQLite と WAL の合計です。写真ライブラリのキャッシュ使用量は含みません。
- traces.jsonl は確認処理と検索、取得、ハッシュ計算、指紋計算、再検証、後片付けの時間を記録します。
  短い同種の画面処理は区間ごとに一部だけを保存します。
  logs.jsonl は開始、休止、完了、失敗などの固定イベントを記録します。
  写真名、ID、URL、認証情報、エラー本文は送信しません。各出力は8 MiBでローテーションし、
  バックアップは各3世代、3日を上限とします。同じ端末の他プロセスからの投稿は認証しません。
- 約30秒ごとに監視します。CPU 50%以上が5分、指紋確認中に処理と一時ファイルサイズの
  進展なしが15分（監視の合間に終わる短い再試行も含む）、空き30 GiB未満、直近約15分でプレビュー100件以上かつ失敗率1%超、
  送信失敗、破棄、後片付け失敗の増加、または実行中に90秒以上新しい計測がない場合に警告します。
- 異常時は macOS の sample で5秒間、10 ms間隔でスタックを採取します。
  profiles に上位の関数名、モジュール名、回数の集計を最大5件保存します。
  採取は全体で30分に1回までで、失敗も status.json に記録します。
  常時のプロファイル送信や生スタックの保管は行いません。
- 停止するには Suwop を終了して次を実行します。既存の記録は残ります。

~~~sh
uv run --no-project python -m scripts.observability.setup disable
~~~

## 写真の照合進捗を端末上で読む

リポジトリのルートで実行します。アプリを停止する必要はありません。

~~~sh
uv run --no-project python -m scripts.observability.sync
uv run --no-project python -m scripts.observability.sync --through-pk 3164 --samples 10 --interval 30
~~~

標準出力は JSON Lines（version 1）。各行はカタログの1回の読み取りトランザクションです。
写真、接続設定、ファイル名、個別の識別子は出力しません。PhotoKit やサーバーへの
問い合わせ、照合開始、カタログの移行や初期化は行いません。--catalog PATH では別の
カタログも読み取れます。終了コードは成功が0、読み取り不可・非対応のスキーマが1、
引数エラーが2、中断が130です。

- apple は保存済みの Apple アセット数です。total は現在の原本ハッシュが揃った
  verified、過去の候補だけがある historical、残る unverified の合計です。
  unverified には指紋候補、共有索引、非表示や操作制限のある行も含みます。
  verifiedWithImmichMember は verified のうち同じカタログ写真にハッシュが揃った
  Immich アセットも含まれる件数です。サーバーの現存確認や移動・削除の許可には使えません。
- --through-pk N は同じカタログ内で Apple の行番号が N 以下の範囲を追うための
  上限です。過去の走査で照合できた個体のリストは再現できません。
  checkpoints は範囲指定によらず端末全体の進捗です。local、cloud、recheck は
  端末内、iCloud 許可時、端末内再確認の各走査で、未開始は null またはゼロです。
  after と through は行番号、visited は試行件数、verified は確定件数、
  cloud はネットワークが必要で保留した件数です。通常走査の after は対象が
  ない末尾まで進まないことがあります。再確認の終了後も未確認は残り得ます。
- telemetry はこの Mac の監視処理から別に取得した直近100秒以内のサンプルです。
  未観測、古い場合、別カタログ指定時は null です。at は Unix 秒、cpuPercent は
  1コアで100%、容量はバイトです。receivedBytes は iCloud 専用の通信量ではありません。
  PID が変わった場合は CPU 時間などの累積値を分けて扱います。

変更待ちがあふれた場合、通常走査の進捗を保ったまま端末内でその範囲を再確認します。
従来の記録にはあふれた行番号がないため、初回は iCloud の変更待ちが上限に達し、
同走査で照合実績がある場合に両走査が通過した範囲を対象にします。端末内に原本が
なければ保留し、再確認自体が iCloud のダウンロードを要求することはありません。

### Macで完了した再確認の範囲に限ってiCloudから原本を取得する

これは上記の読み取り専用コマンドとは別の、署名済みアプリの起動オプションです。
Appleの原本の自動照合をオン、通常のiCloud取得をオフにして、アプリを終了してから
次のように実行します。数値には対象カタログの checkpoints.recheck.through を指定します。

~~~sh
open "$HOME/Applications/Suwop.app" --args --suwop-recheck-icloud-through=3164
~~~

通常の画面も開きます。実行ファイルの直接起動では写真権限が反映されない場合があります。
フルアクセスがあり、端末内での再確認が完了してネットワーク
要求による保留が存在する場合のみ、その上限までの自動照合対象を最大8192件まで固定します。
上限が異なる場合は動作しません。過去・共有索引による保留、確定済み、対象外の写真は含めません。
原本は1件ずつ取得し、通常の空き容量・温度・バッチ制限を適用します。
写真アプリにキャッシュが残り得ます。アプリ終了で停止し、通常起動ではこの許可を引き継ぎません。

checkpoints.scopedCloud は固定した件数 total、処理済み位置 position、確定 verified、
失敗 failed、変更等で除外した skipped、容量不足で末尾に回した deferred を返します。
position は verified + failed + skipped です。position + deferred が total に達すると
今回の処理は終了します。deferred は同じ引数で再起動したときに再試行します。
応答を確定できなかった試行が同じ位置で3回、または失敗が3件連続するとその起動中は停止します。
容量や取得量の制限による読み込み前の待機は試行回数に含めません。
同じ引数で再起動すると同じリストの続きから再開します。完了済みのリストを再度作り直したり、
失敗や除外を照合済みとみなしたりすることはありません。

### macOS で Apple の静止画原本を指定範囲から一度だけコピーする

Apple と Immich の接続が各 1 件でフルアクセスのときに使う。先に同期を済ませ、
対象範囲を確認して Suwop を終了する。上限は現在のカタログの Apple 行番号で、
枚数や撮影日時ではない。カタログの再作成後は上限を取り直す。

```sh
uv run --no-project python -m scripts.observability.originals --through-pk "$through" --limit 100
```

原本の照合が済み、Immich に片方も見つからず、転送記録や操作制限がない
候補を行番号順で最大 100 件選ぶ。通常は集計だけを表示する。対象の件数、
ペア数、ファイル数、バイト数を確認し、表示した sha256 を digest に指定する。
次の起動で実際に送信する。iCloud の原本取得が発生することがある。

```sh
uv run --no-project python -m scripts.observability.originals --through-pk "$through" --limit 100 --stage "$digest" &&
  open "$HOME/Applications/Suwop.app" --args "--suwop-copy-originals=$digest"
```

対象と接続先を含むファイルはアプリのデータ領域に所有者限定で作成する。
5 分以内に読み込むと消費される。期限切れのファイルは送信されない。
Suwop は各項目の原本を再確認し、通常のコピーと同じ手順で保存先を読み戻す。
RAW ペアは両方を送りスタックを確認する。編集履歴や補助データの移行、
Apple 側の削除は行わない。中断した場合は転送履歴と保存先を確認し、
再同期してから再集計する。開始済みの記録がある項目は自動再送しない。

送信済みで検証だけ中断した場合は、一覧を更新し、上の両コマンドの
`--through-pk "$through"` を `--verify-pk "$pk"` に替える。該当する
未完了のコピー記録が 1 件だけで、保存先の各原本も一意に特定できる場合に、
保存先から読み戻して照合する。アップロードやスタックの作成は行わない。
`--through-pk` と併用した場合は再検証を先に行い、失敗したら後続の送信を止める。

### macOS で原本を指定して検査し、既存の RAW スタックを修復する

Apple と Immich の接続が各 1 件でフルアクセスのときに使う。同期後の同じ
カタログ内の行番号を指定する。検査は Apple の行を最大 100 件、スタック修復は
Apple の行と Immich に既にある JPEG、RAW の行をそれぞれ 1 件指定する。

```sh
uv run --no-project python -m scripts.observability.audit inspect "$apple_pk"
uv run --no-project python -m scripts.observability.audit stack "$apple_pk" --jpeg "$jpeg_pk" --raw "$raw_pk"
```

CLI はカタログを読み取り専用で開き、件数と計画の SHA-256 を表示する。対象と
操作を確認して Suwop を終了し、実行したい方のコマンドに `--stage "$digest"`
を追加する。計画が一致すると所有者限定の起動ファイルが作成される。5 分以内に
署名済みアプリを次のように起動する。

```sh
open "$HOME/Applications/Suwop.app" --args "--suwop-audit-originals=$digest"
```

原本を確認する際に iCloud から取得する場合がある。スタック修復では、
Apple の原本と指定した Immich 側の原本を照合してから、条件が揃った場合のみ
Immich のスタックの関連付けを変更する。検査とスタック修復のどちらも写真の
アップロードや削除は行わない。失敗した時点で後続の処理を停止する。
