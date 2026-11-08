# TPM NV Counter利用条件・独立Anchor評価（2026-11-08）

## A. 総合判定：PARTIAL

仕様調査と既存479件の回帰は完了。実機NV Counterの認可・準備状態・独立Anchor防御はUNKNOWN。本番採用不可。`production_use_allowed=false`を維持する。今回は本番実装・設定変更・NV操作なし。

## B. 公式仕様とWindows権限

正式な低レベル経路はTBS contextから`Tbsip_Submit_Command`でTPM2 commandを送る方式（S1–S3）。転送成功とTPM command成功は別判定。NV Counter専用の無条件なWindows一般ユーザーAPIを確認したわけではない。

- 読取：driver許可に加え、承認済みindexのread属性・認可/ポリシー、初期化・lock状態に依存（S6/S8）。標準ユーザーのTBS accessだけでは足りない。
- 作成：owner/platform hierarchyの認可、index属性、容量等が必要（S6）。Windows管理者所属だけで十分とはいえない。更新はCounter型・write認可・driver許可等が必要（S9）。
- 管理主体：WindowsはTPM provisioningを管理する（S11）。アプリが任意NVを所有できるとは限らない。既定のowner認証情報非保持（S5）を変更・回避しない。
- TPMの認可role USERとWindowsの一般ユーザーは別概念。アプリ用index・担当管理者・read/write/deleteポリシーは未確定。
- Microsoftの2013年NVサンプルは管理者準備後の標準ユーザー読取を示すが、ordinary NV用。Windows11でのCounter provision成功を保証しない。削除・書込・認証情報取得を含むため実行しない（S7）。

### 再起動・更新・消失

仕様上のCounter単調性をアプリrevisionとの1対1対応と扱わない。ORDERLYの異常停止では値が飛び得る（S6/S9）。owner作成indexはClearで消えるが、platform作成indexは別の管理規則を持つ（S6/S10）。初期化、Clear、電源再起動、TPM交換は同じ事象ではない。

Windows Update、firmware更新、再インストール後のこのアプリ用index・driver許可の継続はUNKNOWN。TPM切替・Clear後のOS再準備を、そのままアプリ信頼継続と解釈しない（S11）。すべてが必ずCounterを消去する／必ず保持する、という結論は出さない。

## C–D. 非管理者機能と実機証拠

既存結果 `docs/cdk-readonly-tpm-device-info-live-results-2026-11-08.json:6`、`:31`、`:100` を照合。実際のAPI名は`Tbsi_GetDeviceInfo`（`Tbsip_GetDeviceInfo`ではない）。過去観測UTC 2026-11-08T06:27:38.163Z、非昇格token、1回、戻り値0/TBS_SUCCESS、TPM2.0。現行HelperのSHA-256も過去記録と一致した。

`scripts/windows/tpm_device_info_readonly.ps1:28`–`:42` は16byte/version入力と単一version APIだけ。予約fieldを装置固有ID・Counter値として使わない。TPM ready、NV読取・更新権限はUNKNOWN。今回はWindows起動0、TPM API0、NV操作0。既知versionの再取得を避け、承認済み専用indexと認可がない状態でNVの広範探索・認証試行はしない。サンドボックス外実行も行っていない。

## E. 攻撃別評価

VERIFIEDは下記のMock範囲に限定する。TPM実機防御の実証ではない。

|攻撃|評価|証拠と範囲|
|---|---|---|
|A: Registryのみ|VERIFIED|隔離Mockで検出。実TPM防御は未検証。 `tests/mock_rollback_guard.rs:141`。条件：独立Counterと対応する認証済み状態拘束が必要。|
|B: Checkpointのみ|VERIFIED|隔離Mockで不一致検出。実TPM防御は未検証。 `tests/mock_rollback_guard.rs:149`。条件：同上。|
|C: Registry＋Checkpoint|PARTIAL|最新の親プロセスMock Anchorを保持した場合だけ検出。 `tests/mock_rollback_guard.rs:157`。条件：TPM値・履歴hash・commitの結合と更新認可が必要。|
|D: Mock Anchorを含む同時復元|NOT PROTECTED|古いAnchorと古いデータが一致すると通る。 `tests/mock_rollback_guard.rs:262`。条件：同じ復元対象外に、認証済みで単調な基準が必要。|
|E: Windows保存データ復元|UNKNOWN|実際のWindows復元実験は未実施。現行Mockに永続独立性なし。 `examples/support/mock_rollback_guard.rs:21`。条件：TPM状態が復元されないこと及び紐付けの証明が必要。|
|F: WSLディスク全体復元|UNKNOWN|実ディスク復元未実施。親メモリ保持の局所テストと区別。 `tests/mock_rollback_guard.rs:413`。条件：物理TPM等の基準保持、起動経路の強制、host helper認証が必要。|
|G: TPM Clear・交換|UNKNOWN|禁止操作につき未実施。継続利用・自動回復を保証しない。 `S6; S10; S11`。条件：Counter消失・装置変更を拒否し、別経路の承認済み再登録が必要。|
|H: 同一ユーザーによる改ざん|NOT PROTECTED|保持Anchorは一部改ざんを検出するが、legacy呼出しと自己承認を防げない。 `tests/mock_rollback_guard.rs:362; tests/mock_rollback_guard.rs:381`。条件：更新主体・実行コード・commit証明の保護が必要。|
|I: 管理者による改ざん|NOT PROTECTED|現行設計で管理者耐性なし。実機攻撃実験はしない。 `examples/support/persistent_mock_registry.rs:373`。条件：OS/Helper差替え・Clear・認証済み読取結果偽装を含む脅威。外部独立観測も検討。|

## 既存実装との接続・追加要件

- 再利用：Registry snapshotとCheckpoint照合 `examples/support/persistent_mock_registry.rs:240`、明示復旧`:317`、同じsnapshotをguardへ渡す`:385`、Verifier復元 `examples/support/offline_source_verifier.rs:37`。保存・拒否監査の既存経路は変更しない。
- Mock Anchorは親メモリのgeneration＋履歴digest `examples/support/mock_rollback_guard.rs:17`–`:65`。実機永続Anchorではない。失効状態も履歴に依存。
- 未実装：認可されたNV index、read-only Counter reader、Counter更新主体、TPM/indexとの信頼継続、状態hashとの認証済み拘束、クラッシュ時commit手順、Clear/交換の承認付き復旧。
- `persistent_mock_registry.rs:382` の旧経路はguardなし。`tests/mock_rollback_guard.rs:362` の迂回、`:381` の不正extension自己承認は未解決。Counterを置くだけでは同一revisionの履歴改ざん・任意再登録・呼出し迂回を防げない。

設計候補（未実装）：indexの属性/Nameと信頼ドメイン、Counter値、Registry revision、履歴hash、失効状態を認証されたcommitとして結合する。Counter進行とディスク確定の間の停止は未完了扱いでconsumer拒否。値の飛びを自動追随しない。欠損・device変更・復旧根拠なしはfail-closedとし、ローカル古いバックアップだけで信頼を再登録しない。これ自体の権限・永続性・改ざん耐性は追加設計と実証が必要。

## F. オフライン検証

実行：`PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_tpm_device_info_readonly.py --output /tmp/nv-contract-regression.json`。既存479件成功・0失敗。今回新規テスト0件。前フェーズの34件も今回にとっては既存テストであり、新規として数えない。

Linux seccompでsocket/connect/bind/listen/accept及びio_uringを拒否しIPv4/IPv6/Unix EPERMを検証。匿名Unix socketpairはローカルIPC用に限定。Cargoはoffline/locked。TPM呼出し0。既存のロールバック、Anchor喪失、迂回、認可拒否・API失敗・異常終了・監査失敗を再利用。新しいMockを増やして未検証の実機耐性を成功扱いしない。公開資料閲覧はこの遮断テストプロセスとは別で、DevNet通信ではない。

## G. ファイルと保全

新規は本Markdownと対応 `cdk-readonly-tpm-nv-counter-contract-results-2026-11-08.json` の2件のみ。既存379ファイルの開始時SHA-256と終了時を照合し変更0。未コミット変更は保持。サービス操作0、設定変更0、実データ変更0、commit/push0。テストの一時fixture・ビルド成果物は本番データと区別する。稼働中サービスの状態照会もせず、操作をしていないことを保全範囲とする。

## H–I. 残存リスク・採用比較

|候補|安全性と限界|実装難易度|追加費用|採用判断|
|---|---|---|---|---|
|TPM NV Counter＋認証済み状態拘束|ディスクと独立した単調性の候補。認可、削除防止、読取経路、commit・復旧は未証明|高|既存TPMあり。固有のクラウド従量料金不要。開発・管理費未確定|設計候補。現時点採用不可|
|TPM保護鍵＋ローカル署名記録|過去の正しい署名を再生可能。最新性の別基準が必要|中～高|既存機器利用の候補、開発費未確定|単独では不足|
|Windows別ファイル／DPAPI|分離・暗号化だけではhost復元や単調性を保証しない|低～中|外部サービスなしの候補|単独では不足|
|外部の信頼済み単調Anchor|PC全体の復元領域から分離可能。ただし認証、管理分離、可用性が条件|中～高|提供者・無料枠・料金UNKNOWN|代替設計候補。未登録・未接続|

TPM Counterは独立Anchorの候補であり、採用可能と証明した状態ではない。TPM APIの存在・署名・SHA-256・version成功のいずれも最新状態を単独で保証しない。本番取得元認証もUNVERIFIEDのまま。

## J. 次の最小作業

まずNV index認可の設計票とcommit/復旧プロトコルをオフラインで作成する（概算4～8時間、実測ではない）。Windows11でowner秘密情報取得や設定変更に頼らない正式なprovisioning方法、管理主体、read/write/delete認可とドライバ許可、Clear・交換・失効手順を未確定項目として列挙する。次にCounter差分・値の飛び・TPM消失・同一revision異履歴のオフライン契約テストを最小追加する。

NV作成・更新等の将来の実機検証は別承認と隔離対象の確保が必要。今回は実行・承認要求を行わない。実装・運用を許可するにはguard迂回排除、真正な取得元認証、consumerの強制経路及び独立した復旧基準も必要。NV Counterだけの追加で本番接続を許可しない。

## 公式出典（確認日すべて2026-11-08）

公開Microsoft/TCG資料のみ閲覧。main branchは可変のため恒久version証拠ではなく、実機観測とも区別する。TCGは以前のdraft依存を避けPublished Rev1.83を参照。

- S1: [Windows 8 / Windows Server 2012 and later](https://learn.microsoft.com/en-us/windows/win32/tbs/using-tbs)。標準ユーザーもTBSへ接続可能。個別NV認可とは別。

- S2: [TPM 2.0 allowed commands; Windows 10 1809 and later](https://learn.microsoft.com/en-us/windows/win32/tbs/command-blocking)。現行世代ではdriverが許可commandを固定。OS更新で将来も不変とは保証しない。

- S3: [Syntax / Return value](https://learn.microsoft.com/en-us/windows/win32/api/tbs/nf-tbs-tbsip_submit_command)。TPM commandの転送API。TBS成功でもTPM応答コードは失敗し得る。

- S4: [Syntax / Parameters / Return value](https://learn.microsoft.com/en-us/windows/win32/api/tbs/nf-tbs-tbsi_getdeviceinfo)。バージョン取得API。NV権限・準備状態を証明しない。

- S5: [About the TPM owner password; Windows 11 applicability](https://learn.microsoft.com/en-us/windows/security/hardware-security/tpm/change-the-tpm-owner-password)。Windows 10 1607以降の既定ではowner passwordを保持しない。保存設定変更は非推奨。今回照会・変更しない。

- S6: [Published Rev 1.83 (2024-01-25), NV description printed pp460–462 / PDF pp474–476; §31.3 pp463–464; §31.8 p480; §24.6 TPM2_Clear](https://trustedcomputinggroup.org/wp-content/uploads/TPM-2.0-1.83-Part-3-Commands-Code.pdf)。NV読書きはindex属性・認可に依存。Counterは8byte、Increment専用。ORDERLYの異常停止では値が飛び得る。owner作成indexはClearで削除。TPMのUSER roleはWindows一般ユーザーを意味しない。

- S7: [NvReadWriteWithOwnerAuth, lines75–84,124–136,167–175; copyright2013](https://raw.githubusercontent.com/microsoft/TSS.MSR/main/TSS.NET/Samples/NV%20(Windows)/Program.cs)。管理者で準備後に標準ユーザーで認可付き読取するordinary NVのサンプル。Counter実装・Windows11実機対応の証拠ではない。削除・作成・書込・認証情報取得を含み実行禁止。

- S8: [TPM2_NV_Read, lines29–45](https://raw.githubusercontent.com/microsoft/ms-tpm-20-ref/main/TPMCmd/tpm/src/command/NVStorage/NV_Read.c)。read authorization、lock、未初期化、範囲の検査。

- S9: [TPM2_NV_Increment, lines20–44](https://raw.githubusercontent.com/microsoft/ms-tpm-20-ref/main/TPMCmd/tpm/src/command/NVStorage/NV_Increment.c)。write authorizationとCounter型を検査。初回値は既存最大値に依存し、アプリrevisionと同一とは限らない。

- S10: [TPM2_Clear, lines28–51,61–67](https://raw.githubusercontent.com/microsoft/ms-tpm-20-ref/main/TPMCmd/tpm/src/command/Hierarchy/Clear.c)。hierarchy状態変更とowner index除去。Clear・再作成を通常復旧として自動承認しない。

- S11: [About TPM initialization and ownership; Systems with multiple TPMs; Clear all the keys](https://learn.microsoft.com/en-us/windows/security/hardware-security/tpm/initialize-and-configure-ownership-of-the-tpm)。Windowsが初期化を管理し、Clear後は再初期化。TPM切替・再インストールを透過的な継続保証と扱わない。


## 追加検証：Counter＋履歴digestのオフラインMock（2026-11-08）

### 判定：PARTIAL

今回の明示依頼によりMock検証だけを追加した。TPM NV実装の保留と外部Anchor方式選定は変更しない。本番利用は引き続き禁止。`production_use_allowed=false`。前節の「新規実装なし・2ファイルのみ」は前回調査時点の記録であり、今回の追加は下記のとおり。

### 実装と再利用

- `examples/support/mock_nv_counter_anchor.rs:35`：合成Counter、保持されたbinding(counter/generation/digest)、pending更新意図。Counterにdigestを安全に保持する能力があると仮定せず、**別の信頼済みbinding/journal oracleを親メモリで模擬している**。
- 同ファイル`:77`：既存Registryの検証済みeventsを読み、一件の履歴延長と既存prefixのdigestを確認してprepare。`:105`：一度だけincrement。`:114`：candidateの一致を確認してfinish。Counter値とRegistry revisionは別。
- 同ファイル`:128`：明示復旧。Counter未更新＋旧Registry一致ならabort。Counter更新済み＋candidate一致なら完了。それ以外は拒否し、Counterを復旧時に勝手に増やさない。
- 同ファイル`:142`：既存`Registry::run_with_guard`を再利用し、同一loaded snapshotを検査してから既存Verifier／解析consumerへ渡す。解析ロジック、Registry、Checkpoint、旧MockAnchor、公開APIは変更していない。
- 元MockAnchorと同じ型付き`Event[]`のserde JSON＋SHA-256形式を使う。Registryのsnapshotファイル全体のhashとは区別する。自己申告hash一致を本番認証とは扱わない。

### クラッシュ・復旧の範囲

ローカルRegistry更新後、prepare前もdigest不一致で拒否。prepare後およびincrement後はpendingがある限りconsumerを拒否。明示復旧は保持された更新意図と一致するときだけ許可する。candidate保存済み・Counter未更新なら自動再実行せず拒否する。再起動はRegistryオブジェクトを閉じて再openするシミュレーションであり、信頼済みCounter/binding/journalの親メモリを保持している。電源断・OS再起動・本物のTPM永続性、disk fsync境界は今回の新規Mockでは実証していない。実際の強制終了は新規Mockでは行わず、既存479件中の隔離プロセス試験を再利用した。

### 攻撃別の結果

|ケース|結果|条件・限界|
|---|---|---|
|Counter巻き戻し・飛び値|Mockで検出|最新bindingを別途保持|
|digest改ざん・再hash済み履歴改ざん・偽prefix|Mockで検出|最新の信頼済みdigest/journalを保持|
|Counter/digest不一致・不正Registry/Checkpoint|拒否|consumerに渡さない|
|Registry＋Checkpoint同時巻き戻し|Mockで検出|Counter＋bindingを復元対象外で保持|
|Anchor全体も同時に巻き戻し|**NOT PROTECTED**|Counter/binding/journalまで古く戻すと区別不能|
|古い状態から新規登録し直す|**NOT PROTECTED**|登録管理の真正性がないため回避可能|
|本物のTPM Clear・交換・管理者攻撃|**UNKNOWN**|今回一切実行していない|

### テスト結果

新規実行方法：`PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_mock_nv_counter_anchor.py --output <未存在の一時JSON>`。
既存実行方法：`PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_tpm_device_info_readonly.py --output <別の未存在JSON>`。

- 新規：**25件成功・0件失敗・0件skip**。うち2件は「防御不能を確認するassertion」であり、防御成功件数に含めない。
- 既存：**479件成功・0件失敗**。子プロセス用driverのignored表示は計3件で、親テストからの隔離実行用。新規25件と合わせてテストassertionは504件成功。
- 初回新規試行は19成功・3失敗。原因はテスト側が破損後のRegistry openをunwrapしていたことと、再登録のassertion内で同じRegistry lockを重複保持していたこと。テストのhandle管理を修正し、安全条件を緩和せず1回再実行して全件成功。追加の再試行はしていない。
- 新規に再hash改ざん・偽prefix・pending candidate改ざんも追加して最終25件。seccompによるsocket/connect等・io_uring遮断を確認。Cargoはoffline/locked。Windows/TPM/DevNet通信・サービス操作0。

### 追加・変更ファイルと保全

新規はMock実装、Rustテスト、オフラインrunnerの3ファイル。既存報告書は本Markdownと対応JSONの2ファイルだけ更新し、前回記録を保持して追記した。新しい重複報告書は作成していない。他の既存ファイル・未コミット変更・本番設定・実データは保全。Notion/GitHubへの書き込みなし。

### 実TPMとの違い・次の最小作業

このCounterは0開始・1増加の合成モデル。本物の初期値・ORDERLYによる値の飛び・認可・rate limit・耐久性・TPM identityを実装していない。MockのdigestとpendingはTPM NV Counterが提供する機能ではなく、**未実装の独立した信頼基点**の代役である。親メモリ喪失時の復元・保護、管理操作の認証、Anchor監査の永続性、guard迂回排除も未証明。

次は、独立保護するbinding/journalの保存・復旧契約を定義して、オフラインのプロセス境界fixtureへ進める（概算4～8時間、実測ではない）。全信頼基点を同時復元する場合の限界は維持する。実TPM操作・クラウド構築・本番接続は含めない。


## 追加検証：binding・更新意図の永続化とプロセス境界（2026-11-08）

### A. 総合判定：PARTIAL

Mockの永続化・再読込・明示復旧を実装し、既存504件を維持した。**独立した信頼基点は確保できていない。** `production_use_allowed=false`。過去節の実装なし／memory-onlyという記述は当時の記録として保持し、今回の追加範囲を以下に記す。外部Anchor選定や実TPM開発保留は変更しない。

### B. 永続化・復旧契約

`examples/support/persistent_mock_nv_counter.rs` を追加。保存形式はversion、固定Mock scope、production=false、保存sequence、previous_digest、Counter/binding/pendingを含む型付きJSON。未知field・不正な型・不正digest・不可能なpending遷移は拒否。入力1MiB以内、canonical JSONのみ確定する。保存sequence、Registry event generation、Registry revision、Counterを混同しない。

1. **認可の前提**：read/load/saveには、テスト親プロセスが復元対象外として保持する期待Snapshot digestを指定する。自己申告hash、ディスクのhashを読み直した値、previous_digestだけで認可しない。期待digestはテスト用の信頼oracleであり、本番認証ではない。
2. **安全保存**：既存 `persistent_mock_registry.rs` のStoreをcrate内部で共有する。専用private directory、file owner/mode/nlink、nofollow、inode整合性、lockを維持。新規一時file→部分write→file fsync→内容照合→atomic rename→directory fsync。既存の安全処理を複製していない。
3. **状態管理**：旧digest一致をCAS条件としsequenceは1増加。モデル遷移はcommitted→prepared→incremented→committed、または未incrementのprepared→abortだけを許す。旧モデルを新sequenceで包む、同じ完了状態の再保存、pending差し替え、Counterの飛び・巻き戻しは拒否。
4. **Registryとの関係**：Registry更新済みだがAnchor未確定の間は既存guardで拒否する。保存先とRegistryに共通transactionがあるとは扱わない。Registry/Checkpointの検証と同一snapshot guardを再利用する。
5. **復旧**：stageが残れば通常load/saveを拒否。`recover_stage`はcommitted fileが親の承認済み旧/新digestと一致するときだけstageを削除可能。Counter/pendingの明示復旧は前フェーズのmodelを再利用。未increment＋旧Registry一致はabort、increment済み＋正しいcandidate一致は完了、それ以外は拒否。復旧自体はCounterを増加させない。完了状態を新Snapshotとして保存し、再実行はno_pending_updateとなる。
6. **曖昧な確定**：子を起動する前に親がcandidateの期待digestを保持する。rename後に子が応答せず終了した場合、親が事前保持したcandidateを明示承認して照合する。ディスクを見て都合のよいhashを採用しない。初期化中にcommitted fileがない等の不明状態も自動登録しない。

### C. プロセス境界・異常終了

`tests/persistent_mock_nv_counter.rs` の専用子テストを別プロセスとして起動。専用一時ディレクトリのみ使用し、SIGKILLは子自身のPIDにだけ送信する。新規の強制終了は**7回**。temp作成直後、部分write、fsync前、rename直前、rename直後、directory fsync後、incremented Snapshotのrename後・応答前を確認した。

- 正常保存は別プロセスで再読込し、合成データだけを既存consumerへ渡せた。
- 不完全stageは通常利用を拒否し、旧committed bytesを保全した。許可されたstage復旧後も、Registryとの不一致・pendingがあればconsumerを呼ばない。
- incremented pendingを永続保存→子終了→別子で再読込・明示完了・保存→さらに別子で復旧再実行拒否、という境界を検証した。
- 古いディスク、更新意図の改ざん、Registry＋Checkpoint同時復元は、最新の親digestを保持している場合に拒否。新版sequenceによる旧モデルの包み直しも拒否した。

これは**プロセス終了**の試験であり、電源断、ストレージcontroller障害、Windows/WSL再起動、TPM永続性の実証ではない。rename後からdirectory fsyncまでのpower-loss保証はUNKNOWN。

### D. 最終テスト結果

実行：`PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_persistent_mock_nv_counter.py --output <未存在の一時JSON>`。

|対象|成功|失敗|skip/ignored|
|---|---:|---:|---:|
|新規永続化/プロセス試験|24|0|1|
|既存Mock Counter 25＋既存479|504|0|3|
|合計|528|0|4|

new ignored 1は親テストから明示起動する内部process_driver。既存3件も子プロセスdriverのignored表示であり、通常の成功件数には含めない。新規1件と既存2件は防御不能を確認するassertionで、防御成功数とは区別する。

初回は新規21成功・既存504成功。レビューで旧モデルを新版sequenceで包む経路を見つけ、状態遷移graphを強制して3件を追加し、全件を再検証した。両実行ともテスト失敗0。最終件数だけを累積し、二重加算していない。

Linux seccompでsocket/connect/bind/listen/accept、io_uringを拒否し、EPERM probeで遮断を確認。子プロセスへ継承。Cargoはoffline/locked。匿名Unix socketpairはlocal IPC用。外部接続・実TPM操作・DevNet通信0。

### E. 防御範囲

|分類|結果|
|---|---|
|A：Mockで検出|Counter不一致・飛び値、不正digest/pending、旧更新意図、不正な状態遷移|
|B：プロセス再起動後も検出|最新期待digestを親が保持する条件で、Anchor disk/Registry/Checkpointの巻き戻し・改ざん|
|C：独立基点なしでは検出不能|全Snapshotと親digestを同時に復元すると通る。新規LIMITATIONテストで確認。親喪失時の再登録、checker改変も防御していない|
|D：実TPM検証が必要|NV認可、初期値/ORDERLY、device identity、Clear/交換、実耐久性・永続性・管理認証。すべてUNKNOWN|

### F–G. ファイル・既存機能への影響

新規：`examples/support/persistent_mock_nv_counter.rs`、`tests/persistent_mock_nv_counter.rs`、`scripts/test_persistent_mock_nv_counter.py`。

変更：`examples/support/mock_nv_counter_anchor.rs` にserde traits、厳格な永続状態/遷移検証を追加。`examples/support/persistent_mock_registry.rs` はStoreと必要処理のcrate内部共有及びread/stage確認adapterを追加した。既存publicメソッドのsignatureは変更せず、保存処理の既存動作・Verifier・解析ロジックは維持。既存504件成功で互換性を確認した。

記録は本Markdownと対応JSONへ追記。その他の既存ファイルと未コミット変更は保全。実データ、サービス、本番設定、Windows設定、GitHub/Notionは変更していない。

### H–I. 残課題・本番条件

永続ファイルは同一ユーザーが復元できるので、別directoryやSHA-256 chainだけでは独立基点にならない。今回は親プロセスが最新digestを保持する条件を明示しただけ。親も終了・復元した場合の保護済みdigest復元、真正な登録/更新/失効、監査の独立固定、実TPM/外部Anchor、guard迂回排除、実取得元認証と本番consumer運用は未検証。独立基点と信頼する実行経路の両方を確保し、失敗時consumer拒否と承認済み復旧を実証するまで本番禁止。

### J. 次の最小作業

期待digestの登録・更新・失効を独立した管理主体のAnchorへ委ねる契約を定義し、オフラインtransport Mockで検証する。今回選定済みの外部Anchor方式との境界を設計するが、アカウント作成・外部書込・実TPM操作は行わない。概算4～8時間（実測ではない）。

**結論：今回の環境で独立した信頼基点を確保できたとはいえない。永続化・プロセス境界のMock検証は完了したが、完全な同時ロールバック防止は未達である。**


## 追加検証：外部Anchorの登録・更新・失効・復旧契約（2026-11-08）

### A. 総合判定：PARTIAL

外部Anchorを模擬するAdapterと状態遷移・履歴照合を実装し、オフライン検証を完了した。**独立した信頼基点は実際には確保していない。** 本番接続禁止、`production_use_allowed=false`。前節の親digest保持という仮定を、今回も消去せず明示的に残す。

### B. 実装した契約

`examples/support/mock_external_anchor.rs` を追加。Readerは`ExternalAnchorReader`の期待digest取得・revision照会。管理操作はテスト用の`MockAdmin`を要求する。これはテストコードが自由に生成できる能力であり、実認証・秘密情報・Windows管理者権限ではない。

- AuthorityはRegistry/Checkpoint/local Anchorと別の専用directoryで管理する。ただし同じPC・同じ権限なので**論理分離のみ**。
- 一つのfixture namespaceを登録し、初期local Snapshot（sequence0/Counter0）の期待digestを管理履歴へ登録する。
- 管理revisionは毎イベント1増加。local Snapshot sequence、Registry revision、event generation、Counterとは区別する。全Snapshot bytesを各履歴に結び付けるため、Counter・binding・履歴digest・pending意図が一緒に検証される。
- 状態遷移は未登録→登録、登録→更新準備、準備→確定/中止、登録/準備→失効。失効は終端で、同じAnchorの再登録・復活を認めない。
- 更新準備では期待旧digest、次local sequence、Counter/modelの合法遷移を検証し、update IDを固定。更新中はconsumer拒否。確定は同じupdate IDだけ許可し、request IDの重複や二重確定を拒否する。
- 全管理履歴を再検証する。上限128イベント・1MiB、厳密な型/namespace/revision/ID/履歴prefix。自己申告のhashや新版revisionで旧状態を包むだけでは許可しない。
- 永続化は既存Storeのprivate directory、nofollow、lock、partial staging、fsync、atomic renameを再利用。期待Authority digestはtest parentが保持する。管理履歴そのものに最新性の独立証明能力があるとは扱わない。

### 復旧とconsumerへの接続

local Snapshot保存済み・Authority未確定なら、通常利用を拒否。明示的な`reconcile_for_test`が、local candidateのdigestを準備済み期待値と照合してからAuthorityを確定する。既存modelのpending状態が残る場合は、その後もconsumerを拒否する。Authority確定だけで観測データの利用を許可しない。

Authority保存途中のstageが残った場合は通常利用を拒否。親が障害発生**前**に保持した旧/新の承認済みAuthority digestでcommitted fileを確認できる場合だけstageを除去できる。rename後に応答を失っても、疑わしいファイルのhashを計算して信頼を再登録しない。復旧再実行で二重commitしない。

Adapterから取得した期待digestで既存`PersistentMockCounter::load`を呼び、既存model→同一snapshot Guard→Verifier→既存合成解析consumerへ進む。未登録、失効、更新中、local不一致、Registry不一致はいずれもconsumer false。freshやAnchor一致を実account存在・Tx成功・操作許可とは扱わない。

### C. 一括テスト

実行：`PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_mock_external_anchor.py --output <未存在の一時JSON>`。

|対象|成功|失敗|skip/ignored|
|---|---:|---:|---:|
|新規外部Anchor Mock|28|0|1|
|既存回帰|528|0|4|
|合計|556|0|5|

新規ignoredは親テストから明示起動する専用authority_child、既存4件も内部child driverであり、通常成功数には加算しない。新規1件は全Authority/管理tipまで戻したとき防御不能であることを確認するLIMITATION assertion。既存にも3件の限界確認を含むので、556件を攻撃防御成功件数とは表現しない。

初回は新規テストの所有権エラーE0382でコンパイル失敗し、テストケースは未実行。candidate digestのStringを分岐内でcloneする修正後、一括検証を1回行い全件成功。安全条件の緩和なし。

正常登録・更新・失効、再起動照合、旧revision、旧期待digest、未登録、失効再登録、wrong intent、request重複、二重commit、並列管理、改ざん、再hashしても不正なrevision、失効中のpending、consumer拒否を検証。専用子プロセス3回のSIGKILLを部分write・rename直前・rename直後に実施し、別子による明示reconcileも確認した。既存サービスには触れない。

Linux seccompによるsocket/connect等・io_uring遮断をEPERM probeで確認し、全子へ継承。Cargo offline/locked。実TPM、DevNet、外部Anchor通信は0。

### D–E. 信頼境界の評価

|条件|判定|実証範囲|
|---|---|---|
|A Registry/Checkpointのみ攻撃|VERIFIED|隔離Mock。最新local AnchorとAuthorityが維持される条件|
|B Registry/Checkpoint/local Mock Anchor攻撃|VERIFIED|隔離Mock。別directoryのAuthorityと親tipが維持される条件。別プロセス再読込でも拒否|
|C PC全体の保存領域と管理権限攻撃|NOT PROTECTED|全Authority履歴・親tip・local状態を同時復元すると過去状態が通る。実PC復元攻撃は未実施|

A/BのVERIFIEDは実環境の防御成功ではない。管理tipや管理権限まで攻撃者が戻せるなら、revision・hash chain・署名の有無だけで区別できない。管理情報を改ざんしても最新親tipが保持されれば拒否できるが、tipを含む全体復元やchecker置換は防御しない。

### F–G. 追加・変更と互換性

追加：`examples/support/mock_external_anchor.rs`、`tests/mock_external_anchor.rs`、`scripts/test_mock_external_anchor.py`。
変更：`examples/support/persistent_mock_nv_counter.rs` にcrate内部用の厳密なSnapshot照会adapterを追加。ここで計算するhashは構造検査用であり認証ではなく、管理Authorityによる承認と親tip照合が別途必須。既存publicメソッドのsignature、Registry、Checkpoint、Verifier、consumer解析ロジックは変更していない。既存528件成功で確認した。

結果は本Markdownと対応JSONへ追記し、重複報告書を新設しない。今回以外の未コミット変更・既存データを保持。サービス、Windows/WSL設定、本番設定、GitHub/Notionには変更なし。

### H–I. 未検証事項・本番条件

本物の外部保護領域、管理主体分離、実認証、資格情報失効、信頼できる最新tipの取得、通信のTLS/上限/失敗制御、提供者自身の巻き戻し、親喪失時の安全な再登録、電源断、長期運用は未検証。固定fixture namespaceとMockAdminは本番用ではない。実取得元認証もUNVERIFIED。本番化にはこれらの条件とguard迂回排除、承認済み復旧、実consumer運用の実証が必要。今回は実TPM/クラウドAnchorを作成していない。

### J. 次の最小作業

選定済み外部providerへこの契約を対応付け、bounded transport形式、最小権限のread/write/管理主体、資格失効・復旧ポリシーをオフラインfixtureで検証する。概算6～10時間。アカウント作成、課金契約、外部書込、実TPM操作、本番接続は含めない。

**今回の実装によって、独立した信頼基点は実際に確保できたか：いいえ。Authorityも親tipも同一ホスト上のMockであり、全体復元から独立して保持・認証される最新状態が未確保である。復元領域外の管理主体と、真正で最新の状態を取得できる認証・復旧契約が必要。**
