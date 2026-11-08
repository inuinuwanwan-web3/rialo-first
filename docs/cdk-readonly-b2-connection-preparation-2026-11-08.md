# Backblaze B2 実接続前準備・最小構成（2026-11-08）

## A. 総合判定：PARTIAL

仕様・最小権限・ユーザー手順・read-only確認計画の準備は完了。ただし実行可能なlive Client、実account/bucket/keyは未確保。今回の準備完了は実接続可能や本番許可を意味しない。production_use_allowed=false、独立実信頼基点未確保。

## B. 公式仕様の最終照合

|No.|項目|状態|出典|確定条件・限界|
|---|---|---|---|---|
|1|Object Lock|DOCUMENTED|S1/S7|bucket有効化だけでなくretention設定が必要|
|2|Compliance Mode|DOCUMENTED|S1|保護済み版の期間内除去不可。provider自体の不正を証明したわけではない|
|3|Legal Hold|DOCUMENTED|S1|期限なし、retentionとは独立。今回設定しない|
|4|version/file version取得|DOCUMENTED|S2/S6|B2はversion保持、default keep all versions。実bucket未確認|
|5|S3 Compatible API|DOCUMENTED|S2/S3/S8|全部のAWS仕様と同一とは仮定しない|
|6|GetObject|DOCUMENTED|S2/S3|readFiles。version ID指定を基本とする|
|7|HeadObject|DOCUMENTED|S2/S3|readFiles。空bucketでは対象objectがない|
|8|GetObjectRetention|DOCUMENTED|S2/S3|readFileRetentions|
|9|GetObjectLegalHold|DOCUMENTED|S2/S3|readFileLegalHolds|
|10|ListObjectVersions|DOCUMENTED|S2/S3|listFiles、key prefixを絞る。初回permission probeと完全履歴証明を区別|
|11|GetObjectLockConfiguration|DOCUMENTED|S3/S10|readBucketRetentions|
|12|最小capabilities|DOCUMENTED|S3/S5|操作別の下表。実key未作成|
|13|bucket限定|DOCUMENTED|S4|対象1bucketだけ。All/listAllBucketNamesは不要|
|14|read-only key作成|DOCUMENTED_WITH_GAP|S4/S11|GUI Read Onlyは可能。retention系の実付与は確認が必要|
|15|Lock付きbucket作成条件|DOCUMENTED|S6/S7|新規/既存どちらも対応、空private検証bucketを推奨|
|16|retention設定|DOCUMENTED|S7|GUI日数1〜3000。この設計の1日検証と本番1年を混同しない|
|17|無料枠|DOCUMENTED_CONDITIONAL|S12/S13|account合算storage/egress条件。具体accountはUNKNOWN|
|18|card不要signup|DOCUMENTED|S14|private検証、public bucket作成の支払条件とは別|
|19|endpoint/region|DOCUMENTED|S8|https://s3.<region>.backblazeb2.com。console表示から固定し推測しない|
|20|credential構成|DOCUMENTED|S3/S4|standard app key ID + app key。master/STS roleを使わない|

公式仕様を再確認しただけで実API成功を主張しない。signup/料金はS12〜S14で確認、個別account適用とmetadata通信料金は未実証。private用途と、公開bucketに必要な支払条件を区別する。

## C–D. 既存Clientと必要差分

依頼の` scripts/anchor_provider_client.py `は存在しない。実在は` scripts/anchor_provider_client_dev.py `。同:15はAWS IAM action、:70はDevRunClient、:159はpreflight、:187はFixture CLI。network/backend/signer/credential供給はなく、実bucket/region設定も受け付けない。fixture IDとXML subsetでの検証だけなので本物のB2 responseをそのまま渡さない。

後続差分はB2 capability profile、固定endpoint/region/bucket、standard keyID/keyの明示供給、実response parser、opaque version ID、redirect禁止、total10s/connect3s/read3s/body1MiB/request総数制限の実transportへの強制。期待digest/revisionと既存Guardを保持し、ETagをapp SHA256に置き換えない。provider固有のread-only backendを別実装にする計画で、今回dev Clientを推測で書き換えていない。

コード変更なし、687成功・0失敗・ignored6の記録照合のみ。全再実行0、新規test0。AWS CLIは現環境で未導入。

## E. 最小権限

最初のHeadBucketだけなら対象bucket限定の`listBuckets`を候補とする（S3のcapability mappingでHead Bucketを含む）。全体read-only検証では下記の必要capabilitiesを追加する。全bucket一覧を要求する`listAllBucketNames`は付けない。

|操作|capability|
|---|---|
|HeadBucket|listBuckets（単一bucket制限）|
|GetBucketVersioning / location等|readBuckets|
|GetObjectLockConfiguration|readBucketRetentions|
|ListObjectVersions|listFiles（prefix一致）|
|HeadObject / GetObject|readFiles|
|GetObjectRetention|readFileRetentions|
|GetObjectLegalHold|readFileLegalHolds|

それ以外はallowlist外。禁止例：`writeFiles/deleteFiles/writeBuckets/deleteBuckets/writeBucketRetentions/writeFileRetentions/writeFileLegalHolds/bypassGovernance/listKeys/writeKeys/deleteKeys`、bucket encryption/replication/notification/log設定、share権限等。lifecycle変更はwriteBucketsを含め変更capabilityを与えない。存在未確認の独自capability名は作らない。

将来writerは別key/別管理でwriteFiles等だけを候補にし、read keyへwriteを足さない。writeFilesにはhide操作も含まれるためversion保護と最新証拠を別途必要とする。conditional createの詳細はUNKNOWNで、実writeは別設計/承認。master keyはS3 APIに使わない。

**GUI限定keyの穴**：2023年の公式記事S11は単bucket GUI keyにretention系capabilityがないと説明する一方、現行S4は制限keyにそれらを構成できることを示す。現行GUIが実際に何を付与するかは未実証なのでUNKNOWN。GUI Read Onlyだけでfull検証可能と保証しない。secretを含まない実capability一覧を別管理者に確認してもらい、不足なら停止する。All-bucket keyへ拡大しない。custom keyをNative APIで作る場合は別の管理/書込操作として承認が必要。

write/deleteが無いことをPUT/DELETEの試行で確かめない。これらは成功すると禁止変更になる。管理者のkey作成記録・secret除外済みcapability metadataで確認し、証拠がない場合はUNKNOWNのまま止める。観測用keyへlistKeys/writeKeysを付与しない。

## F. credential保存方式

今回のWSLでの短期read-only検証には、**repo外の一時専用秘密file＋owner-only権限（dir0700/file0600）**を推奨する。実fileは作成していない。保管場所は同期・Git・backup対象から除外する設計とし、承認後にowner/modeを確認してから値を入力する。短期expiry（3600秒案）、終了後の失効/削除を組み合わせる。master/admin/writer keyは置かない。平文fileなので同一user/root/backup漏えい耐性はなく、本番credential保管の最終解ではない。

環境変数は必要なら名称だけを扱い、secretを長くexportしたりargv/shell historyへ入れない。Windows Credential Managerは暗号化保管の候補だが、WSL bridge/取得/IPC/redactionが未検証のため現段階の依存にしない。どの方式でもsecretをchat、Notion、Git、log、screenshotに渡さない。今回は値を取得/入力していない。

## G. ユーザーが手動で行う段階的手順

下記は将来の操作案で、今回は実行していない。account作成と、bucket/key/lock/retention設定をread-only確認と混同しない。

|段階|押す場所|設定案|注意|
|---|---|---|---|
|1 無料account|Backblaze Start Free → account登録 → email確認 → My Settings / Enabled ProductsでB2 Cloud Storage|無料枠のprivate利用。card登録は不要と公式表示|今回は作成しない。public設定や課金planへ進まない|
|2 private bucket|B2 Cloud Storage → Buckets → Create a Bucket|Name: rialo-anchor-ro-test-<unique>案、Private、regionは実console表示から選び記録|Publicにしない。provider endpointも記録。全regionの一覧や移動可能性を推測しない|
|3 Lock|Create a BucketでObject LockをEnable（既存ならObject Lock: Disabled→Enable）|空の検証専用bucketだけ|有効化操作を別承認で実施。Enabledのみでimmutableとはならない|
|4 retention|Object Lock: Enabled → 日数入力 → Save changes|検証用の提案は1日、COMPLIANCE。UIがmode欄を持つならCOMPLIANCEを選ぶ|1年本番運用とは別。GUIにmode選択が無ければ架空の項目を探さずGET結果で確認。不一致なら停止。まだobjectをuploadしない|
|5 read-only key|Application Keys → Add a New Application Key|Name: rialo-b2-readonly-test、対象bucketのみ、Read Only、list all bucket names OFF、Duration3600秒案|keyは画面表示時1回だけ。chat/Notion/Git/log/screenshotへ出さない。GUIだけで下記必要capabilityが全部付くとは保証しない|

検証retentionの1日は安全性確認用の提案で、本番候補の1年保持を確定した値ではない。既存Fixtureの承認期間30日も合成値で、実bucketへ流用しない。Lock設定とdefault retentionは別操作。ファイルが作られた後のCompliance保持は期限前に解除できない前提で、長期値を勝手に設定しない。keep all versionsのdefault lifecycleを維持し、検証のために削除ruleを追加しない。

## H. 初回と後続read-only確認

|順序|確認|操作|引数/行為|期待結果・停止|
|---|---|---|---|---|
|1|credential存在|LOCAL|値を表示せず、承認済み秘密fileの存在・owner・0600とdir0700だけ確認|body/keyのcat・env表示・CLI configure listは禁止|
|2|endpoint/region|LOCAL|consoleのEndpointとbucket名、regionを固定値allowlistへ照合|endpoint discoveryや自動redirectを実行しない|
|3|bucket存在|HEAD Bucket|head-bucket --bucket <B>|200で存在/access確認。403/404/timeoutは停止。最初はこの1 requestだけ|
|4|Object Lock有効|GET Lock config|get-object-lock-configuration --bucket <B>|Enabledを確認。別承認後の1 request|
|5|retention policy|SAME RESPONSE AS4|Rule.DefaultRetention Mode/Days/Yearsを検査|検証専用COMPLIANCE/1 day案と一致、無い/違う場合は停止。追加request不要|
|6|version取得可否|GET Versioning + GET Versions|get-bucket-versioning --bucket <B>; list-object-versions --bucket <B> --prefix <P> --max-keys 1 --no-paginate|Enabled、versions権限確認。空はobject不存在で取得権限は確認可、版保持実証ではない|
|7|test object metadata|HEAD Object (+ separate retention/hold GETs)|head-object --bucket <B> --key <K> --version-id <V>; get-object-retention ...; get-object-legal-hold ...|既存の合成test objectがある場合のみ。無ければUNKNOWN/未実施。作成は別途write承認|
|8|write権限なし|KEY METADATA REVIEW|別管理者から取得したsecretを含まないcapability一覧を確認|read成功から推測しない。PUTを試さない|
|9|delete権限なし|KEY METADATA REVIEW|capability一覧にdeleteFiles等がないことを確認|DELETE/否定試験も送らない。証拠がなければUNKNOWN|
|10|本番禁止維持|LOCAL|production_use_allowed=false、consumer未接続|fixture成功やHEAD成功を本番許可としない|

順序に従い、初回実通信はHeadBucket1 requestで終了する。この点は前回のconfig GETを最初にする案を更新した。次の段階まで自動継続しない。全体計画は既存test objectがあれば7 HTTP requests（HeadBucket、Lock config、Versioning、Versions list、HeadObject、Retention、LegalHold）。bodyのGetObjectが必要なら別の8件目。物理request数はSDKのredirect/auth補助通信を含める。各phaseの具体予算と対象を別承認にする。

空bucketではlistが空でもpermission probeとしては正常だが、実file version/retention保持を実証したことにはならない。既存test objectが無いならmetadata段階はUNKNOWN/未実施。新しい合成objectのuploadはread-onlyではなく、別write承認が必要。

### 参考コマンド（未実行）

共通引数は固定profile/region/endpoint、timeout、retry抑止を明示。secretそのものは引数へ入れない。

```sh
# 参考テンプレート・未実行。bounded runner完成と別承認まで実行しない。
# B2_REGION/Bucketはconsoleの非機密設定。profileは固定の限定B2 keyだけ。
AWS_MAX_ATTEMPTS=1 AWS_RETRY_MODE=standard AWS_EC2_METADATA_DISABLED=true AWS_PAGER="" \
 timeout --signal=KILL 10s \
 aws --profile rialo-b2-readonly --region '<B2_REGION>' \
   --endpoint-url 'https://s3.<B2_REGION>.backblazeb2.com' \
   --cli-connect-timeout 3 --cli-read-timeout 3 --no-cli-pager \
   s3api head-bucket --bucket '<PRIVATE_TEST_BUCKET>'
```

`head-bucket`成功は200相当（CLIでは空の成功結果になる場合あり）。403はkey権限等の問題もあるため不存在と決めない。404/redirect/timeout/未知errorは停止。profileは明示した固定B2 keyだけで、SSO/role/credential_process等の補助通信は許可しない。CLI例だけではredirect・SDK probes・body上限まで保証できないため、**このまま実行承認を求めずbounded readerを先に実装/レビューする**。

後続の個々のS3 CLI操作（同じ共通引数、別承認）：

```text
s3api get-object-lock-configuration --bucket <B>
s3api get-bucket-versioning --bucket <B>
s3api list-object-versions --bucket <B> --prefix <P> --max-keys 1 --no-paginate
s3api head-object --bucket <B> --key <K> --version-id <V>
s3api get-object-retention --bucket <B> --key <K> --version-id <V>
s3api get-object-legal-hold --bucket <B> --key <K> --version-id <V>
```

max-keys1/no-paginateは取得能力の小さなprobe用で、全履歴/最新性証明を完了する条件ではない。実SDK/operationの互換性、必要capabilityを確認し、足りなければ安全側で停止する。raw Native authorize応答はtokenを含むので、秘密表示に繋がるコマンドを示さない。権限確認は管理者からsecretを除いたmetadataだけを受け取る。

## I. 必要な承認

将来の手動account作成、private bucket/region、Lock・1日検証retention、限定read keyと一時秘密fileを段階ごとに確定する。AIによる作成は今回許可されていない。実通信はまず具体endpoint/bucket/identityでHeadBucket1回のみを別承認。後続read回数、custom key作成、test object upload、将来のwrite keyは各別承認。read-only access確認だけで本番consumerを許可しない。

## J. 未検証事項と結論

現行GUIの厳密なkey capability、実account/bucket/key/region、secret delivery、実HTTP/backend/signer/全体deadline、完全なresponse parser、書込・削除不許可の実metadata証拠、test object、Provider側耐性/独立tipはUNKNOWN。設計準備は完了したが、実行準備は未完了。新規Mockは不要で、後続のbounded read backend・B2 profileの具体化が必要。

1. **ユーザーはaccountを作ってよいか：無料private用途のaccount作成までは可能。** 今回AIは作成しない。keyをchatへ入力せず、bucket/key/retentionは上記の準備・別承認後に行う。
2. **作成後、最初に確認すること：B2利用・region/endpointをconsoleで確認し、credential存在/権限証拠とscopeを値非表示で確認。その後に承認済みHeadBucket1回。**
3. **確認はread-onlyで完結するか：検証request自体はread-only。** account/bucket/key/retentionの準備と、存在しないtest objectの作成はread-onlyではない。必要metadataやobjectがなければUNKNOWNで止め、無断writeで補完しない。

今回の変更は本MarkdownとJSONだけ。既存code/未コミット変更を保全、テスト再実行なし。実Provider API、account/bucket/key作成、secret取得/入力、lock設定、DevNet/TPM/consumer、GitHub/Notion操作なし。

## 公式出典（確認日2026-11-08）

- **S1** [Retention Settings and Legal Hold](https://www.backblaze.com/docs/cloud-storage-object-lock) — Governance/Compliance、独立Legal Hold。Compliance期限前除去不可、延長は認可に依存。

- **S2** [S3-Compatible API](https://www.backblaze.com/docs/cloud-storage-api-operations) — GetObject/HeadObject/GetObjectRetention/GetObjectLegalHold/ListObjectVersions/GetObjectLockConfiguration等を掲載。

- **S3** [App key restrictions / capability table](https://www.backblaze.com/docs/cloud-storage-s3-compatible-app-keys) — master keyはS3不可。標準app key ID/keyを用い、capabilitiesをS3操作へ対応付ける。

- **S4** [Standard keys / Creating and Using App Keys](https://www.backblaze.com/docs/cloud-storage-application-keys) — bucket/prefix/期限付きstandard key、GUI Read Only、key失効。

- **S5** [Capability table](https://www.backblaze.com/docs/cloud-storage-application-key-capabilities) — read/write/delete/key管理を分離。writeKeysはaccount全体へ実効権限を与える。

- **S6** [Create a Bucket / Create an Application Key](https://www.backblaze.com/docs/cloud-storage-developer-quick-start-guide) — Buckets→Create a Bucket→Private/Lock、Endpoint記録。default lifecycleはkeep all versions。Publicには追加支払条件がありprivateと区別。

- **S7** [Enable Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-or-a-legal-hold-on-an-existing-bucket) — GUI: Object Lock Enabledから保持日数設定。Enabledだけでは保持が成立しない。

- **S8** [Endpoints / HTTPS](https://www.backblaze.com/docs/cloud-storage-call-the-s3-compatible-api) — HTTPS固定region endpointとpath/virtual host addressing。

- **S9** [HEAD syntax / expected result](https://www.backblaze.com/apidocs/s3-head-bucket) — HEAD endpoint/bucketで存在/access確認。成功200、例404。403は権限不足等なので不存在と断定しない。

- **S10** [GET syntax / AWS Signature](https://www.backblaze.com/apidocs/s3-get-object-lock-configuration) — GET ?object-lock。PARAMS欄にversioning表記の不一致あり、SDKの操作名とURLを基準にする。

- **S11** [Application Key Capabilities / GUI scope](https://www.backblaze.com/blog/digging-deeper-into-object-lock/) — 2023年公式記事はGUI単bucket keyにretention系capabilityなしと説明。現行GUIの厳密付与は最新docだけでは確定できずUNKNOWN。全bucket keyへ拡大して回避しない。

- **S12** [Free allowances / B2 rates](https://www.backblaze.com/cloud-storage/pricing) — first10GB、主要API無料、egress3x平均保存量など。個別account資格・metadata転送課金の詳細は未実証。

- **S13** [Class A/B/C](https://www.backblaze.com/cloud-storage/transaction-pricing) — 主要S3 read API無料。Class D/転送等とは別。

- **S14** [Get Started Free](https://www.backblaze.com/sign-up/cloud-storage) — No credit card requiredを確認。account作成はしていない。
