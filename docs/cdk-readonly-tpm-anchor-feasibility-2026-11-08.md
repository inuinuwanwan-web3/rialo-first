# TPM2.0独立Anchorの実現性・設計調査 — 2026-11-08

## A. 総合判定：PARTIAL

公式仕様の利用経路と制約を確認し、既存407件のオフライン回帰を最後に一括再実行した。全成功/0失敗。今回の新規実装・新規テストは0件で、既存Mockの攻撃再現を再利用。TPM NV Anchorとしての利用可否はUNKNOWN、本番取得元認証UNVERIFIED、production_use_allowed=false。

「TPM2.0がWindowsに認識されている」は前回確認済み。「独立した最新状態を本環境のアプリが安全に管理できる」は未証明。完全なrollback耐性、本番接続可とは判定しない。

## B. TPM利用可能性

|層|分類|根拠/限界|
|---|---|---|
|Windows TPM2.0認識|VERIFIED（前回metadata）|Windows11Pro/Build26300、WSL2/2.7.12.0、Ubuntu24.04.4。PnP Trusted Platform Module2.0 Status OK。今回は再問い合わせしない。|
|TBS一般userアクセス|VERIFIED（公式仕様）|S1にWindows8/Server2012以降のstandard user/admin対応。現在の一般user sessionで成功した意味ではない。|
|TPM2コマンド制限|VERIFIED（公式仕様）|S2でTPM2 allowlist方式、Windows10 1809以降driver固定。registry変更での解除を提案しない。|
|NV read/increment等の掲載|VERIFIED（hardware profile）|S3はWindows8向けmatrix。Includedはアプリ実行許可/owner認可/現driver許可の保証ではない。|
|アプリ専用NV counter作成|UNKNOWN|hierarchy認可、index属性/空き領域、実driver許可、Windows既定provisioningとの共存を確認できていない。|
|実counter read/increment/delete権限|UNKNOWN|NVを作らず、既存NVの列挙/認可情報読取/操作もしていない。|
|CNG/Platform Crypto Provider|VERIFIED API仕様、実利用UNKNOWN|S5/S6のkey-storage経路。一般的なNV counter登録APIとは扱わない。|
|Windowsライブラリfile|VERIFIED存在のみ|今回WSLからtbs.dll/ncrypt.dll/pcpksp.dll/drivers/tpm.sysのis_fileを確認。loaded状態、署名、version、実API成功は未確認。|
|Linux TPM直接利用|UNAVAILABLE（前回可視範囲）|/dev/tpm0、tpmrm0なし。Windows bridge候補の不存在とは別。|

### 公式仕様から分かった新しい条件

1. **TBSへの接続資格とNV操作権限は別**。一般userでTBSを利用する仕様はあるが、すべてのcommandが通るわけではない（S1/S2）。
2. **hardware実装要件とアプリ許可を区別**。S3のNV_DefineSpace/ReadPublic/Read/IncrementはIncluded、NV_Extend/NV_CertifyはOptional。これは現在のWindows11アプリ用allowlistを直接示していない。
3. **Windows adminをowner認可の代わりにしない**。S4は既定provisioningでowner passwordを保持しない説明。adminであれば知り得ると仮定しない。OSManagedAuthLevel変更、TPM clear/reprovisioningは実施/推奨しない。
4. **CNG/PCPはTPM鍵を保護する正式な経路**（S5/S6）。NV状態の最新性は別。保護鍵で署名した旧checkpointも正しい署名を持てる。
5. **DPAPIは機密性/整合性の保護、単調性は別**（S10）。旧暗号文を再利用できる問題を解決するものではない。

今回Windows process/API/TPM commandを新規に起動していない。前回既存Windows tokenがelevatedだったため、その成功を一般user能力へ昇格しない。owner認可やsecretを取り出す照会、TPM provisioning/鍵/NV操作は行わない。公開Q&Aや第三者記事の推測ではなく、下記公式API/driver説明とTCG仕様資料を根拠にした。TCGのRC資料はdraftとして明示し、Windows現行runtime保証に転用しない。

## C. 攻撃別の防御評価

現状の実TPM防御は全て未実証。VERIFIED_MOCKは既存コード/隔離Mockの範囲に限る。

|攻撃|現状|TPM方式の検出条件|未検証/根拠|
|---|---|---|---|
|A. Registryだけ巻き戻し|VERIFIED_MOCK|既存witness照合で拒否できる。TPMがなくても既存テスト範囲で検出。条件：現在witnessが保持されること|Windows/TPM実装の追加効果は未検証。`tests/mock_rollback_guard.rs::registry_only_rollback`|
|B. チェックポイントだけ巻き戻し|VERIFIED_MOCK|既存Registryとの照合で拒否。条件：現在Registryが保持されること|TPM実利用は未検証。`tests/mock_rollback_guard.rs::witness_only_rollback`|
|C. Registryとcheckpointの同時巻き戻し|PARTIAL|ディスク外のTPM最新counterと確実に結合したstate digest/認証証跡があれば検出候補。条件：NV利用認可・identity/epoch固定・最新read経路・同高fork拒否・consumer入口強制|NV provisioning/driver許可/commit protocol未確定。`tests/mock_rollback_guard.rs::simultaneous_rollback_detected_with_retained_anchor`|
|D. WSL内の関連file全復元|NOT_PROTECTED_DURABLY|Windows外部/物理TPM状態が戻らず、復元後も信頼rootが維持される場合の候補。条件：TPMがWSL VHDに含まれないこと、古いhelper/rootへの差替え防止、Anchor喪失を自動bootstrapしない|実VHD復元未実行、物理/firmware/vTPM種別とlifecycle未確定。`Mock anchor memory-only; previous WSL capability report`|
|E. Windows側保存dataも復元|NOT_PROTECTED|TPM NVがdisk imageと独立して保持される条件なら候補。保護鍵/署名だけでは旧記録を拒否できない。条件：TPM reset/recreationを検出、counter+digest結合、trusted helper/consumer|OS再install/reprovision/reset/vTPM snapshot未検証。`S5; tests/mock_rollback_guard.rs::anchor_and_storage_rollback_together_remain_undetectable`|
|F. 同userによる改ざん|NOT_PROTECTED|保護されたNV操作認可とconsumer/bridge/registry更新authorityの分離が必要。条件：任意incrementや偽history承認、検証迂回、auth情報窃取を拒否|nonadmin実行/権限境界未検証。TBS利用可だけでは不足。`tests/mock_rollback_guard.rs::acknowledging_forged_extension_is_not_authentication; legacy_unguarded_path_can_bypass_retained_anchor`|
|G. adminによる改ざん|NOT_PROTECTED|TPMの保護と侵害されたOS/consumerの判断は別。TPM単独で全面耐性を保証できない。条件：clear/undefine/recreate/root差替え/検証迂回に対し外部authorityや管理者外の検証先で拒否|実admin攻撃なし、外部信頼rootなし。`S4/S5; local Mock-only trust model`|

TPMカウンターを減らせなくても、任意incrementによるDoS、同じcounterへ別のstateを結合する偽装、署名済み旧stateのreplay、helper/consumerの検証迂回は別の攻撃になる。TPMは侵害されたWindowsソフトウェアの判断まで自動的に正しくするものではない。adminからの全面保護を求めるなら、管理者の外にある検証先/authorityを検討する。

## D. WSLからの安全な呼出し設計（未実装）

WSL → 明示されたWindows native read-only helper → TBS/CNGという経路は候補。既存のread-only metadata interop成功は前回証拠を再利用する。自由なPowerShell/command/TPM bytesを外部JSONから実行するbridgeは作らない。

将来の能力検査helperは、開始時にtokenを確認し非管理者でなければ止める。allowlistしたversion/device/provider情報のみを返し、API失敗をUNKNOWNとして構造化する。Tbsip_Submit_Commandのような汎用command実行入口、CreatePersistedKey/FinalizeKey/DeleteKey、TPM NV_DefineSpace/Increment/Write/Clear等を露出しない。

Tbsi_GetDeviceInfo、TBS context作成/close、CNG provider open/free等がread-only能力確認の候補。ただしprovider/context初期化とTPM provisioningは異なる概念で、実施する関数・副作用・nonadmin要件を事前レビューする。今回実API呼出しはせず、標準user sessionの作成やWindows設定変更も行わない。

### TPM NV Anchorの必要設計条件

- 信頼登録：device/issuer識別、index public Name/type/属性/policy、provisioning epoch、Registry ID、counterとstate hashの結合方式を承認したtrust契約で固定。index番号だけを信頼しない。
- 更新：stateの準備/監査とNV更新は別resourceであり一つのatomic renameにはならない。counter先行/ディスク先行/commit中断の全ケースを定義し、どちらか不確定ならconsumerを止める。
- 照合：現在counterとの一致だけで許可せず、同じcounterに別historyを結び付けられない証跡/保護digestを必要とする。digestを通常diskの自己申告hashだけで済ませない。
- 復旧：counterの増分・gap・NV未初期化・missing/changed identity・reset/clear・index再作成・OS再installを成功/新規bootstrapへ自動変換しない。NV属性や異常終了でのcounter挙動も契約化し、無条件に+1だけを想定しない。
- 認可：read/increment/deleteのauthorityを分け、任意更新・失効取消・root差替えを拒否。owner auth、user/admin group、TBS command permissionは別々に確認。
- consumer：既存Registry `run_with_guard`へ同一Snapshotに対する証拠を結合。旧Registry::run等の非Guard入口の迂回を本番前に閉じる。
- 監査：検証結果/固定拒否理由・epoch・counter・state digestを記録し、secretやowner authは記録しない。監査不能やTPM不明ならfail-closed。

この設計はWindowsが提供する特定のatomic NV/署名protocolを確認したものではない。必要条件を整理した案であり、公式provisioning/permission/証跡方式が未確定のため実adapterは作らない。

## E. 実現方式比較

|方式|検出能力/独立性|権限・費用|難度・運用|Windows再install|TPM reset|WSL復元|
|---|---|---|---|---|---|---|
|TPM NV Counter|独立NVによる高さ比較は候補。同高state改変はcounterだけで検出不可、保護digest/証拠bindingが別途必要。物理/firmware TPMがdisk rollback範囲外にある前提。vTPM snapshotは別評価|TBS一般userアクセスは公式仕様で確認。NV作成/read/increment/delete認可とdriver許可はUNKNOWN。Windows API既存、追加hardware不要かは未確定。bridge/TSS導入・開発保守は必要候補|高、Windows固有provisioning契約不足。index/Name/type/epoch、authorizer、NV容量/書込制限/異常終了、reset時停止|NV保持/再provisioning/認可喪失を実証していない。自動再登録禁止|counter継続性を前提にしない。欠落/変化なら停止し独立authorityで再承認|TPMが戻らずtrust root/正しいhelperを保持する場合に検出候補。実証なし|
|TPM保護鍵＋外部状態記録|署名はissuer/内容を結合しても旧署名を拒否しない。外部最新head/nonce/sequenceが必要。最新stateの独立性は外部記録側が担う。保護鍵だけでは成立しない|CNG/PCPは公式key API。実鍵登録/利用policy・標準user動作は未検証。今回鍵操作禁止。公開TSSはMIT。外部保存/発行運用費はUNKNOWN|高、鍵/信頼root/最新性/記録authority契約が必要。canonical format、公開root、失効、鍵喪失、replay拒否、外部記録障害|key blob/metadata/認可・再provisioningの影響を要検証|鍵利用不能/identity変更時は拒否。旧署名の再利用も別途拒否|外部の最新記録が保たれ認証取得できれば候補|
|Windows側の独立Anchor|WSL VHDだけの復元への保存範囲分離候補。Windows dataも戻せる攻撃には通常fileだけで不足。別directoryではなく別owner/authority/rollback範囲が必要|NTFS ACL/別user broker等は未構成。前回Windows tokenは既存admin。既存diskは候補、権限分離/運用/容量の費用は別|保存は低、実保護とatomicityは中〜高。owner/ACL、Windows atomic commit、backup/reset/監査、入口強制|保護file/権限/backup復元の影響があり保持保証なし|TPMを使わなければ直接依存なし。ただしrollback防止も自動成立しない|Windows側stateが戻らず正しく読めれば候補、未実証|
|外部サービスAnchor|別管理主体が最新headを保持しfreshに認証取得できれば全PC旧stateとの不一致を検出候補。PC/WSL/Windows backupと異なる管理・復旧範囲が条件|clientは標準user構成候補、サービス登録/認証/権限は未選定。無料可否UNKNOWN。今回は登録/通信なし|高、authority/CAS/失効/freshness契約次第。稼働/保持/最新head配布、credential、外部authorityのrollbackと侵害、fail-closed|外部stateは残り得るがclient identityを安全に復旧する契約が必要|TPM認証依存時はclient再承認、外部の過去失効を消さない|外部最新headの認証取得ができれば候補、実サービス未検証|

S8/S9のMicrosoft TSS.MSRは公開/MITで参照候補だが、driver/owner認可を回避する仕組みではない。今回はダウンロード/導入/サンプル実行なし。追加ソフトの使用料がないことと、導入・ハード・保守・外部サービスが無料であることは別。

判断：ローカル完結案はNV counterを**条件付き候補**として残す。ただし今すぐ本番用counterを実装できるとは判定しない。全Windows復元・admin攻撃までの防御が必要なら、別管理主体の外部最新Anchorを依然として優先候補とするが、サービス登録/接続は未実施で利用可能性もUNKNOWN。

## F. 既存テスト結果

調査後に1回、既存runnerを無変更で実行：

```bash
PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_mock_rollback_guard.py --output <未存在の一時JSON>
```

Linux seccompのsocket/connect/bind/listen/accept/accept4/io_uring拒否を全子へ継承、IPv4/IPv6/Unix拒否probeを確認。Cargo --offline --locked。匿名Unix socketpairのローカルIPCだけを許可。

|対象|成功|失敗|
|---|---:|---:|
|既存Mock Guard|27|0|
|既存回帰|380|0|
|計|407|0|

新規テスト0件。既存Mockの同時rollback/Anchor喪失/再登録/旧API迂回/偽revision/失効復活/異常終了テストを再利用。検出不能の再現も含むため、全成功をTPM実機の防御成立として扱わない。isolated childの停止試験は既存件数に含み、ignored補助driverは成功数へ加算しない。稼働サービス/PCを再起動しない。

## G. 追加・変更

本Markdownと対応JSONだけを追加。既存Registry/Verifier/Mock Anchor/consumer/全test runner/依存関係/過去報告を変更しない。開始時362ファイルのhash一致を確認、未commit変更を維持。

前回の環境証拠：`docs/cdk-readonly-windows-wsl-independent-anchor-2026-11-08.md`と対応JSON。現コード根拠：`examples/support/persistent_mock_registry.rs:69` 状態遷移、`:240` load照合、`:317` 明示recover、`:385` 同一Snapshot Guard接続。`examples/support/mock_rollback_guard.rs:28` は模擬capture、`:48` は実認証でない明示advance。

検証安全条件：TPM初期化/clear/NV書込/鍵作成削除/署名/秘密鍵利用/Windows設定/管理者取得/新Windowsprocess/外部サービス登録/DevNet/本番Agent/AGP/Telegram/Latch/サービス再起動/commit/push/Notion操作は0件。公開資料の閲覧は行ったため、作業全体のHTTP0とは報告しない。

## H. 本番までの残作業

1. Windows11の実driver/firmwareで許されるアプリNV作成・操作方式、hierarchy認可の正規取得/管理主体、既定Windows provisioningとの共存を公式/OEM資料で確認。
2. 非管理者read-only helper能力確認、実TPM種別・context/provider/APIの使用可否と非secretの失敗コード取得。
3. NV identity/epoch・counterとdigest結合・複数resource commit/異常終了・reset/再install復旧を設計し、まずオフライン否定試験を作る。
4. 強制Guard入口、認証された更新/失効、外部audit/最新root・本番RPC取得元認証/実consumer契約を確定。
5. 必要なNV/鍵/外部接続の実資格化は、今回の禁止を解除する別タスク・明示承認後のみ。今回は申請/実行しない。

## I. 次の最小作業と概算

次の最小実装候補は**非管理者限定のWindows read-only capability helper**。device/version/context/providerの非secret情報と権限失敗だけを返し、一般TPM command実行/鍵/NV操作を含めない。関数と副作用レビュー＋オフラインfixtureは0.5〜1人日、実標準user確認の準備を含め1〜2人日程度の目安。標準user session/公式NV契約が得られなければUNKNOWNで停止する。

並行してWindows NV provisioningに関する公式/OEM契約を確認する。回答待ちは見積り外。契約後のcounter/state binding・commit/recoveryオフライン設計/否定試験は1〜2人日目安。実NV adapter/本番資格化は権限・方式未確定のため総工数UNKNOWN。

**結論：TPM利用の正式経路と一般user向けTBS仕様は確認できた。だが、このPCでアプリ専用NV counterを安全に運用できるかはUNKNOWN。独立Anchor未確保、本番接続不可、production_use_allowed=false。**

## 公式資料（確認日2026-11-08）

- **S1** [Windows8/Server2012 and later access](https://learn.microsoft.com/en-us/windows/win32/tbs/using-tbs)：TBSは一般user/adminのアクセスを許可する仕様。contextアクセスと各TPM command/NV認可の成功は別。
- **S2** [TPM2 allowlist; Windows10 1809 and later](https://learn.microsoft.com/en-us/windows/win32/tbs/command-blocking)：TPM2はallowed-command方式。1809以降はdriver内で固定されregistry変更による操作不可。実driverの許可結果は未照会。
- **S3** [Requirements Matrix / Non-volatile Storage](https://learn.microsoft.com/en-us/windows-hardware/test/hlk/testref/tpm-v20-command-and-signal-profile)：Windows8向けhardware profileでNV_DefineSpace/ReadPublic/Read/IncrementはIncluded。NV_Extend/NV_CertifyはOptional。現Windows11アプリへの許可を証明する表ではない。
- **S4** [About the TPM owner password](https://learn.microsoft.com/en-us/windows/security/hardware-security/tpm/change-the-tpm-owner-password)：1607以降のWindows provisioningではowner passwordをrandomにして保持しない説明。保持設定変更は公式にも非推奨。現在の実機設定/認可は未読取。
- **S5** [TPM Overview; Platform Crypto Provider](https://learn.microsoft.com/en-us/windows/security/hardware-security/tpm/how-windows-uses-the-tpm)：CNG/PCPはTPM保護鍵の公式経路。OS再インストール時は再provisioningが必要な場合あり。署名が状態の最新性を自動証明するとは書かれていない。
- **S6** [pszProviderName / MS_PLATFORM_CRYPTO_PROVIDER](https://learn.microsoft.com/en-us/windows/win32/api/ncrypt/nf-ncrypt-ncryptopenstorageprovider)：Microsoft Platform Crypto Providerを開く公式key-storage API。今回は呼出しなし。汎用NV counter作成APIとしては扱わない。
- **S7** [NV Index types / Counter (search-indexed excerpt)](https://trustedcomputinggroup.org/wp-content/uploads/Trusted-Platform-Module-2.0-Library-Part-1_Architecture-V185-RC2_10July2025.pdf)：TCG仕様資料でNV counterは64bit、NV_Incrementで変更する説明。RC2資料として扱い、Windows現行実装/使用許可は別。
- **S8** [TPM software stack / ecosystem](https://github.com/microsoft/TSS.MSR)：Microsoft Researchの公開TPM stack。参照候補でありWindowsアプリ専用NV provisioningの保証ではない。インストールなし。
- **S9** [MIT License](https://github.com/microsoft/TSS.MSR/blob/main/LICENSE)：ライブラリのMIT利用許諾を確認。ハード/導入保守費/サービス費まで無料と認定しない。
- **S10** [Description / scope](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata)：user/machine scopeの暗号化保護。旧暗号文replayと最新性の検証は別（前回閲覧済み仕様を再利用）。
- **S11** [Command-line interop](https://learn.microsoft.com/en-us/windows/dev-environment/wsl-interop)：WSLからWindows executableを起動できる経路。前回metadata成功は既存elevated tokenであり、今回は再起動せず結果再利用。
