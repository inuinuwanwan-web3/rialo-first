# 公式RPC仕様調査とVerifier設計 — 2026-11-08

## A. 総合判定：PARTIAL

公開資料調査と既存302件のオフライン回帰は完了。本番取得元の認証はUNVERIFIED、production_use_allowed=falseを維持する。今回の変更は本報告書と対応JSONの新規作成だけ。実装・設定・過去記録は変更していない。

新しい証拠は、配布TypeScript SDKのHTTPS記載と、公開Rust SDK定数との不一致。これを正式な移行履歴・現在の正規接続先・証明書検証済みとして扱わない。原因調査PAUSED_UNKNOWNは再開していない。

## B. 公式RPC仕様の確認

確認日はいずれも2026-11-08。公開資料の閲覧のみで、記載されたRPC hostへ接続・証明書確認・GET/POST・疎通確認は行っていない。検索索引の取得日や相対的なpublish日付をサービス変更日へ換算しない。

|項目|判定|証拠と限界|
|---|---|---|
|Rust SDK0.18.1のDevNet URL|VERIFIED documentation/local|S3公開定数はHTTP :4100。ローカル生成定数と一致。現在の稼働状況はUNKNOWN。|
|HTTPS endpoint記載|VERIFIED publisher documentation; current canonical UNKNOWN|S4配布SDK README ConstantsにHTTPS :4101。直閲覧403のため検索索引経由。repositoryとしてSubzeroLabs/rialoを表示。配布物全体・証明書・運営者の別経路確認はしていない。|
|別のSDK例示URL|VERIFIED example only|S5 Getting Startedにapi.devnet.rialo.xyzのHTTPS例。例示を正規URLへ昇格しない。|
|公式Docs|ACCESS LIMITED|S1公式ページの導線はS2。閲覧時は認証画面。ログイン・認証回避なし。Docs認証とRPC認証は別。|
|API key / mTLS / token付きRPC|UNKNOWN|発行・scope・失効・料金・TLS要件の公式仕様を確定できない。非提供と断定しない。|
|RPC応答署名・台帳proof|UNKNOWN|署名形式・署名者・信頼root/checkpoint・finality検証の公式仕様未確認。|
|network識別|PARTIAL|S6のrialo:devnetはSDK設定/ウォレットnamespace。ローカルnetwork=devnetも設定値。これだけで同一genesisやリセット前後の台帳を証明しない。|
|SDK取得元検証|PARTIAL|ローカルSDKにはTLS client設定あり。固定HTTPの現経路に実peer認証/evidence bindingはない。ConfigHashPrefixはTx replay対策で、RPC状態proofの代替ではない。|
|endpoint変更履歴|UNKNOWN|S3/S4/S5は記述差。S7は公開取得404、S8の閲覧可能一覧でも対象履歴を確定できない。変更日時・旧新の正規性を推測しない。|
|公式trust情報登録/更新/失効|UNKNOWN|取得元registry、公式発行authority、認証材料の更新/失効手順は資料不足。Mock memory revisionは代替にならない。|

## C. HTTPS/TLS/認証の区別

TLSクライアント機能はローカルSDKに存在するが、現在のDevNet HTTPSサービス・証明書・失効動作を検証した意味ではない。公開Rust定数のHTTP :4100、配布TS資料のHTTPS :4101、Rust getting-started例の別hostを自動的に相互置換しない。

TLSサービス名と証明書パスの検証は通信相手の認証に必要（S9）。TLSの通信保護（S10）と、相手が返すブロックチェーン状態そのものの正当性は別。API keyがあるとしてもclientの利用権認証とserverの身元を区別する。HTTP200、JSON妥当性、SHA-256、account.owner、wallet署名の例をRPC取得元認証へ流用しない。

## D. 認証方式の比較

|方式|取得元/経路/データの保証範囲|コスト・難度|公式根拠/未確認|判断|
|---|---|---|---|---|
|A: 公式HTTPS RPC + TLS検証|CA/hostname/有効期間等を検証した接続相手の認証。正規hostの公式確認が前提。。暗号化・通信中の整合性を保護。相手の誤答・不正ノード・古い台帳は防げない。|低〜中 / 中|配布SDKにHTTPS記載あり。現行正規仕様・稼働はUNKNOWN。endpoint記述の不一致、CA/clock/失効方針、保存後の証跡binding。|条件付き優先候補。今回は未採用・未接続|
|B: 公式の認証付きRPC|方式不明。API key等はclient利用権の認証で、server/台帳の認証とは別。TLSの併用が必要。client credential単独では状態の正しさを示さない。|UNKNOWN（契約・発行・rotation次第） / UNKNOWN|UNKNOWN。発行元・権限・更新/失効・server認証・料金の公式仕様不足。|仕様待ち。credentials生成なし|
|C: 署名付きデータ・検証可能な証明|署名者の信頼anchorと署名対象binding次第。署名だけでは秘匿なし。必要ならTLS併用。署名者の主張と台帳proof検証を区別。後者にはroot/checkpointとproof仕様が必要。|中〜高（方式未確定） / 高/UNKNOWN|RPC応答署名・状態proof・信頼rootの公式仕様はUNKNOWN。鍵失効、replay、canonical encoding、finality/ledger binding。|独自公式仕様を発明せず保留|
|D: 信頼済み中継サービス|中継運営者を別途信用する構成。TLSで中継まで保護。HTTP上流の問題を自動解消しない。上流検証なしでは上流の不正状態を検出できない。|高（サービス運用・監査・失効） / 高|今回調査で対象サービスの公式提供はUNKNOWN。追加trust boundary、relay障害、上流真正性、運用責任。|今は新サービスを作らない|
|E: 現行HTTP RPC|固定URLは接続先指定でありpeer認証なし。TLS保護なし。HTTP200/JSON/hashは通信相手・台帳を証明しない。|既存実装再利用は低い / 低|Rust0.18.1公開定数とローカル定数に記載。経路改変・偽装、盗聴、古い/誤った応答。|本番認証済みsourceとして拒否|

## E. 採用可能な方式

**Aを条件付きで優先する設計案**。配布SDKにHTTPS候補があり、既存の制限付きHTTP clientを再利用できる可能性があるため。現在採用済み・本番接続可能とは判定しない。正規endpointと信頼authorityが公式・運用責任者の証拠で確定するまでallowlistやtransport設定は変更しない。

consumerが必要とする保証が「認証したRPC相手の主張」までか「暗号学的に検証した台帳状態」までかを先に定義する。前者を選んでも後者を保証したとは扱わない。後者が必須ならCの公式proof仕様が得られるまで拒否する。独自の署名フォーマットや未確認RPCメソッドを公式仕様として作らない。

## F. Verifier設計案（今回は未実装）

### 1. trust_registration

状態：DESIGN_ONLY。owner承認したsource_id/policy_id/revision、exact scheme-host-port、許可method、network label、認証方式、信頼anchor、取得根拠、有効期間、要求evidence levelを登録。JSON自己申告で登録しない。

依存条件：正規接続先と管理者・承認経路の確定。

### 2. update_revocation

状態：DESIGN_ONLY; mock memory revision exists。承認された更新のみ、revision単調増加・rollback拒否・失効即拒否・期限切れ拒否。永続registryと再起動後の失効維持をテストする。

依存条件：実registry権限/保護/配布手順。CA失効確認の方法・頻度・通信予算は別途決定。

### 3. transport_authentication

状態：DESIGN_ONLY。管理clientがTLS証明書パス/host/時刻を検証して結果を型付きevidenceとして発行。入力JSON内のauthenticated=trueを採用しない。証明書検証無効化・HTTP fallback禁止。

依存条件：HTTPS endpoint公式確認・trust store/clock方針・制限付きclient試験。

### 4. bounded_transport

状態：EXISTING_HTTP_LIMITS_REUSABLE; HTTPS integration untested。最大1request、retry0、redirect禁止、total10秒/connect3秒/read3秒/body1MiBを継承。新接続先の自動許可や疎通はしない。

依存条件：実通信は別承認。既存制限コードへの変更は今回なし。

### 5. receipt_binding

状態：DESIGN_ONLY; real evidence missing。受信bytesとsource/policy revision/endpoint/method/request id/target/network/取得開始完了を管理client evidenceへ結合。保存JSONだけで本物のreceiptを復元しない。

依存条件：保存後も認証根拠を保持するローカルtrust boundaryと監査仕様。

### 6. network_address

状態：ADDRESS_VALIDATION_EXISTS; cryptographic network UNKNOWN。要求addressとreport targetを厳密照合。devnet/rialo:devnetは設定識別として検査し、genesis/rootの検証済み扱いにしない。

依存条件：公式台帳識別方式・再初期化時のepoch/root変更方針。未確認RPCメソッドを仮定しない。

### 7. time_freshness

状態：EXISTING_EXPLICIT_TEST_CLOCK; production clock pending。取得完了時刻で判断毎に再評価。欠損/不正/未来/stale/unknown拒否。許容鮮度は用途ownerが決定し、保存時刻や古いfresh結果を流用しない。

依存条件：trusted clock/skew/用途SLO。

### 8. separate_verdicts

状態：DESIGN_ONLY。transport_peer_verified/producer_attestation_verified/ledger_identity_verified/state_proof_verified/freshness_verifiedを別々に保持。TLS成功をstate proofへ昇格しない。

依存条件：consumerが必要とする保証範囲の明文化。

### 9. audit

状態：EXISTING_MOCK_AUDIT; production hardening pending。run id/時刻/hash/policy revision/非秘密の検証結果/拒否理由を耐久記録。引渡し前intentと引渡し後結果を区別し、監査失敗や不明結果で成功/自動再送にしない。

依存条件：同UID再hash/同時rollbackに強いanchor、retention/rotation/容量/復旧承認。

### 10. consumer_admission

状態：MOCK_ONLY; production denied。承認された要求evidence levelの全成立、schema/target/network/freshness/hash/重複/保存/監査の全通過時だけ同一snapshotを渡す。未認証・未知・失効・proof不足でfail-closed。Mock成功は本番へ昇格しない。

依存条件：本番consumer owner/callsiteと唯一の入口。production_use_allowed=false維持。

設計をコード化できるのは型付きの証拠レベル・deny-default policy判定・オフライン否定fixtureまで。実認証材料・公式proof codec・台帳root照合は未確定のまま実装しない。本番用の鮮度閾値、保存先、権限、登録証明書/credentialは新規作成しない。

## G. オフライン検証

既存runner `scripts/test_mock_source_adapter.py:17` を無変更で再実行。Cargo --offline --locked。Linux seccompでsocket/connect/bind/listen/accept/accept4とio_uringを拒否して子へ継承。IPv4/IPv6/Unix socketの拒否probeを確認。匿名Unix socketpairのローカルIPCのみ許可。

|内訳|成功|失敗|
|---|---:|---:|
|既存Mock unit|22|0|
|既存Mock CLI|16|0|
|既存の従前回帰|264|0|
|合計|302|0|

今回の新規テスト0件。制御された子プロセス停止11件（Mock1、従前10）は既存単体数に含む。補助ignored child driver1件を成功へ加算しない。正常Mock、認証不明/失敗、自己申告、改ざん、stale/unknown/未来、失効/revision、network/target、重複、保存停止、監査不整合、解析成功を再確認。これは実TLS/実DevNet認証や本番consumer接続の成功ではない。機械可読の今回実行結果を対応JSON内のregression.raw_resultへ保存。

## ローカル証拠と既存接続範囲

- `src/bin/devnet_account.rs:110`：READ ONLY query。66行execute guard、176行JSON stdout。実保存schedulerなし。
- `src/bounded_http.rs:84`：SDK URL_DEVNETを使用。17行getAccountInfo allowlist、91-102行no_proxy/redirect/retry/timeout。
- `target/debug/build/rialo-cdk-13f613af066df994/out/url_constants.rs:8`：固定SDK生成HTTP URL_DEVNET。
- `/home/pc/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rialo-cdk-0.18.1/src/rpc/client.rs:277`：SDK TLS client設定はある。サーバの現行HTTPS提供証明ではない。
- `src/readonly_report/observation.rs:27`：ローカル観測metadata。暗号学的な取得元証明ではない。
- `examples/support/mock_source_adapter.rs:144`：型付き模擬peer結果とpayload/metadata binding。122行fixture登録、136行memory revision/失効、245行実UNVERIFIED/false。
- `examples/support/audited_observation_save.rs:279`：保存/監査/consumerの合成統合。595行inspect、665行未完了の自動replay禁止。
- `examples/support/gated_report_analysis.rs:178`：既存fixture検証入口。188行合成schema制限、166行既存解析consumerを再利用。
- `scripts/test_mock_source_adapter.py:17`：Linux seccompを継承しoffline cargo/CLI/既存264検査を実行。

実producerはstdout生成まで。保存・監査・wrapper→report_analysisの解析ロジックは合成fixtureで成立。本番producerからの認証済み受渡し・自動保存更新・本番Agent consumerのowner/callsiteは未成立/未特定。report_analysisの歴史解析をそのまま最新データ用本番Agentとみなさない。

## H. 未確認事項と外部依存

1. 正規HTTPS接続先、HTTPとの共存/移行履歴、運営者・証明書/trust anchorと失効方針。
2. 認証付きRPCの提供/登録手順、client認証とserver認証の各責任範囲。
3. 応答署名/取得receipt/台帳proof・genesis/checkpoint/network incarnation識別の公式仕様。
4. 本番trust registry owner、更新/失効/antirollbackの承認・配布・永続化。
5. clock/skew/max-age、consumer要求保証、本番callsite/実行主体/保存先/更新周期。
6. 外部監査anchor、保存期間・rotation/容量・安全な削除、保留処理の承認復旧。

未知は機能不存在の意味ではない。公開Docsのアクセス制限・配布資料の記述差・サービス検証禁止により、現在の仕様を確定できない部分を残した。

## I. 本番接続までの残作業

優先A：公式endpoint/trust契約とconsumer保証要件を確定 → 型付きevidenceと登録/失効policyをオフライン実装/否定試験 → 承認された実transportの検証 → 保存後の同一snapshot/evidence結合と唯一の引渡し入口。

優先B：永続registry/失効antirollback、監査の外部anchor、retention/rotation、UNKNOWN解決手順、時計監視、長期負荷/障害運用。

優先C：公式proofが提供される場合のstate verificationや複数取得元照合。複数ノード多数決だけで正当性を証明したとは扱わない。

実通信・本番接続は別途明示承認。今回追加承認を必要とする操作は実施していない。

## J. 次の最小機能と概算

**通信を行わないtyped evidence/policy evaluator**を新規独立moduleとfixtureで実装する案。peer/source/ledger/state/freshnessの保証を分離し、未登録・失効・期限切れ・古いrevision・自己申告auth・endpoint/method/network/address/time/hash不一致で拒否する。TLS成功だけではstate_proof_verifiedにならないことをテスト。既存Mockと解析consumerは再利用しproduction_use_allowed=falseを維持する。

概算：オフライン実装/否定試験1〜2人日。公式/運用trust契約レビュー0.5〜1人日（必要資料が揃った後）。実TLS adapterは別途2〜5人日を目安とするが、方式・local dependency・必要な証跡仕様次第。外部回答待ち、実通信/本番資格化は含まない。見積りは提案であり実測工数や確約ではない。

## 保全確認

調査前baselineの既存343ファイル（src/examples/scripts/tests/docs/Cargo.toml/Cargo.lock）についてSHA-256不一致0件。既存の未commit変更を維持。作成は本Markdown・対応JSONだけ。Cargoビルド成果物と隔離一時テストdataは開発用で本番dataではない。AGP/Telegram/Latch/サービスへの操作、本番設定変更、commit/push、Notion操作は0件。公開資料閲覧のHTTPは実施したが、DevNet RPC/HTTPは0件、オフラインtestの外部通信0件。サービスを操作していないことは、外部での自律的な状態変化を監視して不変を保証した意味ではない。

## 出典（確認日2026-11-08）

- **S1** [Docs link / Rialo Read Path](https://www.rialo.io/for-devs) — DIRECT_PUBLIC_PAGE。公式開発者ページからdocs.rialo.ioへの導線を確認。Read Pathの説明だけではRPC認証仕様を確定できない。
- **S2** [documentation entry](https://docs.rialo.io/) — ACCESS_LOGIN_REQUIRED。公開閲覧ではアクセス認証画面へ遷移。認証回避・ログインなし。RPC自体が同じ認証を必要とする証拠ではない。
- **S3** [URL_DEVNET / auto-generated from schema](https://docs.rs/rialo-cdk/latest/rialo_cdk/constants/constant.URL_DEVNET.html) — DIRECT_PUBLISHED_SDK_DOCUMENTATION。公開Rust SDK定数はhttp://devnet.rialo.io:4100。ローカル生成定数と一致。現在の稼働保証ではない。
- **S4** [Constants; Repository](https://www.npmjs.com/package/%40rialo/ts-cdk) — SEARCH_INDEXED_PUBLISHER_README; direct page 403。URL_DEVNETにhttps://devnet.rialo.io:4101を記載。repositoryはSubzeroLabs/rialo。配布SDK資料上のHTTPS候補であり、サービス稼働・証明書・正規移行の証明ではない。
- **S5** [Getting Started; ConfigHashPrefix description](https://docs.rs/rialo-cdk/latest/rialo_cdk/) — DIRECT_PUBLISHED_SDK_DOCUMENTATION。Getting Started例はhttps://api.devnet.rialo.xyz。例示URLを現行正規接続先に昇格しない。ConfigHashPrefixはチェーン間Tx replay protectionの説明であり、取得状態の正当性証明ではない。
- **S6** [Networks; chain definitions re-exported from ts-cdk](https://www.npmjs.com/package/%40rialo/frost-core) — SEARCH_INDEXED_PUBLISHER_README; direct page 403。Devnet chain IDとしてrialo:devnetを記載。設定・wallet namespace識別であり、台帳/genesisの暗号学的識別ではない。
- **S7** [repository landing](https://github.com/SubzeroLabs/rialo) — 404_PUBLIC_ACCESS。公開履歴を取得できず。非公開・削除・不存在のいずれかは断定しない。
- **S8** [public repositories visible on organization page](https://github.com/SubzeroLabs) — DIRECT_PUBLIC_PAGE。閲覧可能な公開一覧から対象SDKの移行履歴を確定できなかった。全組織の非公開履歴を調べた意味ではない。
- **S9** [1.1; 1.2; service identity verification](https://www.rfc-editor.org/rfc/rfc9525) — DIRECT_STANDARD。TLSサービス名照合と証明書パス検証は必要。Rialoのサービス提供状況を示す資料ではない。
- **S10** [Abstract; TLS 1.3 overview](https://www.rfc-editor.org/rfc/rfc8446) — DIRECT_STANDARD。TLSの通信保護の一般的根拠として使用。Rialo採用バージョンは未確認。この公開ページには後継RFCへの案内があり、最新規格の確定としては扱わない。
