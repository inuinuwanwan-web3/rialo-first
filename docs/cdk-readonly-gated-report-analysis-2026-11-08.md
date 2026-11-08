# 保存観測JSONから既存解析consumerへのオフラインwrapper — 2026-11-08

## A. 総合判定：PASS（合成fixtureによるオフライン統合範囲）

本番接続可能とは判定しない。前回producer/consumer調査・147件構成を再利用し、新Agent・実通信・サービス操作は追加しない。

## B. 呼び出し方法と実装

```bash
cargo run --offline --locked --example cdk_gated_report_analysis -- \
  --input tests/fixtures/observation_metadata/synthetic-1.json \
  --now 1970-01-01T00:00:09.000Z --max-age-ms 7000 \
  --target 11111111111111111111111111111111 \
  --fixture-policy synthetic-v1
```

入力は1件だけ。nowと許容時間は明示必須で既定の本番値なし。上記はsynthetic試験値で、現在の実観測や正式SLOではない。--fixture-policy省略/未知policyは拒否。任意policy fileや実行commandを引数で受けない。

entryは`examples/cdk_gated_report_analysis.rs`、coreは`examples/support/gated_report_analysis.rs`。入力の拡張子・秘密情報を含み得るpath・非regular/symlinkを拒否し、Linux O_NOFOLLOW/O_NONBLOCKとinode照合でopen時の置換にもfail-closed。上限1MiBのbytesを一度取得し、元fileは書き換えない。既存parser/日時検証、target/source/type照合、既存freshness gate、digest照合を通った場合だけconsumerを呼ぶ。

## C. 取得元・整合性とconsumer接続

`tests/fixtures/trusted_sources/synthetic-v1.json` は明示したテスト専用登録fixture。policy ID、合成producer ID、期待network/operation/address/source/method/transport、元fixtureの正確なdigestをcompiled policyとして保持する。取得元labelとSHA256だけを本番認証とは扱わず、source_authentication_verifiedは常にfalse。実データ/未登録reportは拒否する。callerがinputから生成したhashを信頼情報として渡して登録を回避する入口はない。

consumerは`src/bin/report_analysis.rs:28`と同じ既存`offline_reports::analyze`を**in-processで直接呼ぶ**。外部inputからcommand/binaryを指定・起動できない。既存consumerのpath入力仕様に合わせ、同一bytesを0700一時dir/0600 create-new JSONへ保存して渡し、終了時に清掃する。元schemaや値を変換・推測補完しない。consumer読込後も同一bytesを照合する。歴史解析CLIは変更しない。

拒否はstatus=rejected/reason/evaluated_at_utc/consumer_invoked/analysis=nullをJSONで出しexit2。gate拒否はgate固有reasonも残す。consumer error/panic/想定外resultは失敗として返す。未検証の自由文や元payloadを拒否ログに出さない。freshでも元not_foundとverification=falseを維持し、account存在/Tx成功/操作許可にしない。

評価時刻はcaller指定のnow。形式不正ならnullとして記録し、入力文字列をそのままエラーへ反射しない。毎回gateを評価し、cached gate envelopeを共通reportの代わりに入れても拒否する。時計の正しさ・過去nowの悪意ある再指定は本番で別途制御が必要。

## D. 検証

```bash
PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_gated_report_analysis.py \
  --output /tmp/gated-report-analysis-new-run.json
```

runnerがLinux seccompでsocket/connect/bind等を拒否してから、全build/test/CLI childを起動。新規単体22成功、実wrapper CLI16成功、既存contract13/E2E16/回帰118成功、合計185成功/失敗0。consumer異常の試験はcompiled test callbackのErr/panicを使い、CLIへ任意commandを指定する仕組みは追加しない。

初回単体は21成功/1失敗。未知sourceの期待reasonをuntrusted_sourceとしていたが、既存validatorが先にinvalid_observation_sourceで正しく拒否していた。期待値のみ修正し、再検証で22成功。既存の拒否制限は緩めていない。

|必須ケース|確認|
|---|---|
|正常/fresh/consumer引渡し|共通JSONを読込み、既存解析total_reports1/not_found1を取得|
|stale/unknown/未来|consumer未呼出で拒否|
|対象/取得元不一致|consumer未呼出で拒否|
|改ざん/不正JSON/欠損/型不一致|形状/sourceまたはpinned digestで拒否|
|古いfresh判定再利用|gate envelope入力拒否、同一reportを後のnowで再評価して拒否|
|consumer異常|Err/panic/不正resultを安全失敗、analysis=null|
|原本保全|read/hash/同一bytes試験と全baseline照合|
|通信/サービス|通信0、サービス変更0、実Agent接続0|

## E/F. ファイルと既存への影響

追加：
- `examples/cdk_gated_report_analysis.rs`
- `examples/support/gated_report_analysis.rs`
- `tests/gated_report_analysis.rs`
- `tests/fixtures/trusted_sources/synthetic-v1.json`
- `scripts/test_gated_report_analysis.py`
- `docs/cdk-readonly-gated-report-analysis-2026-11-08.md`
- `docs/cdk-readonly-gated-report-analysis-results-2026-11-08.json`

既存変更0。開始時314ファイルの内容と未commit変更を保持。既存の解析/ゲート/producer/SDK/監視設定は無変更。入力JSONは変更しない。新しい本番取得・保存writerやAgentを作成していない。

## G/H/I. 未検証・本番までの条件・次作業

本wrapperが扱う信頼済み取得元はsynthetic fixtureだけ。本番sourceの認証/登録/owner/manifest配布と更新権限は未実装。用途別鮮度・時計ずれ・同時更新・永続snapshot運用・実consumerの迂回防止・停止再開も未資格化。SIGKILL/abort/OOMでは構造化errorを出せず、外側callerの非0/出力欠損拒否が必要。Linux readガードは悪意ある同UIDや全ancestor raceへの完全な防御を主張しない。

次は具体的なconsumer owner/利用目的と、本番用取得元信頼をどう提供するかの契約を確定する。合意前にfixture制限を緩めたり、本番へ接続しない。アカウント原因調査のPAUSED_UNKNOWNも維持。今回のoffline統合検証完了で停止。
