# 独立Anchor方式の選定 — 2026-11-08

## 決定

**第一候補：Amazon S3 Object Lock Complianceによる外部WORM Anchor。第二候補：GitHubの保護ブランチによる外部履歴Anchor。** TPM NV Counter追加開発は保留する。方式選定は完了。実導入の判定はPARTIALであり、本番接続は不可、`production_use_allowed=false`を維持。今回は調査報告2ファイルだけを新規作成した。

S3を選ぶ理由は、保持中の版についてrootにも削除・上書きを認めない公式仕様と、独自の常駐サービスを開発せず条件付き作成・版検査を組み合わせられる点。GitHubは導入量・無料条件で有利だが、repo管理者からの保護が弱い。完全無料を絶対条件にする場合は第二候補への要件変更承認が必要で、自動切替はしない。

## A. 現在地・実装照合

- 前回479成功・0失敗は `docs/cdk-readonly-tpm-nv-counter-contract-results-2026-11-08.json` のtestsと、前回実機結果を照合した。今回は479全件を再実行していない。
- 実際のAPIは`Tbsi_GetDeviceInfo`。前回の非昇格成功・TPM2.0はversionメタデータの実証だけで、NV認可はUNKNOWN。
- `examples/support/mock_rollback_guard.rs:17` はgeneration＋digestの親メモリAnchor。`:28` のcapture、`:48` のadvanceはテスト用で真正な管理操作ではない。
- `examples/support/persistent_mock_registry.rs:385` は同じloaded snapshotをguardに渡し、その後Verifierとconsumerに進む。`:382` の旧runはguardなし。
- `tests/mock_rollback_guard.rs:157` は親Anchor保持時の同時復元検出、`:262` はAnchorごと戻すと検出不能、`:362` は旧経路迂回、`:381` は自己承認の限界を示す。これらは実機クラウド検証ではない。

## B. 比較表（調査・設計評価）

|候補|同時復元 / WSL / Windows復元|同一ユーザー・管理者|無料・認証|難易度/運用|
|---|---|---|---|---|
|A: TPM NV Counter|条件付き。実機NV認可UNKNOWN。WSL: 候補・未検証。Windows: TPMを戻さない条件で候補|同一user: Reader/更新権限・コード保護なしでは不可。admin: Clear/Reader改変等の限界|ハードあり、NV provision費用UNKNOWN。hierarchy/index認可未確定|高・保留 / 権限/寿命/再provision管理|
|B: Windows別保存領域/DPAPI|WSLだけなら条件付き、Windows同時復元は不可。WSL: 別領域保持時のみ。Windows: 不可|同一user: 同権限の復元・改変に弱い。admin: 不可|通常追加service費なし。Windows identity/ACL|低 / 低だが目的未達|
|C: S3 Object Lock Compliance外部WORM|保持期間と正しいreader条件で候補。WSL: 外部state保持時に候補。Windows: 外部state保持時に候補|同一user: 漏えい最小権限tokenでも既存保護版の削除を抑止。追記偽造・Reader改変は別。admin: 保持中の版はAWS rootにも保護、端末改変/利用妨害/アカウント削除は別|恒久無料ではない。資格UNKNOWN。読取/追記限定IAM。管理資格情報は端末に置かない|中 / 費用/retention/監視管理|
|D: GitHub保護branch外部履歴|remote最新history保持・TLS取得時に候補。WSL: remote維持時に候補。Windows: remote維持時に候補|同一user: 非管理write token制限次第。append偽造とReader改変は残る。admin: repo管理者/提供者の履歴改変には不可|Free公開repoのbranch保護。private plan条件要確認。対象repo限定App/token。管理用は別管理|低～中 / API quota/ルール/公開metadata管理|
|E: Cloudflare Worker＋D1 Free外部単調API|APIのCAS・primary読取を実装すれば候補。WSL: 外部state維持時に候補。Windows: 外部state維持時に候補|同一user: 専用append tokenは削除権なし。ただし偽追記/コード改変残る。admin: D1復元・Worker差替えに不可|quota内は無料。アカウント利用可否UNKNOWN。独自read/append token、deploy用token分離|中～高 / 独自API/DB schema/認証/更新の保守|
|F: 別管理者の既存端末/VPSへ追記専用受信|独立管理と保持が実証された場合だけ候補。WSL: 外部保持条件。Windows: 外部保持条件|同一user: 管理credential非共有が条件。admin: remote管理者/バックアップ復元に弱い|既存設備・無償運用者の有無UNKNOWN。専用append認可/管理者分離|中 / OS/backup/uptime管理が大きい|

|候補|信頼する主体|オフライン時|復旧条件|
|---|---|---|---|
|A|TPM/firmware/Windows管理主体|候補だが現状利用不可|Clear/交換時拒否・外部承認|
|B|同一PC/Windows account|可能|最新性の独立証明なし|
|C|AWS＋別管理のbucket/IAM管理者、Reader実行基盤|consumer拒否|全version照合、既存namespace固定、保持期間超は自動復旧禁止|
|D|GitHub＋repo管理者＋Reader|consumer拒否|remote chainを再取得。localだけのforce復旧禁止|
|E|Cloudflare＋account/Worker管理者＋Reader|consumer拒否|remote primaryと照合、管理restore後は自動承認不可|
|F|remote運用者|consumer拒否|remoteの最新性保証が別途必要|

## C. 攻撃モデルの防御範囲

すべて候補設計の評価。現行コードに外部Anchor接続は未実装。端末管理者がVerifier自体を置換・無効化できる状況まで、安全なconsumer実行を保証する方式ではない。

- **ローカル全ファイル/署名鍵復元**：外部の保護済み新しい記録が維持され、honest Readerが全履歴を確認する条件で検出候補。ローカル署名は最新性根拠にしない。

- **WSL全体の復元**：同上。pin/namespaceをlocal backupだけで変更する復旧は禁止。実機ディスク復元は未実施。

- **外部通信遮断**：timeout/403/404/429/5xx/TLS失敗を安全停止。cached freshやlocal一致で代替しない。

- **外部が古い状態を返す**：単なる通信cache/replayed saved responseはonline取得必須・cache禁止で対処。AWS自身が整合した古い世界を返す攻撃は単独Anchorで検出保証なし。fresh nonceや署名だけでも最新性証明にはならない。

- **Anchor認証情報漏えい**：最小権限とWORMは既存版削除を抑止。ただし不正な追記、費用増、将来の失効判断偽造や端末コード改変を防ぎ切れない。namespace凍結・資格失効と別承認で復旧。

- **外部管理者の不正**：S3保持済み版は保持期間内のroot削除にも保護。ただしaccount削除、read拒否、悪性追記/設定変更は残る。GitHub/D1は管理者巻き戻し防御なし。提供者自身の不正も信頼仮定外。

- **保持期限/サービス終了**：保護保証は有限。履歴削除後の古いlocalとの同時整合を検出する保証なし。期限前の承認済み移行・保持延長が必要。Legal Holdだけを永久単調保証にしない。

S3 Object Lockはobject version単位であり、同じkeyの新しい版やdelete markerが存在し得る。現在版だけのGET・可変head.jsonだけの比較は採用しない。履歴の消去防止と、正しい最新状態・正当な更新者・consumerの強制利用は別問題。外部提供者が古い整合状態を偽って返すことを、復元可能な単一のクライアントだけで確実に識別する保証はない。そこまで必須なら独立した複数管理主体・witnessが必要で、今回の最小構成では要件未達とする。

## D. 費用・機能・利用条件

- **S3**：恒久無料とはしない。AWS5の新規向けcredit/free planには期間・資格条件があり、このアカウントの資格・既存契約はUNKNOWN（資格情報を調べていない）。storage、PUT、LIST、GET、転送等が費用要素。リージョン・頻度・保持期間が未決定なので金額を捏造しない。固定の常駐サーバーは不要だが少額で済むという見積もりも導入前に確定する。誤投入した非機密データでも保持期限まで消せないため、予算と保持期間の承認が必須。
- **GitHub**：Free公開repoはbranch protection対応。private repoで同じ条件が使えるとは仮定しない。Contents read/writeを対象repoへ限定し、admin資格を分離。公開Anchorのmetadata・更新時刻も公開情報になる。API quotaとsecondary limitsを守る。既存repoで保護が有効か、設定可能な権限を持つかはUNKNOWNで、今回変更しない。
- **Cloudflare D1**：Free read500万rows/day、write10万rows/day、合計5GB。Worker quotaも別適用。超過は拒否し課金プランへ自動移行しない。primary読取・CAS/認証APIの独自実装が必要。管理者がTime Travelで復元できるためWORMではなく、GitHubより実装・保守が増えるので今回は非選定。
- **TPM/Windows/別端末**：既存TPMあり。ただし利用権限・管理費未確定。別端末の無償運用者・独立性もUNKNOWN。無料であるだけでは同時復元対策にならない。

AWS/GitHub/Cloudflare各規約の停止・終了・API/AUP条件を確認した（AWS6/7、GH4、CF5）。Anchor用途の特別認可や無停止保証を確認したわけではない。ログは非機密の自分の最小状態だけに制限し、禁止行為・過剰API利用・個人情報の不要公開を避ける。契約停止・アカウント削除・料金未払いでも安全側に停止する。個別の契約適合性、無料資格、法的判断はUNKNOWN。

## E–F. 第一候補・第二候補

S3の前提：外部AWS状態は端末backupと同時に巻き戻らず、AWSの応答を信頼する。管理credentialは端末・そのbackupに含めない。専用bucket/namespaceでCompliance期間と条件付き書込を検証する。アカウント削除という公式の例外もあるため、悪意ある外部管理者に対する完全保証とはしない。

GitHubへの切替条件：料金/契約/保持条件からS3が利用不可で、repo管理者による巻き戻しを保証対象から外すことをユーザーが明示的に受け入れた場合。fast-forward履歴・chain検査・force/delete禁止・管理者分離を必須とする。ローカルcloneだけのgit logは根拠にしない。署名済み古いcommitも最新性の証明ではない。もし管理者耐性が必須のままなら、GitHubへ代替せず停止する。

## G. 未解決リスク

保持期限切れ、全履歴列挙の容量・費用、認証情報漏えい時の偽追記、書込結果不明時の復旧、管理者によるAPI拒否・account削除、クラウド提供者自身の不正、端末の時計・TLS信頼基盤・Verifier置換は残る。S3の強整合性も、複数操作全体のtransactionや一覧paginationのsnapshotを保証するものとして使わない。実DevNet取得元認証は別件でUNVERIFIEDのまま。

## H. 次の実装範囲（確定、今回は未実装）

1. **既存guardへの接続**：`persistent_mock_registry.rs:385` の同一snapshot検査位置に注入できる`AnchorClient`契約とオフラインMockを作る。consumerの解析ロジックは変更しない。旧guard迂回経路は本番化前に閉じる。
2. **最小record**：schema/namespace、event generation、Registry revision、前record digest、Registry全履歴SHA-256、request ID、policy ID。generationはevents.lenであり、revisionと同一視しない。回復event等を含める。元観測JSON・アドレス・秘密情報は外部へ保存しない。
3. **追記**：固定namespaceのゼロ埋めgeneration keyにIf-None-Match:*。bucket policyで条件を強制。version単位のComplianceを確認し、可変headの上書きは使わない。並列競合・412/409・不明結果は停止。blind retry禁止。
4. **取得照合**：固定AWS endpoint/TLS・expected bucket owner、全versionとdelete markerを照合し、version ID指定でrecordを取得。retention情報を別途検査。全履歴hash・generation・前段hashをlocal snapshotと照合。hashだけを取得元認証とは扱わない。
5. **上限と停止**：テスト候補はtotal10秒/connect3秒/retry0/redirect禁止/応答1MiB。request数・一覧件数にも明示budgetを設定し、上限超・truncated・fork・同一generation別version・delete marker・未知namespaceは拒否。具体的なrequest上限はfixtureでI/O列を決めてから実通信承認に含める。無限ページングは禁止。連続した一覧が一致しなければ停止し、複数ページを単一snapshotと誤認しない。
6. **障害・再起動**：local pending準備→remote追記→version/retention確認→local確定→監査→consumer。ディスクとS3に共通transactionはない。remote先行/local先行/不明状態はすべて一旦停止し、検証済みpendingとremoteから明示復旧。local backupだけの再登録・exactly-once保証はしない。
7. **資格情報**：readerはListBucketVersions/GetObjectVersion/GetObjectRetention等、writerは対象prefixへの条件付きPutObjectだけ。削除・bucket policy/retention設定変更・account管理権限を与えない。管理者は別管理。短命資格を優先するが具体的なidentity bootstrapは導入ゲート。今回生成・取得しない。非機密metadataはSSE-S3を候補とし、顧客管理鍵の削除で読めなくなる経路を増やさない。
8. **保持と復旧**：本番保持期間は未設定。許容backup年齢・保証期間・費用をユーザー承認で決め、必要な履歴全体を保護。期限切れ/欠落時は自動復旧しない。期限前の保護延長・新しい信頼epochへの移行は別設計/承認。
9. **承認**：次のオフライン契約実装に外部契約は不要。AWS利用/新規account、bucket/region、課金予算、不可逆なCompliance期間、IAM登録、実Anchor読書きの回数・内容、本番接続は、それぞれ実行前の別承認が必要。今回は承認を求める操作をしていない。

### 次の実装での合格条件

既存479件維持に加え、local全復元/署名鍵復元、同世代別hash、generationとrevisionの違い、並列CAS、重複request、期限切れ、delete marker/新version隠蔽、不完全一覧、不正XML、network/auth失敗、監査失敗、各commit段階の停止を検証する。拒否時consumer0。外部管理者/providerの整合した過去応答など検出不能な例も省略せず限界としてテストする。オフライン合格はAWS実機・取得元認証・本番consumer接続の合格と分離する。

## I. 工数と今回の検証

次の最小作業（契約＋Mock＋攻撃テスト）は6～10時間。続くbounded client/guard接続のオフライン検証6～10時間、別承認後の隔離クラウド確認・運用手順4～8時間。合計16～28時間の開発概算であり、外部契約・承認待ち・長期運用実測は含まない。

今回再実行：`cargo test --offline --locked --test mock_rollback_guard -- --test-threads=1` をseccomp遮断下で実行。既存27件成功・0失敗、内部子プロセスdriver1件ignored。新規テスト0。前回479件と重複するので506件とは数えない。外部サービス接続・TPM・DevNet操作0。

## J. 本番接続の可否

**不可。方式を決定しただけで、外部Anchor未構築・未接続・未検証。** 本番取得元認証、guard強制、IAM分離、保持/費用の承認、実機のbounded read/write、異常復旧・長期運用が必要。`production_use_allowed=false`。方式選定で今回の作業を終了する。

## 保全・作成ファイル

既存381ファイルの開始時/終了時SHA-256一致。未コミット変更を保持。今回の追加はこのMarkdownと対応JSONの2ファイルのみ。既存コード・データ・設定変更、サービス操作、外部書込、account作成、commit/pushは0。

## 公式出典（確認日：2026-11-08）

- **AWS1** [Retention modes / Working with delete markers](https://docs.aws.amazon.com/AmazonS3/latest/userguide/object-lock.html)：Complianceは保持期間中の保護済み版をroot含め変更・削除不能。別version・delete markerは作成可能。アカウント削除の例外あり。

- **AWS2** [Enforce conditional writes / if-none-match policy](https://docs.aws.amazon.com/AmazonS3/latest/userguide/conditional-writes-enforce.html)：PutObjectの条件付き作成をbucket policyで強制できる。単独で全体transactionやWORMを保証しない。

- **AWS3** [Strong consistency / Amazon S3 data consistency model](https://docs.aws.amazon.com/AmazonS3/latest/userguide/Welcome.html#ConsistencyModel)：強整合性を提供。複数リクエストやpagination全体を単一snapshotとは扱わない。

- **AWS4** [Permissions / Response elements](https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectVersions.html)：全version確認にはListBucketVersions権限が必要。200でも不正XMLがあり得る。

- **AWS5** [AWS Free Tier / Pricing](https://aws.amazon.com/s3/pricing/)：2025-07-15以降の新規向け最大200USD credit・free plan6か月等。恒久無料や当ユーザーの資格は保証しない。地域別storage/request/transfer料金は導入前見積。

- **AWS6** [Sections 4–5 Suspension / Termination](https://aws.amazon.com/agreement/)：契約・支払・停止・終了条件に従う。WORMは無停止SLAやアカウント永久保持を意味しない。

- **AWS7** [Acceptable Use Policy](https://aws.amazon.com/aup/)：不正アクセス等は禁止。少量の自分の非機密Anchor用途を設計するが個別の契約適合性判断・承認は未実施。

- **GH1** [Who can use / Do not allow bypassing / protection settings](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches)：Freeの公開repoで保護branch利用可能。既定でadmin等はbypass、管理者がルールを変更できるためWORMではない。

- **GH2** [Update reference / fine-grained permissions / force](https://docs.github.com/en/rest/git/refs#update-a-reference)：更新にContents writeが必要。force=falseでfast-forward。ref削除APIも存在。非fast-forward抑止とアプリrevision検査は別。

- **GH3** [Primary and secondary rate limits](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api)：API上限あり。認証方式別・secondary limitsを守り、rate limit時はconsumer停止。

- **GH4** [H API Terms](https://docs.github.com/en/site-policy/github-terms/github-terms-of-service)：過剰利用による停止、規約・privacy条件に従う。トークン共有で制限を迂回しない。

- **CF1** [Billing metrics / Free plan limits](https://developers.cloudflare.com/d1/platform/pricing/)：Freeはread500万rows/day、write10万rows/day、storage計5GB。超過はquery失敗。

- **CF2** [batch / withSession(first-primary)](https://developers.cloudflare.com/d1/worker-api/d1-database/)：batch transactionとprimaryからのsession開始を利用可能。独自の単調CAS APIは追加開発が必要。

- **CF3** [Restore a database](https://developers.cloudflare.com/d1/reference/time-travel/)：管理権限で過去に復元可能。追記専用APIを作っても基盤がWORMになるわけではない。

- **CF4** [Workers Free / D1](https://developers.cloudflare.com/workers/platform/pricing/)：Worker側quotaも別に適用。D1の無料量だけで全システム費用を決めない。

- **CF5** [Suspension / termination / service changes](https://www.cloudflare.com/terms/)：サービス変更・停止リスクあり。freeを無期限可用性保証と扱わない。

## 2026-11-25 追記 — iPhone 照合端末の試験記録と移行設計

ユーザー報告による実機結果は `iPhone signature round trip: PASS`。iSH の既存試験鍵と WSL 間で、合成の照合値を含むチャレンジ応答が通った。試験の期限は600秒で、通常の署名検証アダプターは120秒。本番登録と実リビジョンの独立管理は未検証。 `production_use_allowed=false`。

### 登録と独立管理

- iPhone から取得した試験公開鍵を P-256 の SubjectPublicKeyInfo DER に変換し、SHA-256 指紋を iPhone 上の表示と照合する。候補 PEM と承認済み指紋は別経路で渡す。運用では信頼済み指紋を Registry・Checkpoint と同じバックアップに依存させない。
- iPhone 側は名前空間ごとに鍵指紋、オブジェクトキー、Version ID、リビジョン、SHA-256 をひとまとまりで持つ。更新は利用者が変更元と変更先を確認して承認し、同一リビジョンの別内容や減少を拒否する。同じリビジョンでの鍵切替は、照合値を固定したまま別途承認する。
- WSL 側は独立管理された現在の登録を署名前後に取得し、署名済みの照合値が現在値と完全一致する場合だけ consumer へ渡す。独立管理元に接続できない場合、登録が交差して変化した場合は停止する。iPhone の運用用保存先と、毎回の取得経路は未接続で、今回の登録供給元は Mock。
- Registry と Checkpoint が共に旧版でも、独立管理側が現行版を保持していれば旧版の署名付き照合値は拒否される。iPhone の独立状態まで巻き戻る事象と、検証コードや信頼設定の改変は、この Mock 検証の範囲外。

### 復旧手順

- 計画的な機種変更では旧端末で最新登録を照合し、新端末の公開鍵指紋を別経路で確認する。照合値を維持したまま新鍵へ切り替え、旧鍵が拒否されることを確認してから再開する。
- 紛失・初期化・バックアップ復元後は検証を停止する。独立保管した承認済みの最新記録と照合できるまで、復元済みの値を現在値として使わない。最新性が確認できたら別途承認を得て再登録し、失効した旧鍵は拒否する。
- 復旧記録には最新の登録値と承認履歴を含め、秘密鍵は含めない。記録の最新性を確立できない場合は停止を維持する。

### iSH 独立保存の試験手順

`ish_anchor_store.py` を端末内の `/root/anchor-test/` へコピーする。転送対象はスクリプトだけ。Python 3 と OpenSSL が既に利用できることが前提。初回だけ `python3 /root/anchor-test/ish_anchor_store.py init-fixture` を実行する。初期値は合成の revision 3。WSL では `python3 scripts/iphone_signed_pin_trial.py --managed` を実行し、表示された一行を iSH に貼り付け、Base64 応答を WSL に戻す。

iSH はチャレンジと期限だけを受け取り、署名対象の照合値は端末内の登録から組み立てる。WSL は試験用の期待値で検証する。iSH の専用ディレクトリに登録値と指紋を保存し、排他ロックと更新中マーカーを使う。欠落、破損、中断マーカーがあれば署名しない。試験値の更新には `advance-fixture REVISION SHA256` を使う。更新後の値で往復するには WSL 側でその合成の期待値を別途合意して反映する。

保存ディレクトリ全体の旧バックアップ復元は、端末内のチェックサムでは判別できない。紛失、機種変更、復元後は停止し、独立保管の最新リビジョン・ダイジェスト・鍵指紋を確認する。状態ファイル欠落や更新中マーカーがある場合にも初期化コマンドを復旧目的に使わない。機種変更時は最新照合値を維持したまま公開鍵の登録を別途承認し、旧鍵を無効にする。この試験は鍵切替や実運用向け復旧コマンドを提供しない。
