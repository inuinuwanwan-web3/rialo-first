# オフライン取得元Verifier — 2026-11-08

## A. 総合判定：PASS（OFFLINE_MOCK_ONLY）

Mock producer → Verifier → 安全保存 → 既存wrapper → report_analysis相当の既存解析 → 監査をオフラインで検証した。本番取得元認証はUNVERIFIED、production_use_allowed=false。TLS/DevNet通信/本番Agent接続は行っていない。本PASSは本番認証の成立を意味しない。

既存の公式RPC調査とMock Adapterを再利用。正規endpointや証明書を再照会せず、HTTP/HTTPSの記述差および公式認証/proof未確定という結論を維持。

## B. 実装した機能

- `examples/support/offline_source_verifier.rs:32`：プロセス内registryとVerifier。登録はcompiled mock-provider-v1と完全一致する合成policyのみ。任意の本番取得元/credentialは登録不可。
- `examples/support/offline_source_verifier.rs:37`：4KiB上限、serde型・必須項目・未知field・重複JSON key検証。自己申告で信頼を作らず、同じsourceの再登録を拒否。拒否で既存登録を上書きしない。
- `examples/support/offline_source_verifier.rs:54`：既存adapterの単調増加revision・失効を再利用。未登録失効/古いrevisionを拒否。失効解除APIなし。
- `examples/support/offline_source_verifier.rs:61`：source ID、型付き模擬peer判定、policy期限、network/address/method、payload/time bindingを既存authorizeで確認。既存validate_fixtureで形式・鮮度・整合性を再評価。
- `examples/support/offline_source_verifier.rs:79`：runが結果を既存監査付き経路へ渡す。拒否時も監査へ固定理由を記録し、保存/consumerを呼ばない。監査失敗は成功扱いにしない。
- 判定出力はverifier_decision/verifier_reason/mock_authentication_verifiedと実transport/producer/ledger/stateの検証フラグを分離。実検証フラグは全てfalse。MOCK_VERIFIEDはVerifier通過だけを示し、保存・重複・解析・監査の最終成功はstatus=completeで判断する。

認証はAcquisitionのprivate fieldsにある型付き模擬peer結果を使用。JSON内のauthenticatedやSHA-256だけから成功を作らない。hashは模擬evidenceとbytesの結合/整合性用であり、実認証proofではない。

policy期間は既存fixtureの1970-01-01T00:00:00.000Z〜00:00:20.000Z（両端を含む）。観測時刻は既存合成fixture、検証例now=00:00:09.000Z/max-age=7000ms。本番値ではない。既存timestamp parserは1970年以降が対象で、epoch前は無効時刻として拒否する。registry/失効はプロセス内のみで、再起動を越える永続化・承認権限・rollback耐性は保証しない。

## C. 既存経路との統合

```
既存produce(合成scenario / private mock evidence)
 → Verifier登録照合・模擬認証・期限/失効・metadata binding
 → 既存validate_fixture(形式/鮮度/hash)
 → 既存run_mock_with_hook
 → durable intent / validation
 → 安全保存(data/observation.json)
 → wrapperによる同一snapshot再検証
 → 既存解析ロジック
 → 最終監査(audit.json)
```

監査は開始・拒否・保存・consumer実行の各段階を区別する既存設計を再利用。Verifierで通過したデータでも重複や監査異常ならconsumerへ渡さない。実report_analysisの解析ロジック自体は無変更。正常ケースのnot_found解析成功は、実アカウント存在やTx成功の証明ではない。

## 呼び出し方法

新しいネットワークCLIやAgentは作成していない。Rustのオフライン利用入口はVerifier::default() → register_mock(FIXTURE) → run(&produce(...), store, run_id, now, max_age_ms, target)。storeは隔離privateディレクトリ、時刻/鮮度/対象は明示する。確認専用verifyは保存もconsumer呼出しも行わない。登録/失効APIはResultで拒否理由を返すが、registry操作履歴の永続監査は未実装。

再現コマンド（出力は未存在の一時パスを明示）：

```bash
PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_offline_source_verifier.py --output /tmp/rialo-verifier-new-results.json
```

runnerはLinux seccompを導入してからCargo --offline --lockedと旧runnerを実行。ネットワーク拒否を子へ継承し、依存関係の取得を行わない。

## D. テスト

|対象|成功|失敗|
|---|---:|---:|
|新規Verifier単体・統合|32|0|
|既存Mock unit/CLI|38|0|
|従前の既存回帰|264|0|
|既存合計|302|0|
|全体合計|334|0|

新規は正常解析、空registry/未登録、期限切れ/境界、epoch前、失効/古いrevision、network/address/method不一致、改ざん/不正JSON、模擬認証失敗/不明、自己申告、重複登録/field、policy偽装、登録サイズ超過、stale/unknown/未来、鮮度境界/再評価、重複処理拒否、監査異常時consumer未呼出を確認。

既存302件は今回runnerから実行した件数。過去の実績を足したものではない。既存の強制終了child11件は旧単体に含み、補助ignored driverを二重加算していない。ネットワークはsocket/connect/bind/listen/accept等とio_uringをseccompで拒否し、IPv4/IPv6/Unix拒否probeを確認。匿名Unix socketpairのローカルIPCだけを許可。

開発中に型変換のコンパイル誤り1件と、初回32ケース中7件の不一致を修正。うち6件は監査の固定理由allowlistによる正規化、1件は既存parserのepoch前入力制約にテスト期待値が合っていなかった。固定理由4種類の追加と期待値修正後、一括再実行して上記334件成功。失敗のない最終結果と開発中の修正履歴を混同しない。

## E. ファイル

新規実装：examples/support/offline_source_verifier.rs
新規テスト：tests/offline_source_verifier.rs
新規runner：scripts/test_offline_source_verifier.py
既存変更：examples/support/mock_source_adapter.rs（crate内metadata accessor/authorize再利用、WrongMethod合成scenario追加）
既存変更：examples/support/audited_observation_save.rs:436（Verifierの固定拒否理由4種類を監査allowlistへ追加）
新規記録：本Markdownと対応JSON。

Cargo依存・既存解析・実producer・実データ・設定は変更していない。既存の無関係な未commit変更を維持。変更対象外の既存ファイルはbaseline hash不一致0件。

## F. 本番認証で未検証

1. 正規HTTPS接続先・運営者・TLS証明書/hostname/失効検証。Mock成功は実peer認証ではない。
2. 公式応答署名/receipt/state proof/台帳genesisやnetwork incarnation識別。
3. 永続registry、管理者承認、真正な登録配布、再起動後の失効・antirollback・policy更新・永続管理監査。
4. 実producer→証跡付き保存→consumerの実行主体/契約・迂回防止。
5. trusted clock/本番max-age、監査anchor/retention/容量、UNKNOWN復旧、長期負荷。

既存storeの重複key保持とlockは再利用したがglobal exactly-onceは保証しない。監査checksumは同UID再hash/協調rollbackへの認証保証ではない。監査書込不能時は非成功として返し、永続記録できたとは主張しない。

## G. 次の最小作業

永続Mock registryとその操作監査の設計・実装（登録/失効revisionをatomic保存、再起動/rollback/同時更新/監査失敗を拒否する否定試験）。目安1〜2人日。実認証仕様を作り上げず、引き続きMock scope/production=falseを維持する。

## H. 本番接続までの残作業・概算

- 正規endpoint/信頼authority/consumer保証レベル契約確認：資料が揃ってから0.5〜1人日。
- 永続registry・失効・操作監査：1〜2人日目安。
- 実TLS/evidence adapterと否定試験：方式確定後2〜5人日目安。
- 保存後binding・consumer唯一入口・時計/監査/復旧/長期運用の資格化：契約/要求未定義で総工数UNKNOWN。別途見積り。

上記は概算であり実測工数や確約ではない。外部回答待ち・実通信/本番承認待ちは含まない。今回は本番接続不可、追加RPC承認を要求/実行せず終了する。

## 安全・保全

実DevNet/RPC/HTTP 0件。署名/送金/秘密鍵操作、本番Agent、AGP/Telegram/Latch、サービス操作、設定変更、GitHub commit/push、Notion操作は0件。既存data/過去報告書は保全。試験は隔離一時ディレクトリ内。build成果物のみ更新されうる。サービスの自律的状態変化まで監視して不変を保証した意味ではない。
