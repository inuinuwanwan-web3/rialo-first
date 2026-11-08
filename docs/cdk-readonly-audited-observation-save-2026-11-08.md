# 観測保存の監査・復旧判別・重複抑止・更新停止検出 — 2026-11-08

## A. 総合判定：PASS（オフライン合成データの安全機構検証範囲）

本番接続可・長期運用資格化済みとは判定しない。復旧は状態判別と安全停止までで、自動修復/再解析/運用再開は行わない。取得元認証UNVERIFIED、production_use_allowed=falseを維持する。

## B/C. 実装と既存再利用

新しい任意実行の入口 `cdk_audited_observation` を追加。既存保存CLIはそのまま残す。既存safe_observation_saveのprivate filesystem/publication処理をcrate-local共有し、既定no-opのcheckpointを付けた（既存のsave出力/解析意味を変えず225件回帰）。解析ロジック、SDK、依存・本番設定は変更しない。新しいAgent/producer/常駐processは作らない。

- run：`examples/support/audited_observation_save.rs:222`
- inspect：`examples/support/audited_observation_save.rs:500`
- audit_write：`examples/support/audited_observation_save.rs:171`
- load_check：`examples/support/audited_observation_save.rs:69`
- stage_machine：`examples/support/audited_observation_save.rs:259`
- locking：`examples/support/audited_observation_save.rs:140`
- capacity：`examples/support/audited_observation_save.rs:18`
- save_hook：`examples/support/safe_observation_save.rs:214`
- crash_tests：`tests/audited_observation_save.rs:308`
- child_test：`tests/audited_observation_save.rs:283`

新規専用rootは明示した事前作成のowned0700 directoryのみ。rootにaudit.json/.audit.pending/.observation.lock、dataサブdirectoryに既存保存形式observation.json等を置く。旧flat storeを自動移行しない。symlink/no-follow/owner/mode/nlink/inode/lock検証は既存helperを再利用する。

例（ディレクトリは自分が所有する空のテスト領域を指定）：

```bash
cargo run --offline --locked --example cdk_audited_observation -- \
  run --store /absolute/private-test-store --run-id test-run-1 \
  --now 1970-01-01T00:00:09.000Z --max-age-ms 7000 \
  --target 11111111111111111111111111111111 --fixture-policy synthetic-v1 \
  < tests/fixtures/observation_metadata/synthetic-1.json

cargo run --offline --locked --example cdk_audited_observation -- \
  inspect --store /absolute/private-test-store \
  --now 1970-01-01T00:00:09.001Z --max-age-ms 7000
```

7000ms/1970時刻は合成試験用であり公式SLOではない。inspectは監査/dataを書き換えて復旧しないが、排他用lockを開く。取得や通知を行わない。

## D. 取得元信頼の区別

整合性は固定fixture bytesのSHA256、source識別は登録済み合成producer/policy/method/network/target、取得時刻はfixtureの観測完了時刻として検証する。自己申告ラベルとhashだけで取得元認証としない。本番認証・audit認証ともUNVERIFIED。実データの受入れや認証情報作成は行わない。

## E. 監査

run_id、requested_run_id、実行時刻、保存完了時刻、consumer開始時刻、caller評価時刻、入力hash、期待/検証済みnetwork/target、policy/producer/method/観測完了時刻、validation/save/consumer結果、拒否理由を記録する。検証前に実source情報が不明ならnull/UNKNOWNとし、期待値と確認済み値を混ぜない。公開addressとopaque IDのみで、payload/環境変数/認証情報/自由文は保存しない。

監査はprivate pendingへ有限write→fsync→readback→atomic rename→directory fsync。監査開始、保存前、consumer開始前と終了後に状態を耐久化する。終了監査に失敗した場合はconsumerが完了した可能性があっても成功を返さず、結果UNKNOWN・自動再試行禁止。起動lock・無効ID・容量等で記録開始できない失敗は成功扱いにせず、全失敗が必ず永続監査されるとは主張しない。

同じ論理run IDの再利用は、新しいreserved sys-denied-sequence監査IDで拒否記録を追記し、元runを再実行しない。

checksum/型/sequence/ID/状態整合性、auditと保存dataの帰属照合により破損・片側rollbackの一部を検出。秘密鍵・MAC・外部anchorはない。同UIDによる再hash、auditとdataの同時rollback、store削除/別storeへの移行まで防げない。改ざん防止保証ではなく破損検出とprivate file保護の範囲。

## F. 障害復旧の検証

状態：intent→validated→save_started→saved→consumer_started→complete（またはrejected/duplicate/blocked）。completeはworkflow監査が確定した意味で、consumer結果succeeded/failedを別途確認する。

|停止箇所|復旧確認|
|---|---|
|一時file作成直後/書込途中/fsync前/rename前|旧正常data保持、staging未完了表示|
|rename直後|完全な新dataはあり得るが耐久性/監査未確定。成功にしない|
|監査更新途中|pending監査を成功に採用せず、追加runを停止|
|consumer直前/直後/最終監査途中|consumer結果UNKNOWN、自動再解析なし|
|complete監査耐久化後|完了結果を識別し、同じinput/runの再実行を拒否|

10箇所で**実際に所有するテストchildだけをSIGKILL**し、同じrootを再openして確認。殺したのは隔離temp内のtest processのみで、実サービスを操作していない。監査を壊さない復旧診断・停止方式であり、不明状態の自動清掃/自動rollback/業務再開機能は未実装。実停電・disk故障・hardware fsync保証とは区別する。

## G. 重複抑止

キーはstore内の論理requested_run_idと、検証済みfixtureの正確な入力SHA256。network/target/policyとの対応を検証して使用する。別run IDでも保存/consumer試行済みhashは再解析しない。別書式JSONは新しい信頼済みsourceにせずpinned一致で拒否する。

監査履歴の自動期限切れ/削除なし。技術上限128レコードでfail-closedし、archive/rotationは未実装。保持期間はstoreが維持される期間で、本番retention要件とは別。storeを消す/別storeを使う/旧CLIで迂回する場合のglobal保証はない。root lockは保存・consumer・監査完了まで保持。並列4実行でconsumer成功は1件、残り拒否を確認。

保存とconsumerは単一transactionではなく、commit後crashで解析が未実施になることがある。副作用consumerのexactly-onceを保証しない。未完了/未知状態の自動再実行は禁止したままとする。

## H. 鮮度・更新停止

毎回のcaller now/max-ageと観測完了時刻で評価し、run_timeやsaved_atで鮮度を更新しない。duplicate到着も観測完了時刻を進めない。inspect時にfresh/stale/unknown、staleならoverdueを返す。これは更新が止まった可能性を示すデータ期限超過で、producer process停止を独立確認したものではない。常駐検出/通知は作らない。

未来/欠損/不正日時、前回より逆行する評価時刻、不明dataを拒否/unknownへ倒す。正確な時計/取得元時刻の認証、運用上のclock skewは未解決。テスト用7000ms以外の本番閾値を決めていない。

## I/J. テスト

```bash
PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_audited_observation_save.py \
  --output /tmp/audited-observation-save-new-run.json
```

Linux seccompのsocket/connect/bind拒否を全build/child/testへ継承し、cargo --offline --lockedで実行。

- 新規単体29成功/0失敗（強制終了10件を含む）。
- 新規CLI10成功/0失敗。
- 既存225成功/0失敗。
- 合計264成功/0失敗。通常suiteでignoreのchild driver1件は10停止試験から呼ばれる補助入口で、成功数に加算しない。

監査書込前後の失敗、checksum破損、片側rollback、不明data、ID/入力再利用、並列、保存data再読込、容量上限、fresh/stale/未来/欠損/時計逆転/取得時刻と保存時刻の差、正常解析を検証。既存解析ロジックは無変更。

## 変更一覧

追加：
- `examples/cdk_audited_observation.rs`
- `examples/support/audited_observation_save.rs`
- `tests/audited_observation_save.rs`
- `scripts/test_audited_observation_save.py`
- `docs/cdk-readonly-audited-observation-save-2026-11-08.md`
- `docs/cdk-readonly-audited-observation-save-results-2026-11-08.json`

変更：`examples/support/safe_observation_save.rs`の共有helperと既定no-op checkpointのみ。他の既存327ファイル、既存データ、無関係な未commit状態を保持した。既存reportに当時のhashが残ることは意図した履歴で、更新hashは本JSONに記録。

## K/L. 本番前の未検証・最優先作業

本番取得元認証、監査の外部anchor/owner、保留状態の明示的解決、監査archiveと容量、時計・鮮度要件、実storage停電/長期availability、他writer/consumer迂回制御が未検証。本番接続を許可できる段階ではない。

最優先は取得元/監査の所有者と、UNKNOWN状態をどう手動解決・保留解除するか、履歴保持とidempotencyをどう契約化するかの確定。認証情報や自動再実行を新設せず、合意後にofflineで解決手順を検証する。

今回の実RPC/HTTP、wallet/署名/送金、AGP/Telegram/本番Agent/service操作、本番設定、commit/push、Notion書込、新依存自動取得、新本番credential作成は0。既存本番data・サービスへ操作していない。アカウント原因調査PAUSED_UNKNOWNを維持し、今回の作業を終了する。
