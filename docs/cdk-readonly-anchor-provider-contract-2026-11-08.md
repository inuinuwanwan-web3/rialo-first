# Anchor Provider契約 v1・オフラインFixture検証（2026-11-08）

## A. 判定：PARTIAL

Provider非依存の必須契約とFixtureを確定した。provider固有のdeployment profileと本番設定は未確定。本番不可、`production_use_allowed=false`。独立した信頼基点は未確保。既存556成功・0失敗・5ignoredを照合し、今回実行でも維持した。

## B. 契約仕様（15項目）

各条件は本番採用時のMUST要件。Fixture成功を実世界の要件成立とは扱わない。

|No.|項目|必須条件|検証方法|未確定の導入条件|
|---|---|---|---|---|
|1|管理主体|Provider owner・運用者・緊急復旧承認者を登録。端末利用者の自己申告を認証としない|FixturePrincipal別の操作拒否を確認|実owner/account/認証bootstrap UNKNOWN|
|2|独立性|最新期待digestをRegistry/Checkpoint/端末backupと同時に復元できない領域に保持|既存whole-store攻撃とNOT PROTECTEDケースを再実行|実保存領域・提供者の復元権限 UNKNOWN|
|3|管理者分離|reader/writer/adminを分ける。writerは登録・失効不可。管理credentialを端末backupに含めない|reader更新拒否、writer登録/失効拒否、impostor拒否|OS/実IAMでの分離 UNKNOWN|
|4|登録|owner承認済みnamespace/初期Snapshot/digest/Counter0を照合。自動再登録は禁止|正常/重複登録、失効後再登録、未登録を下位回帰で検証|正式な初期状態承認者・台帳 UNKNOWN|
|5|revisionとdigest|管理revision・local sequence・Registry revision・generation・Counterを区別して結合|旧revision/旧digest、Counter bindingを回帰検証|実ProviderのCAS/最大revision管理 UNKNOWN|
|6|認証・認可|身元はrequest JSONのroleではなく信頼済みtransport/credentialから決定。least privilege|Fixture enumでpolicy判定を検証。実認証とはしない|実SigV4資格・TLS・失効配布 UNKNOWN|
|7|更新意図|before digest/revision、candidate Snapshot、update IDを固定し合法遷移のみ許可|stale intent/不正prefix/Counter遷移を回帰検証|実原子的書込/競合処理 UNKNOWN|
|8|確定・二重防止|candidate保存・監査証拠・意図一致を確認して確定。request ID重複拒否|正常更新、重複request/commit、再実行拒否|実APIの結果不明時の照会方法 UNKNOWN|
|9|失効・再登録|失効は同namespaceの終端。新trust epochは別承認・旧epoch参照を拒否|正常失効、pending中失効、復活拒否|新epochの承認・credential失効 UNKNOWN|
|10|障害復旧|曖昧な更新は停止。障害前に承認したbefore/after証拠だけで明示復旧|既存子SIGKILL、stage復旧、候補不一致、復旧再実行|power loss/Provider災害復旧/親tip消失 UNKNOWN|
|11|rollback拒否|最新の独立状態と照合。local署名やhashだけを最新性根拠にしない|Registry/Checkpoint/local Anchor/Authority巻き戻しの条件別試験|Providerと独立witness同時攻撃への耐性 UNKNOWN/NOT PROTECTED|
|12|監査・保持|revision/operation/request ID/状態digest/判定/根拠を保存。証拠欠落時は拒否|receipt auditの欠落・変更拒否。既存管理履歴再検証|独立監査/WORM設定/保持期間・privacy/費用 UNKNOWN|
|13|Provider障害|無応答/期限超/不正形式/認証不明/監査欠落でconsumer false。cache permit禁止|Fixture無応答・遅延・不正JSON・duplicate field・改ざん・失効後cache拒否|実socket/DNS/TLS/接続時間/redirect/retry制御 UNKNOWN|
|14|長期運用・費用|承認済みquota/retention/予算と期限前移行を用意。超過時自動課金しない|Fixtureは1MiB・明示deadline最大10秒。実課金試験なし|運用頻度・保管量・料金適用・継続費 UNKNOWN|
|15|consumer証拠|v1 receiptのprovider/namespace/request ID/tick/revision/digest/auditを厳格検査し再評価。raw receiptを許可tokenにしない|正常経路から既存Guard/Verifier/合成consumerへ。異常はconsumer0|本番consumer経路強制・実鮮度SLO UNKNOWN|

### 状態・証拠形式

状態機械は既存Authorityの未登録→登録→更新準備→確定/中止、登録/準備→失効を再利用。失効は同一namespaceの終端。新しいtrust epochへの再登録は独立管理者の別承認を要し、古いbackupから自動生成しない。revision更新、before digest、candidate Snapshot、Counter/binding、update ID、重複request拒否、明示復旧は既存コードのまま。

consumer用receiptは`schema/scope/production_use_allowed=false/provider/namespace/request_id/request_tick/revision/expected_digest/audit`。auditは`revision/history_digest/last_request_id/event_count`。全fieldの型と未知field・重複fieldを厳格に検査し、現在のAuthorityと再照合する。request tickは合成照合値で、本物の時刻や署名付きtimestampではない。auditもMock履歴の整合性証拠であり独立監査認証ではない。

receipt検査後も既存Authority→local Snapshot→model→Registry Guard→Verifier→合成解析consumerを再評価。receiptだけを許可tokenとしてキャッシュしない。`provider_contract_fixture_verified=true`はreceipt検査だけを意味し、consumer利用許可・実認証・account存在・Tx成功を保証しない。

### 実Provider profile

前回選定済みのS3候補では、HTTPS/TLSによる接続相手の検証と、AWS IAM SigV4によるAPI要求者認証を予定する（S2）。本番用credential・署名を作成したわけではない。account owner/endpoint/region/namespace、identity bootstrap、IAMのread/write/admin分離、失効・復旧手順は実導入前の確定事項。API要求者認証と、Providerが返す履歴の最新性・台帳正当性は別問題である。

## C. Fixture実装

`examples/support/anchor_provider_fixture.rs` は既存Mock Authorityを利用し、Reader/Writer/Administrator/Unauthenticated/Impostorの模擬roleを追加。WriterはPrepare/Commit/Abortだけ、Register/RevokeはAdministratorだけ。roleはharnessが与えるenumで、本物の身元確認ではない。既存MockAdminの直接呼出しが本番の認可を強制するわけではないので、本番Adapterはこのような迂回を許してはいけない。

応答originと経過時間はresponse JSONとは別にharnessから与える。無応答、deadline超過、不明origin、不正JSON、巨大応答、revision/digest不一致、監査証拠欠落・改変、provider/namespace/request不一致、古いtick、production=trueを拒否する。Fixture deadlineは明示値で最大10秒、bodyは1MiB。これは実socketを10秒以内に停止できたという実測ではない。接続/read timeout、redirect/retry、総request数制限は実transport側の未実装条件として残す。

## D. テスト結果

実行：`PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_anchor_provider_fixture.py --output <未存在の一時JSON>`。

|対象|成功|失敗|skip/ignored|
|---|---:|---:|---:|
|新規Fixture|28|0|1|
|既存回帰|556|0|5|
|合計|584|0|6|

新規ignoredは親から明示実行するfixture_child。既存5件も内部child driverで、成功数には含めない。既存4件のLIMITATION確認も、防御成功とは数えない。初回一括実行で成功し、修正再試行なし。

新規Fixtureは正常登録/更新/失効と認可、無応答/模擬遅延、body改ざん、監査欠落、replay、別子での受渡しを検証。子プロセス3件の正常/拒否経路あり。異常終了・更新確定直前・rollback・復旧不整合は既存回帰の外部Authority 3回＋永続Counter 7回のSIGKILL試験等を再利用した。新規Fixtureに同じクラッシュ処理を重複実装していない。

全テストはLinux seccompでsocket/connect等とio_uringを拒否し、EPERM probeで確認、子へ継承。Cargoはoffline/locked。公式公開資料の閲覧はこの遮断suiteとは別で、Provider resource/API・DevNet接続ではない。

## E. Provider候補比較

|方式|巻き戻し/管理権限|難易度/運用/復旧|費用・無料検証|判定|
|---|---|---|---|
|A TPM2 NV Counter|条件付き候補、実NV未検証。Windows/TPM管理者との分離未確定|高・保留 / provision/reset/交換/認可管理 / Clear/交換時のtrust epoch更新未確定|既存TPMあり、追加開発/管理費UNKNOWN。今回のMockまで。NV実操作なし|PARTIAL / NV権限UNKNOWN。Counter単独は履歴hashや管理者認証を提供しない|
|B 別PC・別管理主体|端末backupから分離可能だがremote自身の復元は別問題。別運用者/credential非共有が条件|中 / OS更新/backup/availability / remote最新性と管理者承認が必要|利用可能設備・追加費用UNKNOWN。手元Fixtureで論理分離のみ|UNVERIFIED。実端末・運用者・保護状態は未確保|
|C 外部の信頼できるサービス（選定済みS3候補）|S1の保持中の版保護。最新状態/全履歴照合は別実装。account ownerと端末writer分離が必要|中～高 / IAM/retention/費用/quota/障害対応 / versionと保持証拠＋承認済み照合が必要|S3参照、具体額/無料資格UNKNOWN。ローカルFixtureは追加サービス費0。実AWS呼出し無料は保証しない|DOCUMENTED / LIVE UNVERIFIED。保持切れ、新版隠蔽、account削除、提供者信頼、費用|
|D 署名履歴＋独立監査先|復元可能な署名鍵と古い正しい履歴だけでは検出不可。監査運用者と更新主体の分離が条件|高 / 鍵/失効/監査保存/最新witness管理 / 別保存先の最新証拠とepoch確認が必要|設備/provider/鍵運用費UNKNOWN。署名に依存しない履歴整合性/限界テストまで無料|単独署名は不適合 / 独立監査はUNVERIFIED。有効な古い署名の再利用、witness同時復元、監査管理者の不正|

S3の保持中の保護済み版と、最新状態の選択・真正性は別条件。delete markerや新版で古い保護版が見えなくなるケースを無視しない。保持期間・費用を今回勝手に固定しない。無料枠のユーザー適用もUNKNOWN。公開公式資料で確認できない具体額・無料可否・運用者は推測しない。

## F. 独立した信頼基点

**未確保。** Registry/Checkpointだけ、またはlocal Mock Anchorまでの攻撃は、最新Authorityと親tipが保持される条件でMock検出できる。Authority・tip・管理能力まで同時に戻すとNOT PROTECTED。PC全体の実復元や提供者の不正に対する実証はUNKNOWN。TLS・署名・SHA-256だけで完全なrollback防御とはしない。

## G. ファイル

追加：`examples/support/anchor_provider_fixture.rs`、`tests/anchor_provider_fixture.rs`、`scripts/test_anchor_provider_fixture.py`、本報告書と対応JSON。変更：`examples/support/mock_external_anchor.rs` にcrate内部のMock監査receipt照会を追加。既存publicメソッドのsignature、Registry/Checkpoint/Verifier/解析ロジックは変更なし。未コミット変更と無関係なファイルを保持した。

## H–I. 未検証事項と本番チェックリスト

|条件|状態|理由|
|---|---|---|
|独立した最新状態の保持|UNMET|親tipも同じhostのMock|
|実Provider管理者と端末利用者の分離|UNKNOWN|実account/IAM未登録|
|実Provider認証|UNVERIFIED|S3候補profileはHTTPS/TLS＋AWS SigV4の設計。credential方式・bootstrap・権限policyは未確定|
|本物のrollback攻撃への耐性|UNKNOWN|実Provider/実PC復元は未実施|
|認証済み復旧手順|PARTIAL|Mockの子プロセス試験のみ|
|bounded実transport|UNIMPLEMENTED|deadline/originは模擬入力。実HTTP実装なし|
|独立監査と保持|UNVERIFIED|receipt/履歴の整合性試験のみ|
|本番consumerへの強制ゲート|UNVERIFIED|合成consumerのみ。旧Mock APIの直接呼出しを本番権限制御として使わない|
|実データ取得元認証|UNVERIFIED|DevNet真正性の検証なし|
|費用・保持期間・利用条件承認|UNKNOWN|実量と契約未確定|

上記未達のため**本番接続不可**。実Provider検証に入るには、責任者・account・endpoint・namespace、独立管理と資格発行/失効、最小権限policy、保持期間/費用上限、正確なAPI回数・操作内容を確定し、bounded transport/provider証拠形式のオフライン試験を通したうえで、別途ユーザー承認を得る。実Providerの隔離検証承認も本番consumer接続許可とは別である。

## J. 次の最小作業・3つの回答

1. **重大な欠陥は残るか**：今回Fixtureで未修正の既知の判定不具合はない。ただし、実認証と管理経路強制、実transportのdeadline/cancellation/redirect/retry/request budget、Provider固有のversion/delete marker/retention証拠処理は重大な未実装・未検証境界。Mockの成功で解消したとはいえない。Providerが整合した過去世界を返す攻撃を単一の復元可能Mockで証明することはできない。
2. **実Provider検証に進む条件**：前掲チェックリストのうち隔離検証前の設計・権限・費用・通信上限を確定し、具体的な読み書き計画の承認を得る。現時点の実Provider検証・本番接続は未承認で、今回実行しない。
3. **無料の次作業**：Provider profile parser、通信上限・異常応答、S3候補のversion/delete marker/保持証拠を合成fixtureで検証する。既存ローカル依存のみ、追加サービス費0円、概算4～8時間。実AWS API呼出しが無料になるとは保証しない。

今回の操作はローカルFixture作成・合成テスト・公式公開資料確認だけ。実TPM、DevNet、実ウォレット、本番consumer、既存サービス、外部書込、account/有料契約、commit/push、Notion書込みなし。

## 公式出典（確認日2026-11-08）

- S1: [Retention modes / How deletes work / Object versions](https://docs.aws.amazon.com/AmazonS3/latest/userguide/object-lock.html) — Complianceは保持期間中の保護版の変更・削除をroot含め抑止。版単位で、新版/delete markerを禁止しない。account削除等の限界あり。

- S2: [AWS Signature Version 4 / Why requests are signed](https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_sigv.html) — AWS request authenticationのSigV4方式。送信者認証であり、Providerが返す台帳の正当性・最新性の独立証明ではない。今回署名/credential取得/Provider API実行なし。

- S3: [Pricing overview / AWS Free Tier](https://aws.amazon.com/s3/pricing/) — storage/request/transfer等が費用要素。新規向けcredit/free planに期間/資格条件あり。恒久無料や当ユーザーの無料適用は保証しない。具体料金はリージョン・量が未定のためUNKNOWN。

旧S3認証URLはAPIトップへredirectしたため根拠として使わず、IAM公式SigV4資料を参照した。公式機能確認と実Provider実証は別扱い。


## 追加：Object Provider保存・version・障害契約の最終オフライン準備（2026-11-08）

### A. 判定：PARTIAL

今回の契約分岐についてオフラインMockは十分と判断する。汎用Mockの追加を続けず、次は隔離された実Provider検証の準備・承認へ進む。ただし、実認証・lock強制・独立性を確保したという意味ではなく、本番不可。`production_use_allowed=false`。独立した信頼基点は未確保。

### B. Provider固有契約（20項目）

S3的な操作契約をモデル化したもので、AWS response XML/実API emulatorではない。

|No.|項目|今回確定したルール|テスト|実Providerの未確認事項|
|---|---|---|---|---|
|1|オブジェクト作成|明示した条件付きcreateとrequest/response ID、合成retentionを要求|`normal_create_readback_consumer`|実API/設定はUNKNOWN|
|2|version ID|opaque IDを保存・指定読取し、辞書順や数値を最新性根拠にしない|`forged_version_id_rejected`|実Provider ID/一覧の解釈は未検証|
|3|条件付き更新|最新IDに対する期待値が一致した場合だけ新しい版を追加|`stale_precondition_rejected`|実CASの強制・競合はUNKNOWN|
|4|overwrite防止|既存versionのbodyを変更せず新version追加のみ|`missing_precondition_cannot_overwrite`|実bucket policy/versioning未確認|
|5|delete marker|current marker又は保持したinventory/audit witnessと不一致なら拒否|`marker_insertion_rejected`|実marker一覧・完全性はUNKNOWN|
|6|version削除|権限と保持期限を検査。削除で現版が変われば既知witnessと不一致|`retention_expiry_delete_latest_detected`|実削除権限・audit保持UNKNOWN|
|7|retention/lock|FixtureのCOMPLIANCE相当は期限前の管理者削除も拒否。読取時も期限切れ拒否|`retention_blocks_admin_delete; expired_retention_even_with_matching_witness_denied`|実強制力はUNKNOWN。固定tickは本番期間でない|
|8|読み戻し|Snapshot bytesのSHA-256とAuthority期待digestを再照合|`body_tamper_rejected`|実version指定GET未実装|
|9|書込後整合性|最新version/digest/一覧/監査witness一致が必要。書込成功応答だけでconsumerを許可しない|`conditional_version_update_and_recovery`|multipart/実可用性は未検証|
|10|監査|write/delete ledgerにrequest ID・response ID・tick・action・versionを保存。読取Envelopeにrequest/response IDとtick|`audit_evidence_removal_denied; empty_response_id_denied`|in-memory ledgerのみ。独立永続監査・UTC時刻はUNKNOWN|
|11|認証失敗|401相当/不明originでconsumer拒否|`http_401_denied; unknown_origin_denied`|実TLS/identity認証はUNVERIFIED|
|12|権限不足|403相当/削除権限なしは拒否|`http_403_denied; delete_requires_permission`|実IAMの強制はUNKNOWN|
|13|timeout|全体10秒/接続3秒/read3秒のFixture上限を超えれば拒否|`timeout_denied; connection_deadline_denied; read_deadline_denied; overall_deadline_denied`|経過時間はharness入力。実socket停止を保証しない|
|14|rate limit|429相当で停止し自動retryしない|`http_429_denied`|実quota/Retry-Afterは未検証|
|15|切断/DNS|reset/DNS相当を失敗として拒否|`reset_denied; dns_denied`|実DNS/socket操作なし|
|16|retry/redirect|この準備契約では全操作retry0、redirect禁止、合成request総数1〜4。write結果不明時は別承認の照会計画へ|`retry_denied; redirect_denied; request_budget_exceeded_denied`|実I/Oループの強制は未実装。次の単発読取は総数1に限定|
|17|partial success|書込結果不明は停止。成功/失敗を推測せずcandidate/version/request IDを別途照合|`partial_success_does_not_admit_or_retry`|実応答喪失後の照会手順は実装前に承認|
|18|duplicate|同requestの二重writeを拒否。複数応答も拒否|`duplicate_write_not_retried; duplicate_response_denied`|ネットワークでのexactly-onceは保証しない|
|19|stale response|既知の最新version/digest/witnessとfresh request/tickを照合|`correct_digest_old_version_rejected; stale_timestamp_denied; old_provider_response_with_retained_new_witness_denied`|全Provider/witness同時巻き戻しはNOT PROTECTED|
|20|Provider障害|404/409/5xx/空/不正応答はconsumer false。cached permitへfallbackしない|`http_404_denied; http_409_denied; http_500_denied; malformed_response_denied`|実サービスSLA/復旧はUNKNOWN|

### C. version・delete marker・retentionの評価

- version IDは不透明として比較し、digestが正しくても旧versionを拒否。新versionでdigest不一致、ID偽装、現版変更も拒否。条件付き作成/更新は指定した現版が一致する場合だけ、新しい版を追加する。版のbodyをその場でoverwriteしない。
- marker挿入で拒否。markerを削除して見かけ上元の版へ戻っても、別途保持するinventory/audit witnessと履歴が異なれば拒否。ただし**実S3の一覧だけで過去のmarker挿入・削除を必ず検出できるわけではない**。別管理の監査証拠が実際にあるかはUNKNOWN。
- FixtureのCompliance相当は管理者でも期限前のversion削除を拒否。期限後は削除可能とし、現版の欠落/古い版への移行は読取gateで拒否。これはコード化した規則の試験で、実サービスの強制力の証明ではない。
- 保存済みSnapshotのbytesを再hashし、保持したversion/digest、現在Authority期待digest、全inventory/audit witnessと照合してから既存Provider Fixture→Guard→Verifier→合成consumerへ渡す。
- Providerだけ旧応答を返す場合は最新witness保持下で拒否。Provider状態とwitnessも同時に戻すと通るNOT PROTECTEDケースを新規に確認。Registry/Checkpoint/local Anchor/Authority全体復元の限界も既存回帰で維持。

### D. 通信失敗・fail-closed

timeout、reset、DNS、401/403/404/409/429/500/503相当、partial success、空/不正/重複応答、古いtimestamp、request ID不一致をすべて拒否した。retry0・redirect禁止・合成request数1〜4を検査。writeが二重になり得る曖昧な結果では再送せず、独立証拠による照会計画に戻す。単なる409/duplicateを成功扱いしない。

time/status/request数/originはharness入力であり、実socketのdeadline/cancellation・TLS・retry抑止を実証したものではない。Auditはin-memoryのversion操作ledgerと応答Envelopeで、独立した永続監査サービスは未実装。これらのUNKNOWNをMockの追加で実証済みに変えない。

### E. 最終テスト

実行：`PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_object_provider_fixture.py --output <未存在の一時JSON>`。

|対象|成功|失敗|skip/ignored|
|---|---:|---:|---:|
|新規Object Provider Fixture|45|0|0|
|既存回帰|584|0|6|
|合計|629|0|6|

初回実行で全件成功、修正・再試行なし。既存ignoredは内部child driverで成功数に加算しない。新規1件＋既存4件のLIMITATION assertionは、防御成功ではなく検出不能の確認。今回も既存クラッシュ/子プロセス回帰を含む。新規object model自体はメモリ上であり、実オブジェクトストレージ永続性は検証していない。

Linux seccompのsocket/connect/bind/listen/accept等とio_uring拒否、EPERM probeを確認して子へ継承。Cargoはoffline/locked。外部通信0、Provider接続0、TPM操作0、DevNet通信0。前回公式資料を再利用し、新しい公開資料アクセスも行っていない。

### F–G. Provider候補と無料検証条件

|候補|無料/Account/認証|履歴削除・retention・admin|API/保存費用・長期負担|検証価値|
|---|---|---|---|
|A S3互換＋Versioning＋Object Lock（第一候補はAmazon S3）|offline: YES; local fixtures only。live: UNKNOWN; user eligibility unconfirmed。account: YES for hosted AWS; existing account availability UNKNOWN。認証: Scoped authenticated identity needed; no credentials inspected|AWS saved S1: Compliance retained version protected even from account root; new versions/delete markers and account deletion/expiry remain separate risks. Other S3-compatible vendors UNKNOWN.。AWS documented, actual bucket UNKNOWN; other vendors UNKNOWN。admin: AWS protected version before expiry generally denied per S1, account-deletion exception; actual proof not obtained|API: UNKNOWN for selected region/usage/account。保存: UNKNOWN for amount/period/account。運用: IAM/retention/quota/cost/audit/expiry migration|Highest practical next validation value under approved isolated configuration|
|B 別PC・別管理主体|offline: YES。live: Conditional on existing separately administered hardware; availability UNKNOWN。account: No cloud account inherent; host access account needed。認証: Separate remote identity/host verification needed|Remote owner/admin; precise policy UNKNOWN。UNKNOWN without protected storage/independent witness。admin: Possible for ordinary filesystem|API: No inherent cloud API fee; setup UNKNOWN。保存: Existing device/power/backup cost UNKNOWN。運用: OS/security/uptime/backups/operator|Useful only if an independent operator is actually available|
|C 署名履歴＋別監査保存先|offline: YES for metadata/history cases, no real signing done。live: UNKNOWN。account: Depends on audit destination。認証: Signing identity plus separately managed audit access; not created|Audit operator/provider policy UNKNOWN。UNKNOWN unless destination offers immutable latest-state evidence。admin: UNKNOWN; signatures alone do not prevent deletion/replay|API: UNKNOWN。保存: UNKNOWN。運用: Key/epoch/revocation/audit/latest witness|Supplement, not standalone rollback defense|
|D TPM NV Counter|offline: YES。live: NV permission UNKNOWN; native operations prohibited。account: No inherent cloud account。認証: TPM hierarchy/index policy needed; not acquired|External history requires separate protection。Not a versioned object storage substitute。admin: Clear/replacement/reader compromise limits; actual untested|API: No inherent cloud API fee。保存: Existing TPM present; implementation/admin costs UNKNOWN。運用: Provisioning/auth/lifecycle/clear/recovery|Keep native development on hold|

保存済み公式出典S1/S2/S3（前節、2026-11-08確認）を再利用。Amazon S3の機能を他のS3互換サービスへ一般化しない。個別vendorの無料枠、料金、実account資格・残credit・期間はUNKNOWN。確実に無料と言える次作業はローカルFixture/実行前dry-runまで。外部APIが無料とは保証しない。

### H. 実Providerへ進むチェックリスト

|条件|状態|必要な確認|
|---|---|---|
|Provider候補|DESIGN_SELECTED|Amazon S3。任意のS3互換を同保証と扱わない|
|無料枠|UNKNOWN|実account資格・残credit・期限・課金を未確認|
|account作成要否|UNKNOWN|既存の利用可能accountを確認していない。新規作成禁止|
|credential保存方法|UNSET|管理用は端末backup外、read/write短命資格を分離。秘密値をログ/fixtureに入れない|
|最小権限IAM|UNSET|次の単発読取だけに必要な権限。writer/admin/delete権限を与えない|
|versioning条件|UNVERIFIED|専用領域で有効と確認する。自動有効化しない|
|retention/lock|UNVERIFIED|実設定・版単位の保持条件・不可逆期間と費用を別承認|
|delete権限分離|UNVERIFIED|読み取り検証identityへdelete/version-delete/config変更を与えない|
|read/write分離|UNVERIFIED|初回はreadだけ。後続writeには別承認|
|監査ログ|PARTIAL|ローカル合成証拠のみ。実request/response ID・UTC・retention証拠を取得する計画が必要|
|単発実通信|PLANNED_NOT_EXECUTABLE|GetObjectLockConfiguration 1回の読取を候補。具体bucket/region/account/credential・bounded clientは未確定|
|rollback実証|UNVERIFIED|初回1読取では証明不可。versionを用いる隔離write/read/delete試験は別承認|
|停止条件|CONTRACT_DEFINED|timeout/HTTP失敗/証拠欠落/redirect/認証不明で停止、retryなし|
|本番完全分離|UNVERIFIED|専用bucket/prefix又は別accountと合成metadataだけ。実資源は未作成|

#### 次フェーズの単発読取案（今回は未実行）

Amazon S3の`GetObjectLockConfiguration`を、承認済みの専用bucket/regionに**最大1 HTTP request**。全体10秒、接続3秒、read3秒、retry0、redirect禁止、body1MiB。成功/失敗/timeoutを問わず終了し、追加requestを送らない。既存の本番credentialを自動探索せず、明示承認されたread-only test identityだけを利用する。これはlock configurationを読む試験で、実version保持・削除耐性・rollback防御の証明ではない。

具体account/bucket/endpoint/credential方式、bounded client、費用適用、ユーザーの1回承認が未確定なので**現時点で実行可能とは判定しない**。versioning/retention有効化、account作成、write/read-back/delete試験は別操作・別承認。本番領域や本番consumerへ接続しない。

### I. 未検証事項

実Provider認証、実通信上限、version一覧の完全性/ページング/最新性、独立audit、retention強制、提供者管理者による攻撃、保持期限後の復旧、電源断、PC全体の実復元、継続費用・長期運用はUNKNOWN。pin/witnessまで復元できる場合はNOT PROTECTED。fixture timestampは合成tickで、本物のUTC/独立時計ではない。全inventoryのbodyと監査履歴を単一JSONで受け取れるというモデルは、実Providerの複数API証拠へ対応付ける必要がある。

### J. 次の作業・最終判断

1. **オフラインMock開発はここで十分か：今回の契約分岐の検証としては十分。** 追加の汎用Mock開発はここで区切る。実際のIAM・WORM・独立した最新状態の保証はMockだけでは確定できない。
2. **次は実Provider検証へ進むべきか：隔離検証の準備・承認へ進むべき。** ただし今すぐ接続する条件は未達。まず具体profileと単発読取client/preflightを通信なしで準備し、対象資源・権限・費用・1回通信の承認を得る。
3. **第一候補：Amazon S3 Object Lock Compliance＋Versioning。** 前回確認済み公式仕様に保持中の版保護とAPI認証方式の根拠があり、今回のversion契約に対応付けやすいため。無料だから選んだわけではない。実account無料枠が使えなければ無料試験と呼ばず、費用承認前に停止する。

次の最小作業はProvider固有の単発read clientと正確なpreflight/dry-run計画（接続なし）。概算3～6時間、追加サービス費0円。実API費用はUNKNOWN。必要な依存がローカルになければ自動取得せず、その時点で未実施として示す。

### ファイル・保全

新規：`examples/support/object_provider_fixture.rs`、`tests/object_provider_fixture.rs`、`scripts/test_object_provider_fixture.py`。既存実装は変更せず、前回Provider契約Markdown/JSONだけ追記。既存Registry/Authority/Guard/Verifier/consumer処理を再利用した。未コミット変更と本番データを保持し、service/設定/credential/GitHub/Notionには触れていない。


## 追加：Provider Client preflight/dev-run（2026-11-08）

### A. 総合判定：PARTIAL

オフライン専用Client interface・preflight・dev-runを実装した。**live backendは存在しない。** 全結果でexecuted=false、network_requests=0、consumer_invoked=false、ready_for_live=false、production_use_allowed=false。本番接続・独立信頼基点は未確保。前節の「最終Mock検証完了」は契約分岐の範囲であり、実通信可能という意味ではない。

### B–C. interfaceと利用方法

`scripts/anchor_provider_client_dev.py` のDevRunClientがpreflight / register_anchor / read_latest_anchor / append_anchor / verify_version_revision / verify_expected_digest / revoke / audit_metadata / health_checkを提供。classify_errorはtimeout/DNS/reset/partial success/HTTP error分類を担当する。

preflightはcredential状態・権限・S3設定のsynthetic assertionを検査。read/verify/audit/healthはversion一覧XML、header、payload hash、revision、request ID、UTC鮮度、auditを検査し、合成監査metadataだけを返す。register/append/revokeは条件付きcreate/失効追記の**意図検証のみ**で、管理状態やProviderに書き込まない。既存の登録・失効・永続復旧ロジックはAuthority回帰テストで再利用し、Clientへ重複実装しない。

呼出し例（実通信なし）：

```sh
PYTHONDONTWRITEBYTECODE=1 python3 scripts/anchor_provider_client_dev.py \
  --fixture tests/fixtures/provider_client/s3-dev-read.json \
  --dev-run --operation preflight
```

`--dev-run`必須、operationは固定allowlist。任意コマンド実行・ネットワークbackend・環境からの設定自動補完なし。input最大1MiB、XMLはnode1024/depth16まで、DTD/entity/未知namespaceを拒否。responseのtotal/connect/read上限、retry/redirect拒否もsynthetic metadataの検査であり実socketの制限ではない。

### D. 認証情報の契約

- 値は取得・表示・保存しない。環境変数名として将来参照し得る`AWS_ACCESS_KEY_ID`、`AWS_SECRET_ACCESS_KEY`、`AWS_SESSION_TOKEN`、`AWS_REGION`、`AWS_ROLE_ARN`を定義しただけ。region/roleは設定・identity識別情報であり秘密鍵ではない。実際の環境値・credential file/profileを探索しない。
- Fixtureはstate(active/missing/invalid/expired/revoked)、kind(read_only/write)というmetadataだけ。missing/invalid/expired/revoked、administrator/unknown kind、read_onlyなのにPutObjectを主張する不整合を拒否。
- 実環境のcredential有無は未照会。fixture missing状態なら安全にblockedとなる。fixture activeでも本当の資格があるとは判断せず、liveは常に無効。
- credential値fieldは拒否し、errorは定数codeのみ。コードやfixtureに認証secretを埋め込まない。禁止field試験の非認証canaryは出力されないことを確認。

### E. 最小権限profile（設計、実IAM未検証）

|操作|必要なaction|制約|
|---|---|---|
|preflight|s3:GetBucketVersioning; s3:GetBucketObjectLockConfiguration|Fixture設定の検査のみ。実Config readは未実装|
|read latest / verify / audit / health|s3:ListBucketVersions; s3:GetObjectVersion; s3:GetObjectRetention + config read|versionを列挙してID指定で読む設計。s3:GetObjectによる無指定GETは今回profileでは不要|
|register / append|上記read + s3:PutObject|write identityとbootstrap承認、If-None-Match:*条件付きcreateを必須とする意図だけ生成|
|revoke|上記write + logical anchor revocation authority|削除APIではなく失効記録の追記意図。bucket管理権限とは別|
|禁止|s3:DeleteObject; s3:DeleteObjectVersion; s3:PutObjectRetention; s3:PutBucketPolicy; s3:PutBucketVersioning; s3:PutBucketObjectLockConfiguration; s3:BypassGovernanceRetention; s3:PutObjectLegalHold; wildcard/iam:*|retention延長/Legal Hold設定もclientへ付与しない。設定は別管理主体が事前承認で実施|

管理者権限を前提にしない。Clientへbucket/IAM設定変更権限を付けて不足を埋めない。Object Lock/Versioning/retention policyが事前に整っていない場合は拒否する。retention短縮可能・不明、delete/wildcard/管理actionは拒否。保持延長やLegal Hold管理もこの最小profile外。実効IAMやbucket policy条件の評価機能は持たず、Fixture権限listで実権限を証明しない。

### F. S3候補の適合性

保存済み公式出典S1/S2/S3（前節のURL・2026-11-08確認）を再利用し、今回AWSへの通信・公式サイト閲覧は行わない。Versioning Enabled、Object Lock Enabled、COMPLIANCE、明示承認したretention期間を必須にした。legal hold ON/OFFを読んでもComplianceの代用にはしない。retention前の保護、版単位のlock、新版/delete marker、Legal Holdの別管理、bucket policy/IAMの強制は実Provider側の確認条件として残す。

S3形状FixtureはVersioningConfiguration、ObjectLockConfiguration、LegalHold、ListVersionsResultとx-amz-* headerを使用する。**実AWS responseの完全schemaではない**。追加の正規fieldや実request IDに対応するライブparserは未実装で、Fixture識別子しか許さない。実API互換性を実証済みと扱わない。latest versionの一意性、truncation、marker、pin、digest、revision、retention、auditを確認しても、Providerの真正性や状態の正当性は別問題。

### G. 最終テスト

実行：`PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_anchor_provider_client_dev.py --output <未存在の一時JSON>`。

|対象|成功|失敗|ignored/skip|
|---|---:|---:|---:|
|新規Client|58|0|0|
|既存回帰|629|0|6|
|合計|687|0|6|

初回55件＋既存629件成功。audit metadata返却、条件付きwrite意図、read_only/action不整合の3件を追加後、全件を1回再検証して58＋629成功。テスト失敗なし。最終件数のみ計上する。HTTP403/404/409/429/500/503のsubTestは1 test methodとして数え、個別ケース分を上乗せしない。既存ignoredは内部子driverで成功扱いにしない。既存LIMITATION assertionも防御成功ではない。

CLI dev-run正常、missing credentialのexit2、fixture不変、env自動取得なし、禁止field非出力、各interface、危険権限/設定/古い応答/監査欠落/通信失敗の拒否を確認。Linux seccompでnetwork socket/connect等・io_uringを拒否してEPERM probeを検証し、全子へ継承。Cargo offline/locked、Python標準ライブラリのみ。

### H. ファイル・保全

新規：`scripts/anchor_provider_client_dev.py`、`scripts/test_anchor_provider_client_dev.py`、`tests/fixtures/provider_client/s3-dev-read.json`。既存実装は変更せず、本報告Markdown/JSONへ追記した。未コミット変更を保持。本番データ・サービス・設定・credential・GitHub・Notionへ操作なし。

### I–J. 未検証事項と実Provider検証条件

- 本物の認証・資格失効・IAM実効権限、独立管理主体、具体account/region/bucket/endpoint、無料枠/料金を未確認。
- 実通信backend・署名・credential供給・実socket deadline/retry/redirect/総request上限の強制は未実装。synthetic responseを本番応答として扱えない。
- register/append/revokeの状態効果は未実装。Client内の重複ID検査はメモリ上だけで、プロセス再起動後のexactly-onceや実Provider確定を保証しない。将来のwriteには既存Authorityの永続管理・復旧契約との接続が必要。
- 新旧revisionとrequest/timestampのreplay検査はFixture clock/期待値の範囲。全期待値/Authorityを巻き戻す攻撃はNOT PROTECTED。本番consumerとは接続していない。

実Providerへ進むには、専用領域・read-only identity・保持と費用条件、bounded one-shot reader、credentialの明示供給/失効、正確な1 request計画を確定してレビューし、実行前の別承認を得る。profile検査に通ってもこの承認を代替しない。

### K. 許可を求める最小操作（今回未実装・未実行）

具体的な専用bucketの**GetObjectLockConfiguration 1回だけ**。対応するread権限のみ、total10秒/connect3秒/read3秒/body1MiB/retry0/redirect禁止。成功・失敗・timeoutにかかわらず終了。bucket作成、Versioning/Lock変更、PUT/DELETE、IAM変更、追加requestは許可対象に含めない。この1 readで確認できるのは選択したlock設定とAPI accessだけで、実保持・rollback防御・本番接続は証明できない。

### L. 費用・最後の3回答

- **実Providerへ1回接続する準備は完了したか：いいえ。** dev-run準備は完了したが、ライブbackendと具体identity/対象/費用/承認が未確定。
- **重大なMock欠陥はあるか：今回検証対象のFixture判定に未修正の既知失敗はない。** ただし実認証・実API形式・強制された通信制限・write確定/復旧の接続は重大な未実装境界であり、Mock成功で解消したとしない。
- **最小限何を許可すべきか：前掲のread-only GetObjectLockConfigurationを1 requestだけ。** ただし今回それを実行するbackendも承認もなく、通信しない。

次の最小作業は、実行しない単発読取backendとcredential供給/preflight契約の実装・対象/費用/承認計画の具体化。汎用Mock業務機能は増やさない。概算3～6時間、オフライン追加サービス費0円。実API・storage費はaccount/region/量/無料資格未確定のためUNKNOWN。無料と保証できる範囲はローカル検証まで。

実TPM、AWS login/API、DevNet、bucket作成、IAM/lock変更、本番consumer、既存service、credential取得、commit/push、Notion書込みなし。`production_use_allowed=false`を維持。
