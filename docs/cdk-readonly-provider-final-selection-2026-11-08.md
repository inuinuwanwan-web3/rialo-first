# 実Provider最終選定・read-only接続条件（2026-11-08）

記録時刻UTC：2026-11-08T09:44:50.153678+00:00。公式公開資料のみ閲覧。実Provider API/ログインは0。

## A. 総合判定：PARTIAL／選定完了

**第一候補：Backblaze B2（Object Lock Compliance＋version履歴）。第二候補：AWS S3。** 以前のAWS第一候補を、今回の最新公式比較に基づき更新する。既存報告書は履歴として保持し、コードや設定は変更しない。独立した実信頼基点は未確保、本番不可、production_use_allowed=false。

## B. Provider比較

|Provider|Lock/Versioning/保持・削除|read-only/認証|無料枠・費用・card|制約|
|---|---|---|---|---|
|Backblaze B2|Governance/Compliance＋独立Legal Hold。期限前Compliance除去不可（B1）。version保持、GetBucketVersioning/GetObject/ListObjectVersions等掲載（B5/B10）。同名uploadは新version。旧保護版は期限内削除不可。新version/隠蔽/期限後削除は別問題|一般提供app keyをbucket限定、必要capabilitiesだけ。master/STSを前提にしない。標準app key ID/key、prefix/expiry、管理権限を別運用。実保存先未決定|10GB storage、A/B/C API free、egress3x平均storage。account合算。最低: 少量で10GB内なら保存費0。最低file/保存期間料金なし。請求処理最小額はUNKNOWN。保存: 6.95USD/TB/30days。egress: 3x月平均保存量まで無料、超過0.01USD/GB。card: signup不要と公式表示。実適格性未実証|retention最大3000日、account停止/提供者悪意は防御外。GetObjectLockConfigurationはBucket Access Logs対象外。write条件付き機能は導入前確認|
|AWS S3|Object Lock Governance/Compliance/Legal Hold。Object LockにVersioning必須、S3 API対応。新版/markerは作成可能。Compliance版保護はrootにも期間内適用、account削除例外|IAMでbucket/object ARN限定、GET/version/list/retentionだけ。初回はconfig readだけ。専用read role等、短命資格と管理者分離。今回は未取得|新規credit/Free期間条件あり。既存account適用UNKNOWN、恒久無料ではない。最低: usage従量。region/plan未指定の正確な最低請求UNKNOWN。保存: 地域/storage classごとの公式価格。今回は数値未確定。egress: 地域/転送先/free allowance条件。今回具体額UNKNOWN。card: 公式最新FAQでは新規の多くは不要、追加本人確認で支払方法を要求する場合あり|期限/credit失効後の課金、root account削除、提供者信頼、IAM保守|
|Cloudflare R2|Bucket Lockあり、管理者がrule削除可。S3 Compliance同等ではない。GetBucketVersioning未対応、今回必須version契約不適合。lock rule適用中は抑止。rule削除後の変更を防げない|Object Read only token、対象bucket限定。R2 token由来のAccess Key ID/Secret。実値なし|standard10GBmonth/A1million/B10million/月、egress無料。最低: free範囲では0、課金単位丸めあり。保存: 0.015USD/GBmonth standard。egress: 直接egress無料。別機能料金は別。card: UNKNOWN（subscription checkout必要は確認）|独自Bucket LockをS3 Object Lockと誤認不可。今回非採用|
|Wasabi|S3 Object Lockと独自bucket Complianceが別機能。Legal Hold設定導線あり。S3 Object LockにVersioning必須。Object Lock期間中の保護。個別API/admin/account削除の完全条件はUNKNOWN|IAM相当read-only設計が必要。細かいpolicy未確認。Access keyを別管理する設計。実値なし|trial30日/最大1TB、card不要。恒久無料なし。最低: Pay-Go minimum1TB（Terms）、地域条件あり。保存: 7.99USD/TBmonthから。minimum適用なら約95.88USD/yearから、税/region差等除外。egress: 広告上API/egress無料、適正利用制約の具体条件UNKNOWN。card: trial不要、paidは支払方法必要|小容量用途では最低量費用が不利。trial終了/保持期間中の契約義務要確認|

## C–E. 選定理由

B2とAWSのComplianceはどちらも保持中の保護版を守る公式仕様がある。ただし実機強度の優劣を実証したわけではない。B2は必要なversion/retentionのread APIとbucket限定app keyを用意でき、first10GB storage・主要API無料、card不要signupのため、この極小用途で費用と導入負担のバランスが良い。AWSはAPI適合性・IAMの柔軟性で第二候補。AWSも新しい公式FAQでは多くの新規顧客にcard不要とされるが、個別確認や無料期限がある。

R2のBucket Lockを「Object Lockなし」とは言わない。ただし管理者がruleを削除でき、GetBucketVersioningが未対応なので今回のversion/Compliance契約に適合しない。Wasabiの独自bucket ComplianceとS3 Object Lockは別機能で、少量用途では最低契約量が不利。

B2への選定は**read-only実検証の対象確定**であり、実運用writeや完全rollback防御の承認ではない。If-None-Matchのwrite強制詳細は今回公式確認できずUNKNOWN。将来のwrite導入は確認又は明示的な設計見直しまで止め、既存安全条件を緩めない。

### セキュリティ比較

PARTIALは公式条件に基づく設計評価で、実Provider攻撃の実証ではない。今回VERIFIEDとなる物理的防御はない。列順はB2/AWS/R2/Wasabi。

|攻撃|B2|AWS|R2|Wasabi|条件・限界|
|---|---|---|---|---|---|
|A: WSL全体の復元|PARTIAL|PARTIAL|PARTIAL|PARTIAL|remote最新状態・正しいlive readerが維持される条件。実復元未検証|
|B: Windows保存領域復元|PARTIAL|PARTIAL|PARTIAL|PARTIAL|同上。TLS/独立管理の検証前|
|C: Registry/Checkpoint/local Anchor同時復元|PARTIAL|PARTIAL|PARTIAL|PARTIAL|remoteの最新version/履歴と照合するreaderが必要。クラウドだけで自動検出しない|
|D: local credential復元|PARTIAL|PARTIAL|PARTIAL|PARTIAL|提供者側の失効/expiryが維持されれば古いkeyを拒否する設計。実失効試験未実施|
|E: Provider credential漏えい|PARTIAL|PARTIAL|PARTIAL|PARTIAL|最小read keyなら書込不可。write/admin漏えいは新規不正追記・停止・費用増等。lockだけでは不十分|
|F: Provider account管理者改ざん|PARTIAL|PARTIAL|NOT PROTECTED|PARTIAL|B2/AWS/Wasabiは保持版の範囲で条件付き。R2はlock rule削除可。account削除/提供者自身の不正やlatest選択は別|
|G: Provider障害/停止|NOT PROTECTED|NOT PROTECTED|NOT PROTECTED|NOT PROTECTED|可用性を守る保証なし。設計はfail-closed停止で安全側へ。実停止耐性未検証|
|H: 旧Anchor response再利用|PARTIAL|PARTIAL|PARTIAL|PARTIAL|新しいrequest、version/digest/履歴、独立witnessを照合。整合した古いProvider世界は単独で証明不能|

同一credentialを復元してもProviderで失効済みなら復活しない設計が必要だが、実失効試験は未実施。write key漏えいでは保護版削除を抑止できても不正な新版/隠蔽/費用/拒否を防げない。Provider account管理者の制限と、Provider運営者自身の悪意への耐性を混同しない。サービス停止に対しては可用性NOT PROTECTED、consumerをfail-closedに停止する方針。古い署名・ETag・HTTP200だけで最新性を証明しない。

## F. 第一候補B2の費用概算

指定の1KB以下を保守的に1024bytesとし、毎時1回、365日保持、毎日24回の小さなlatest-object readで計算。

|項目|計算結果|
|---|---:|
|年間更新／read|各8,760回|
|平均月間PUT／GET|各730回|
|1年後のAnchor payload量|8,970,240bytes ≈ 8.97MB（8.55MiB）|
|平均月間Anchor読出し量|747,520bytes ≈ 0.748MB|
|storage見積|月0USD・年0USD（account全体first10GB内）|
|主要API見積|月0USD・年0USD（A/B/C、Class Dは使わない）|
|最小Anchor egress見積|月0USD・年0USD（3x平均storage内）|

first month平均storageは約0.374MB、無料egress上限3倍は約1.121MBで、0.748MB/monthの小さなreadを上回る。追加版が増える後続月はこの最小read量に対してさらに余裕がある。無料枠はaccount合算、他用途の消費・条件変更・実account資格は未確認。

この0USDは指定された**最小payload/PUT/GET構成**の見積で、独立監査先、ツールhost、詳細inventory scanのmetadata egress、運用工数、税/FXを含まない。毎時全version一覧を読み直すとread転送量が大きくなり得るため、実装時に別途実測・見積する。無料枠を超えれば現行main pricingは6.95USD/TB/30days、超過egress0.01USD/GB。transaction-pricingのstorage紹介には旧0.005USD/GBが残るが、計算に使わない。

## G. 実Provider接続前の条件

|項目|状態|必要な準備|
|---|---|---|
|Provider決定|DONE|Backblaze B2、第二AWS S3。以前のAWS第一候補を今回の公式比較で更新|
|account|NOT CREATED/UNKNOWN|B2 signupはcard不要。既存account/資格未照会。作成は別承認|
|bucket|UNSET|private専用bucket、地域固定、本番dataを入れない。作成別承認|
|versioning|DOCUMENTED/UNVERIFIED|B2 GetBucketVersioningのEnabled例。実状態は別の承認済みreadで確認|
|Object Lock|UNSET|EnabledだけでなくCompliance default retention設定。不可逆/長期費用を承認後に設定|
|retention|UNSET|要求のrolling1年を基準に、正確なDays/Yearsとbackup復元horizonを決める。無断で実設定しない|
|初回read key|UNSET|対象bucket限定standard key、readBucketRetentionsだけを候補。S3 master key不可。作成は別管理者/別承認|
|full reader key|UNSET|必要に応じlistFiles/readFiles/readFileRetentions/readFileLegalHolds/readBucketRetentions等をbucket/prefix限定。初回には不要な権限を付けない|
|writer key|UNSET|writeFiles等の必要範囲のみ、deleteFiles/bypassGovernance/writeKeys/retention変更等を除外。NativeのwriteFilesはhide操作も含むため版隠蔽はreaderで検出|
|credential保管|UNSET|read keyの明示供給、管理/master/key発行権限をWSL/Windows backupから分離。git/fixture/log/argvへsecretを出さない|
|test object|NOT CREATED|初回config readにはobject不要。後続read-back用の<=1KB合成Anchorは別承認で作成|
|audit|PARTIAL|B2 Bucket Access LogsはObjectLock config GETを記録しない。client request/response ID/UTC/HTTP/statusの証拠保存計画が必要|
|single read enforcement|NOT READY|固定endpoint、HTTP総数1、total10s/connect3/read3/body1MiB/retry0/redirect禁止を満たすrunnerが必要|
|cost/free eligibility|CONDITIONAL|本構成は公式無料条件に収まるが実account残枠・region/terms未確認|
|approval|REQUIRED LATER|account/bucket/key/lock/retention作成は各別承認。初回はconfig GET1回だけの具体承認|
|production|BLOCKED|production_use_allowed=falseを維持。今回の選定はconsumer接続許可でない|

read-only keyのGUI簡易設定だけでretention read権限があると仮定しない。公式capability表に基づくbucket限定standard app keyを別管理者が用意する。初回はreadBucketRetentionsだけを候補とし、listAllBucketNames、writeKeys、deleteFiles、bypassGovernance、retention設定権限等を与えない。一般提供B2 app keyと限定enterprise IAM/STSを混同しない。

## H. 既存Clientとの互換性

|項目|AWS S3|B2|R2|Wasabi|
|---|---|---|---|---|
|endpoint|bucket.s3.<region>.amazonaws.com 等、対象未確定|https://s3.<region>.backblazeb2.com（HTTPS）|https://<account>.r2.cloudflarestorage.com|region endpoint、具体未確定|
|region|実bucket region|B2 account/bucketのregionを明示|auto|実region UNKNOWN|
|bucket|専用private bucket|専用allPrivate bucket|R2 bucket|専用bucket|
|Versioning|対応|GetBucketVersioning対応|未対応（公式table）|Object Lock前提として必要|
|Object Lock/retention|対応|GetObjectLockConfiguration/Retention対応|独自Bucket Lock。S3契約不可|対応、詳細API未確認|
|ETag/checksum|属性API対応。ETag!=app SHA256として扱う|正確なETag/checksum意味はUNKNOWN。app SHA256を維持|checksum機能あり。app SHA256を維持|UNKNOWN、app SHA256を維持|
|version ID|対応|version読取/list API対応|必要なversion契約不適合|versioningあり、詳細wire未確認|
|GetObject|対応|対応|対応|一般S3互換、詳細未確認|
|GetObjectAttributes|対応（A4）|UNKNOWN：公開対応一覧に記載なし|UNKNOWN|UNKNOWN|
|GetObjectRetention|対応|対応（B5/B6）|UNKNOWN/今回契約不適合|UNKNOWN|
|GetObjectLegalHold|対応|対応（B5/B6）|UNKNOWN/今回契約不適合|設定機能あり、read API詳細UNKNOWN|
|ListObjectVersions|対応|対応（B5）|今回必要version機能不適合|UNKNOWN|
|HeadObject|対応|対応（B5）|対応|一般S3互換、詳細未確認|
|credential scope|IAM action/resource/条件|app key capabilities＋bucket/prefix/期限。AWS IAM文字列はそのまま使えない|bucket限定token|細粒度条件UNKNOWN|

既存 `scripts/anchor_provider_client_dev.py:70` はsynthetic dev-runだけで、network/signer/backendなし。AWS IAM action文字列、fixture-onlyのID、固定的なXML subsetのままB2へ接続できるとはいえない。B2 capability/endpoint/region/profileと本物のresponse parserを後続の単発readerへ対応付ける。GetObjectAttributesはB2対応一覧で確認できずUNKNOWNだが、初回config readには不要。ETagを期待SHA-256に置き換えず、既存のapp hashを維持する。

長期容量も別条件である。既存Mockには64-version/128-event/1MiB等の上限があり、年8760オブジェクトの費用見積は現Clientが1年運用できることの証明ではない。実履歴のページング・証拠保持・圧縮/epoch移行は安全上限を緩めず別途設計する。

コード変更なしのため687件を再実行していない。前回687成功・0失敗・ignored6を結果JSONで照合した。今回新規test0、再実行0、依存追加なし。local確認ではaws実行ファイルは未導入、timeoutは/usr/bin/timeout。credential/configは一切読んでいない。

## I. 未検証事項

実account/bucket/region、credential供給と実効権限、lock/retention実設定、条件付きwriteの対応、提供者のdisaster recoveryとaccount閉鎖時の保証、監査の独立保持、HTTP総数/body上限を強制するlive runnerは未確定。B2のGetObjectLockConfigurationはBucket Access Logsに含まれないのでclient証拠を別保存する必要がある。小さな単発readでretention実効性や独立Anchorの安全性全体を証明することはできない。

## J. 次回の最小read-only検証

操作はB2 S3 APIの**GetObjectLockConfiguration 1 GETのみ**。HTTPS固定region/bucket、readBucketRetentionsを持つ限定key。期待はObjectLockEnabledとdefault retention mode/period、HTTP/request IDの記録。Enabledだけではimmutableを意味せずCompliance期間の設定が必要。versioning確認やobject read-backは別request・別承認。

以下は**参考コマンドを作成しただけで未実行**。placeholderを含み、awsも未導入なので現時点の実行可能コマンドではない。

```sh
# 未実行の参考テンプレート。資格情報は引数やログへ書かない。
# 固定B2 keyの専用profileのみ。SSO/role/credential_process等の追加通信は禁止。
AWS_MAX_ATTEMPTS=1 AWS_RETRY_MODE=standard AWS_EC2_METADATA_DISABLED=true AWS_PAGER="" \
  timeout --signal=KILL 10s \
  aws --profile rialo-b2-anchor-ro \
    --region '<B2_REGION>' \
    --endpoint-url 'https://s3.<B2_REGION>.backblazeb2.com' \
    --cli-connect-timeout 3 --cli-read-timeout 3 --no-cli-pager \
    s3api get-object-lock-configuration --bucket '<ISOLATED_BUCKET>'
```

このCLI例はread-only操作を具体化するためのもの。AWS_MAX_ATTEMPTS=1だけでSDKのregion redirect/probe/認証補助通信まで総数1と証明できず、raw HTTP body1MiB制限も満たさない。**このまま実行承認を求めず**、先に既存安全契約に従うbounded runnerを実装・レビューする。独立した固定key profileだけを用い、SSO/credential_process/role取得等の補助通信や自動インストールはしない。

### 最後の3回答

1. **今の設計でMock追加は必要か：汎用Mockの追加は不要。** 既存687件を維持し、必要な差分はB2 profile/受信parser/単発readerの実装検証に限定する。
2. **実Provider検証へ進む段階か：はい、隔離read-only検証の準備・承認へ進む段階。** ただし対象資源・資格・費用・bounded runnerが未確定なので今すぐ通信できる状態ではない。本番接続不可。
3. **第一候補を無料で検証できるか：公式無料条件上は可能。** first10GB、A/B/C API free、card不要signup。実accountの適格性とtarget設定を今回実証してはいない。必要なaccount/bucket/key/retention作成は別承認。

今回のProvider選定で作業を終了する。既存コード/設定/データ/未コミット変更を保持し、Provider API・account作成・credential取得/作成・bucket/lock設定・DevNet・TPM・本番consumer・GitHub/Notion書込は行っていない。

## 公式出典（すべて2026-11-08確認）

- **B1** [Retention Settings and Legal Hold](https://www.backblaze.com/docs/en/cloud-storage-object-lock) — Compliance期限前の設定除去不可、延長は認可に依存。Legal Hold独立。1〜3000日。

- **B2** [B2 / pricing models / billed](https://www.backblaze.com/cloud-storage/pricing) — first10GB無料、6.95USD/TB/30days、最低fileサイズ/保存期間料金なし、3x平均保存量egress無料、超過0.01USD/GB。

- **B3** [Class A/B/C/D](https://www.backblaze.com/cloud-storage/transaction-pricing) — A/B/C API無料、ObjectLock config GETはClass B。Class Dのevent notificationは別枠。storage紹介文に旧0.005USD/GB残存があり計算には使わない。

- **B4** [Get Started Free](https://www.backblaze.com/sign-up/cloud-storage) — No credit card required。登録/適格性は実行確認していない。

- **B5** [S3-Compatible API operations](https://www.backblaze.com/docs/cloud-storage-api-operations) — GetBucketVersioning/GetObjectLockConfiguration/GetObject/GetObjectRetention/GetObjectLegalHold/ListObjectVersions/HeadObjectを掲載。GetObjectAttributesは確認できずUNKNOWN。

- **B6** [Application key capability mapping](https://www.backblaze.com/docs/cloud-storage-s3-compatible-app-keys) — readBucketRetentions→GetObjectLockConfiguration、readFileRetentions/LegalHolds等の個別capability。

- **B7** [Standard keys / bucket restrictions / expiration](https://www.backblaze.com/docs/cloud-storage-application-keys) — bucket/prefix/期限付きkey。masterとは別管理、deleteによる失効。

- **B8** [Application keys vs IAM / common patterns](https://www.backblaze.com/docs/cloud-storage-map-iam-policies-and-s3-acls-to-backblaze-b2-access-controls) — 一般提供はcapability app key。S3 endpoint https://s3.<region>.backblazeb2.com、keyID/keyをS3 credentialsに対応。master不可。IAM/STSは限定enterprise向け。writeKeysは高権限。

- **B9** [GET / AWS Signature](https://www.backblaze.com/apidocs/s3-get-object-lock-configuration) — 1 GETのURLと認証を確認。PARAMS欄のversioning表記はURLのobject-lockと矛盾するためURL/操作名を採用し、SDKの正しいoperationを使う。

- **B10** [Example response](https://www.backblaze.com/apidocs/s3-get-bucket-versioning) — Enabled XMLを掲載。実bucket state未確認。

- **B11** [Logging scope / immutable archive](https://www.backblaze.com/docs/cloud-storage-configure-audit-and-access-logging) — GetObjectLockConfigurationはBucket Access Logs対象外。初回はclient側証拠が必要。独立不変監査先は別設計。

- **B12** [Enable Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-or-a-legal-hold-on-an-existing-bucket) — 既存bucketでも有効化可能。Enabledだけでimmutableにはならずdefault retentionが必要。今回設定しない。

- **B13** [HTTPS / addressing](https://www.backblaze.com/docs/cloud-storage-call-the-s3-compatible-api) — HTTPSのみ。path-style/virtual-host型addressingに対応。

- **A1** [Versioning / Compliance / Legal hold / delete markers](https://docs.aws.amazon.com/AmazonS3/latest/userguide/object-lock.html) — Compliance保護は版単位、rootにも期間内保護。account削除例外、新版/markerは別。

- **A2** [Pricing / Free Tier](https://aws.amazon.com/s3/pricing/) — storage/request/transfer等の従量費用。地域・無料資格未定の単価はUNKNOWN。

- **A3** [Payment method / Free plan / credit expiry](https://aws.amazon.com/free/free-tier-faqs/) — 新規の多くは支払方法不要、追加確認の場合あり。新規Free/creditは期間条件、既存accountは対象外の場合。

- **A4** [GetObjectAttributes](https://docs.aws.amazon.com/AmazonS3/latest/API/API_GetObjectAttributes.html) — AWSではChecksum/ETag/サイズ等の属性APIあり。clientは未使用、ETagをapp SHA256の代用にしない。

- **R1** [Rules / Remove bucket lock rules](https://developers.cloudflare.com/r2/buckets/bucket-locks/) — Bucket Lockは上書き/削除を抑止するが管理者はruleを削除可能。Compliance版保護と同一ではない。

- **R2** [Bucket region / operations](https://developers.cloudflare.com/r2/api/s3/api/) — region auto。GetBucketVersioning未対応。GetObject/HeadObject対応。Retention/LegalHold/versionsの今回必須S3 APIは確認できず契約不適合。

- **R3** [Standard / Free tier](https://developers.cloudflare.com/r2/pricing/) — standard0.015USD/GBmonth、A4.50USD/million、B0.36USD/million。free10GBmonth/A1million/B10million、egress無料。

- **R4** [Permissions / endpoints](https://developers.cloudflare.com/r2/api/tokens/) — Object Read only tokenをbucket限定可。account endpointを使用。

- **R5** [Before you begin](https://developers.cloudflare.com/r2/get-started/) — R2 subscriptionのcheckout必要。card必須かは今回確定できずUNKNOWN。

- **W1** [Pay as You Go](https://wasabi.com/pricing) — 7.99USD/TBmonthから。API/egress無料広告には運用条件あり。

- **W2** [Pay as You Go / trials](https://wasabi.com/product-terms) — 1TB minimumに関する契約条件。個別地域・最低保存期間等は最終見積要。

- **W3** [Signing up](https://docs.wasabi.com/v1/docs/signing-up-for-wasabi) — 30日/最大1TBのtrial、card不要。

- **W4** [Compliance vs Object Lock](https://docs.wasabi.com/docs/immutability-compliance-and-object-locking) — 独自bucket ComplianceとS3 Object Lockを混同しない。Object LockにはVersioning、bucket作成時の有効化が必要。

料金・無料条件は取得日時点。AWS新signup情報と従来のcredit/カード記述は一致しない場合があるため、個別account entitlementを確認する。B2 ObjectLock API docsのPARAMS欄とURLの差も明記し、曖昧な表記を実装へコピーしない。
