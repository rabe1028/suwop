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
