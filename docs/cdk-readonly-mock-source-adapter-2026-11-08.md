# 取得元信頼条件とオフラインMock Adapter — 2026-11-08

## A. 総合判定：PARTIAL

Mock実装/合成統合検証はPASS。公式の現行認証方式・本番取得元/consumer契約はUNKNOWNで、本番接続を許可しない。production_use_allowed=false、実認証UNVERIFIEDを維持。新しい実RPC、credential、Agentを作らない。

## B. ローカル公式資料の確認

- **ローカルの接続方式：VERIFIED local configuration only**。SDK URL_DEVNETはhttp://devnet.rialo.io:4100、既存bounded経路はgetAccountInfo固定。この日現在の公式サービス提供状況を再確認したわけではない。 根拠：`target/debug/build/rialo-cdk-13f613af066df994/out/url_constants.rs:8`, `src/bounded_http.rs:17`, `src/bounded_http.rs:84`。
- **TLS/HTTPSクライアント機能：VERIFIED SDK code**。固定SDK0.18.1 HttpRpcClient::new_with_configはTLS certificate設定を扱う。これはDevNet HTTPS endpointの現在の公式サポート証明ではない。invalid certificate許可は今回使用/変更していない。 根拠：`/home/pc/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rialo-cdk-0.18.1/src/rpc/client.rs:277`。
- **DevNet公式HTTPS/認証付きRPC提供：UNKNOWN**。手元資料に現行公式endpoint・認証方式・trust anchorの確定仕様なし。外部照会は行わない。 根拠：`docs/cdk-readonly-real-source-connection-conditions-2026-11-08.md:21`。
- **公式の真正性確認手段：UNKNOWN**。実producer/peer proof・認証済みreceiptの公式検証手段が今回ローカル資料では確定しない。HTTP200/JSON/hash/account.ownerで代用しない。 根拠：`docs/cdk-readonly-real-source-connection-conditions-2026-11-08.md:23`。
- **producer/保存/consumer接続：VERIFIED fixture path; production MISSING/UNKNOWN**。実producerはstdout生成まで。保存/解析は既存合成policyで接続済み。実producerから認証済み受渡し、実consumer owner/callsiteは未特定。 根拠：`src/bin/devnet_account.rs:110`, `src/readonly_report/observation.rs:27`, `examples/support/gated_report_analysis.rs:178`。

固定SDKのTLS client機能と、現行DevNetが認証済みHTTPSを提供することは別。SDKコードにTLS設定があるだけで公式endpoint/peer proofが確認できたとは扱わない。今回外部通信は行っていない。以前の公開調査や最後のHTTP成功記録も現在の認証仕様の証明にしない。

## C. 信頼条件

|条件|実装状態|必要な規則と限界|根拠|
|---|---|---|---|
|取得元識別|Mock実装／本番仕様待ち|source_idと登録policy ID/revision、network/method/targetを対応させる。自己申告JSONをidentity proofにしない。|`examples/support/mock_source_adapter.rs:144`|
|認証方式|模擬のみ／実方式UNKNOWN|型付き模擬peer結果とpayload/time/metadata bindingをJSON外で与える。実TLS/証明書/署名/credentials検証はしていない。|`examples/support/mock_source_adapter.rs:144`|
|登録|明示fixtureのみ／本番未実装|compiled mock-provider-v1.jsonだけを登録。実registryのowner・trust anchor・審査/認証された配布は外部仕様が必要。|`examples/support/mock_source_adapter.rs:122`|
|更新・失効|Mock memory実装／本番未実装|revision単調増加、失効、古いevidence version拒否、有効期間を検査。CLI再起動をまたぐ実registry永続化/権限制御/antirollbackは未実装。|`examples/support/mock_source_adapter.rs:136`|
|取得時刻と鮮度|既存実装／時計認証未検証|観測完了時刻を模擬evidenceとbindし、明示now/max-ageで再評価。保存/監査日時を代用しない。|`examples/support/observation_freshness.rs:50`|
|改ざん検出|Mock bindingとfixture整合性実装|producerの未改変bytesに結び付く模擬evidenceとhashを比較し、既存固定fixture/source/shapeも検証。hash自体に認証能力はない。|`examples/support/mock_source_adapter.rs:144`|
|取得元不明|拒否実装|未登録source、失効、未知auth結果、期限切れ、policy revision不一致、metadata/data binding不一致はauditで拒否しconsumerを呼ばない。|`examples/support/audited_observation_save.rs:424`|
|認証失敗時|拒否実装／本番未接続|MOCK_FAILEDとしてdurable拒否監査。HTTP200、JSON内authenticated=trueで上書きしない。production_use_allowedは常にfalse。|`examples/support/mock_source_adapter.rs:209`|
|監査|既存拡張|mock_source_id/mock_policy_revision/mock_authenticationをnullable専用項目へ保存。source_authenticationは常にUNVERIFIED。任意provider messageは記録しない。|`examples/support/audited_observation_save.rs:228`|
|consumer許可|合成scopeのみ実装|模擬auth通過に加え既存schema/target/source/freshness/hash・安全保存/監査/重複判定が合格した同一snapshotだけを既存analysisへ渡す。実production許可は別で未成立。|`examples/support/mock_source_adapter.rs:209`|

登録/更新/失効の実owner、真正な配布/永続化/antirollback、信頼anchorと証跡形式は外部仕様待ち。本Mockは登録fixtureをcompileし、revision更新/失効はtest memoryに限定する。CLI再起動で本番registryのように失効状態を共有する機能ではない。

## D. Mock実装

`MockProducer::produce`は既存common JSON v1.0 synthetic fixtureだけを生成。Acquisitionのprivate fieldsにsource_id/revision、模擬peer結果、payload binding、network/method/target/観測完了時刻を保持する。JSONのauthenticated=trueを読んで証拠を作ることはない。

registered/registered-second/unknown-source/auth-failed/auth-unknown/tampered/malformed/unknown-freshness/self-claimed-auth等の既定scenarioのみ。任意URL、command、token/鍵を受け取らない。模擬peerが認証成功でも、形式不正やfreshness不明なら拒否する。これはauth成功とデータ正当性を分ける試験。

既存auditorへの変更はoptionalなmock admission/監査contextのみ。認証模擬失敗はintentの後にrejectedとしてdurable監査し、保存/consumerを呼ばない。旧APIはcontext=Noneで従来どおり。解析・安全保存ロジックは変更せず、新しいcontextを本番認証の許可へ転用しない。

```
Mock producer（fixture bytes＋JSON外の模擬evidence）
  → 登録source/revision/失効/有効期間/模擬auth/binding
  → 既存形式・鮮度・source-policy/hash検証
  → 安全保存・段階監査・重複抑止
  → 既存wrapper / report_analysisと同じanalyze
  → 完了監査・解析結果
```

producerとevidenceはMockコード内のテストモデルで、暗号/TLS/署名されたreceiptではない。SIMULATED_SUCCESS / MOCK_PASSEDを実DevNet認証成功と読まない。全出力のreal_authentication_verified=false、source_authentication=UNVERIFIED、production_use_allowed=falseを維持する。

例（事前に用意した専用owned0700テストdirectoryのみ）：

```bash
cargo run --offline --locked --example cdk_mock_source_adapter -- \
  --store /absolute/private-mock-store --run-id mock-run-1 \
  --scenario registered --now 1970-01-01T00:00:09.000Z \
  --max-age-ms 7000 --target 11111111111111111111111111111111
```

source有効期間0〜20秒、max-age7000ms、1970時刻は合成試験値。正式なTLS/認証/運用SLOではない。

## E/F. 検証結果

```bash
PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_mock_source_adapter.py \
  --output /tmp/mock-source-adapter-new-run.json
```

Linux seccompでsocket/connect/bind等を拒否して全build/test/CLIへ継承し、Cargo --offline --lockedで実行。

- 新規単体22成功、CLI16成功、計38成功/0失敗。
- 既存264成功/0失敗。
- 合計302成功/0失敗。
- 新しいMock経路の実SIGKILL1件、既存10件は単体数に含む。補助child driver1は通常ignoreで、停止試験から起動し件数を水増ししない。

正常なMock取得元、未登録、auth失敗/不明、自己申告auth、改ざん、stale/unknown、未来/期限切れ、JSON破損、revision更新/失効、network/target binding、重複/ID再利用、保存途中failure/実強制終了、audit不整合、正常更新/解析と原本保全を確認。auth失敗時consumer未呼出を確認。Mock成功後でも各データ検証を通らなければ解析しない。

既存225/264は過去分を足したのではなくrunnerで実行した今回の回帰結果。新Mock試験の認証成功は本番成功へ加算しない。

## G. 追加・変更

追加：
- `examples/cdk_mock_source_adapter.rs`
- `examples/support/mock_source_adapter.rs`
- `tests/mock_source_adapter.rs`
- `tests/fixtures/mock_source/mock-provider-v1.json`
- `scripts/test_mock_source_adapter.py`
- `docs/cdk-readonly-mock-source-adapter-2026-11-08.md`
- `docs/cdk-readonly-mock-source-adapter-results-2026-11-08.json`

変更：`examples/support/audited_observation_save.rs`（mock専用admissionとnullable mock_source_id/mock_policy_revision/mock_authentication監査項目。旧API/解析意味は維持）。旧ledgerで項目欠損ならNoneとして読める。既存の実data/監査record自体は変更していない。その他既存335ファイルと無関係な未commit変更はhash/Git状態で保全確認。

## H/I. 未検証・本番までの残作業

1. 現行公式HTTPS/認証付きRPC endpoint、peer identity/trust材料、client認証とserver認証の区別を提供資料で確定。
2. 公式の取得証跡/receiptと検証方法、payload/network/ledger/address/method/timeへの結合、登録/更新/失効authorityを確認。提供されると仮定しない。
3. 実producer/consumer owner/callsite、trusted clock/鮮度、永続registryと監査anchor、UNKNOWN解決/retentionを契約化。
4. 方式が確定してから実verifierと否定試験を追加し、実通信/本番接続は別途明示承認で限定検証。

Mock registry更新はin-memoryのみ。実認証、long-running運用、悪意ある同UID/協調rollback、実disk故障、consumer迂回は資格化していない。これらは既存のUNVERIFIED/falseを覆さない。

## J. 次の最小作業・概算

公式資料とownerが揃った後の信頼契約照合0.5〜1人日が先。実認証adapterは方式確定後の初期見積り2〜5人日で、外部仕様/材料待ちと実通信/本番運用資格化は別。未確定の方式を推測で実装せず、具体的な不足試験がなければMock機能を増やさない。

今回のRPC/HTTP、wallet/署名/送金/秘密鍵、AGP/Telegram/Latch、本番Agent/service/設定、commit/push、Notion書込、本番認証情報の生成/登録/変更は0。既存データ・サービスに操作していない。アカウント原因調査PAUSED_UNKNOWNを維持し、ここで終了する。
