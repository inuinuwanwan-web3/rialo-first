# Windows TPM Helper：非昇格セッション実機検証 — 2026-11-08

## A. 総合判定：PARTIAL

**既存Helperの非昇格実行は成功。** 既存Explorer desktopに起動を依頼し、未変更HelperのAdministrator-role判定がfalse、status=observed/reason=metadata_only、対象DLL export2件がtrueというJSONを取得した。

PowerShell構文、C#compile、実Windows DLLのPE metadata読取、JSON形式/鮮度の正常経路が実機で確認できた。対してruntime TPM状態・NV counter認可・独立AnchorはUNKNOWN。production_use_allowed=false、本番取得元UNVERIFIEDを維持。

既存445件のオフライン回帰は再実行し全成功/0失敗。新規offline test/本番実装は0件。既存codeは変更せず、Markdown/JSONだけを新規保存する。

## B. Windows Helper実行結果

|項目|結果|証拠範囲|
|---|---|---|
|通常の非昇格経路|VERIFIED|既存Explorer desktopのApplication経由で既存PowerShell/Helperを起動。token_elevated=false|
|PowerShell構文|PASS|Parser.ParseInputでsyntax_valid=true|
|C#compile|PASS（正常経路）|非昇格branchでAdd-Typeが完了し、その型のExistsを実行した結果、両exportがtrue|
|PE parser|PASS（実DLL2件）|固定System32 tbs.dll/ncrypt.dllをデータとして読み、対象export名を検出。malformed PE全分岐のnative試験ではない|
|JSON生成・WSL側検証|PASS|strict schema/時刻/鮮度を通りmetadata_only。counter/authentication成功へは昇格しない|
|Helper変更|0件|前後SHA-256一致。admin guardを削除/書換えず実行|

実機観測UTC：2026-11-08T04:20:31.975Z。取得直後の明示テスト用max-age=7000msで評価した。これは本番SLOではなく、保存された古い成功判定を将来のfreshとして再利用してよいという意味でもない。

取得した主要JSON：

```json
{
  "token_elevated": false,
  "status": "observed",
  "reason": "metadata_only",
  "tpm_recognition": "UNKNOWN",
  "tpm_ready": "UNKNOWN",
  "reset_state": "UNKNOWN",
  "api_exports": {
    "Tbsi_GetDeviceInfo": true,
    "NCryptOpenStorageProvider": true
  }
}
```

### 非昇格の意味と検証手順

WSLから直接起動したWindows controllerは、前回同様に既存elevated tokenを継承した。ここで権限を操作せず、Microsoftの既存Explorerからの起動方式（S1/S2/S3）を使った。Windowsアカウント作成、UAC変更、credential、RunAs、token複製/制限操作はしていない。

Helper自身のWindowsPrincipal.IsInRole(Administrator)がfalseで、既存の非昇格branchを通過した。S4の説明に基づき、これはprocessの標準user roleを示す。WindowsアカウントがAdministratorsに所属しないことまでを確認した意味ではない。TokenElevationType/IntegrityLevelの別APIによる追加証明は取得していない。

sandbox外実行は事前承認後のみ。既存Helper/launcherのhashを固定し、固定PowerShellと既存desktopだけに限定した。最初の長いinline制御probeはhelper_stoppedでJSONがなく、Helper起動の証拠も得られなかった。file参照へ短縮した同範囲のharnessを再承認後に実行し、desktopからのHelper起動1回が成功した。初回失敗の詳細原因は未測定で、TPMやHelper本体の不具合とは断定しない。

出力は新規の隔離/tmp内へConsole出力として保存し、Python側で読戻して検証した。Windows設定/本番保存先に書き込まない。Explorerを再起動せず、既存desktopへ起動を依頼しただけ。Helper内にdesktop操作や起動委譲機能を組み込んでいない。このharnessは調査専用で、本番の自動非昇格launcherではない。

## C. TPM情報取得：仕様・実機・未知を区別

|対象|公式仕様|今回実機で確認|判定|
|---|---|---|---|
|Tbsi_GetDeviceInfo|S6にversion読取API|DLL export名の存在だけ|export VERIFIED / runtime API UNKNOWN|
|CNG/NCryptOpenStorageProvider|TPM保護key providerを扱うAPI|ncrypt.dll export名の存在だけ|export VERIFIED / provider open/key操作は未実施|
|TBS標準user access|S5でWindows8以降に一般user許可|TBS context/commandは実行しない|仕様VERIFIED / 実command permission UNKNOWN|
|現在TPM2認識|前回PnP記録あり|今回Helperはruntime queryを行わずUNKNOWNを返す|今回の現在状態UNKNOWN|
|準備状態/reset|version/存在と別の情報|どちらもUNKNOWN|UNKNOWN|
|NV Counterの存在/値/認可|command許可とindex認可が別|NV read/public列挙を含め0件|UNKNOWN|

既存Helperの設計はサービス非接続・PE metadata検査まで（`scripts/windows/tpm_readonly_metadata.ps1:9`, `:18`以降）。標準userで起動できたからといって、TPMが存在/ready/NV利用可能と返すよう変更しない。予約fieldやDLL metadataをNV counter値/TPM identityに代用しない。

### NV Counter読取の条件

- 一般userのTBS accessと、個々のTPM commandが通ることは別（S5/S7）。
- 使用するindexを正規管理主体が特定し、必要なread認可・attributes・lock/初期化状態・取得範囲を確認する必要がある。S8の参照実装にも認可/lock/未初期化検査がある。
- hardware profileにNV_Read/ReadPublic/Incrementが掲載されること（S10）は、現Windows driverが第三者アプリのNV provisioning/readを許可する証明ではない。
- Windowsの既定owner認可管理（S9）から、adminであれば自由にNV作成できると仮定しない。
- 今回は他用途の既存NVの探索や認可情報の読み出しを行わない。新しいindexも作らない。したがって実counterのread権限はUNKNOWNであり、利用不可との断定でもない。

## D. 独立Anchor実現可能性

今回実証したのは**既存の非昇格Windows processでデータ読取Helperを実行できること**。独立して増加するstateや信頼できるcounter/digestを取得したわけではない。Anchorは引き続き未確保。

実現に必要なのは、正規index/provisioning契約、read/increment/deleteの権限分離、TPM identity/epochの固定、counterと完全history digestの結合、diskとNVのcommit/recovery、reset/再install/喪失時fail-closed、consumerでの唯一入口。暗号化/署名/metadata成功だけで満たしたと扱わない。

候補の優先順位は変更しない。ローカルTPM方式は条件付きで調査継続可能。Windows全体復元や管理者侵害まで対象にする場合は、別管理主体の外部最新Anchorを比較対象として残す。外部サービス登録/接続は行わない。

## E. rollback防御評価

|攻撃|評価|根拠|
|---|---|---|
|Registry単独rollback|VERIFIED_MOCK|既存witness照合で拒否。今回445件に含む|
|Checkpoint単独rollback|VERIFIED_MOCK|Registryとの不一致を拒否|
|Registry+Checkpoint同時rollback|PARTIAL|既存Mock Anchor保持中のみ。今回のmetadata Helperは防御能力を追加しない|
|Registry+Checkpoint+Anchorの同時rollback|NOT_PROTECTED|旧整合stateと旧Anchorの受理限界を既存testで再確認。独立最新head未確保|
|WSL/Windows data全体復元|UNKNOWN_ACTUAL; NOT_PROTECTED_CURRENT_DESIGN|実復元なし。NV単調state・root/epoch継続性未確定|
|同user/admin改ざん・Guard迂回|NOT_PROTECTED|標準roleで動くことはhelper/code/consumerの改変耐性やauthority分離を意味しない|

Helper結果は常にrollback_protection_verified=false、independent_anchor_verified=false、production_use_allowed=false。非昇格実行は同user/admin攻撃に対する改ざん耐性を保証しない。今回の実機JSONもローカルの調査証拠であって、暗号学的なTPMアテステーションではない。

## F. テスト成功・失敗

実機確認後、既存runnerを無変更で1回実行：

```bash
PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_tpm_interop_diagnosis.py --output <未存在の一時JSON>
```

|対象|成功|失敗|
|---|---:|---:|
|今回追加のoffline test|0|0|
|既存回帰|445|0|
|計|445|0|

既存445の中には前フェーズの診断3、Helper35、以前407を含む。今回新規3件とは数えない。Windows実機観測も単体test件数へ加算しない。

Linux seccompでsocket/connect/bind/listen/accept/accept4/io_uringを拒否し、全Cargo --offline --locked/子へ継承。IPv4/IPv6/Unix socket拒否probeを確認し、匿名Unix socketpairのローカルIPCのみ許可。Windows実機確認は承認された別枠で、ネットワーク遮断runner内からWindowsを起動していない。

## G. 追加・変更ファイル

新規は本Markdownと対応JSONのみ。既存372ファイルのhash一致と未commit変更保持を確認。Windows Helper、Python launcher、既存test、Registry/Verifier/Mock Anchor/Guard/consumer、依存・設定・実dataは変更0件。

調査harnessとcaptureは隔離/tmpだけ。承認された既存desktop経由でprocessを起動し、結果を新規test fileへ保存した。Windows compiler/cache/process監査等の通常OS副作用まで不変を保証した意味ではない。

## H. 残存リスク・安全条件

- runtime Tbsi_GetDeviceInfo/TBS/provider API、準備状態、NV index/read認可・値はUNKNOWN。
- Native PE parserは正常な実DLL2件を確認しただけで、全malformed/競合/不正fileケースを資格化していない。
- Explorer不在/無応答、他user desktop、capture timeout時の全Windows子終了、再起動/無人運用は未資格化。今回はdesktop実行を本番連携機構として採用しない。
- source認証、trusted clock、全state rollback、TPM reset/clear再生成、本番consumer迂回防止は未解決。

管理者取得/UAC/Windows設定/ユーザー設定/token改変、TPM/NV/key/secret/署名/送金、DevNet、本番Agent、AGP/Telegram/Latch、サービス/Windows/WSL再起動、commit/push/Notion操作は0件。使用したのは既存desktop COMとデータ読取のみ。WSLの同PC共有への一時出力を外部サービス通信と混同しない。公開公式資料閲覧は実施した。

## I. 次の最小作業

**非昇格の実行経路は確認できたので、同じ検証は繰り返さない。** 次はTbsi_GetDeviceInfoに限定した非機密read-only呼出しについて、サービス/API境界・返却値・失敗コード・timeout契約を整理し、既存Helperに足すか独立調査probeにするかを決める。NV/鍵/設定操作は含めない。設計/fixture/限定実機確認の準備0.5〜1人日目安。

並行してアプリ専用NV indexの正規provisioning管理主体、Windows driver許可、read認可、reset/epoch契約を公式/OEM資料で確認する。契約整理は1〜2人日目安、外部回答待ちは除外。NV操作や新たなsandbox外実行は、その内容に対する別途承認後のみ。本番Anchor/長期運用の総工数はUNKNOWN。

**結論：既存Helperは非昇格コンテキストで実行可能と実証。TPM NVによる独立Anchorは未証明、本番接続不可、production_use_allowed=false。**

## 公式出典（確認日2026-11-08）

- **S1** [Execute In Explorer Sample](https://learn.microsoft.com/en-us/windows/win32/shell/samples-execinexplorer)：既存Explorerから非昇格processを起動する正式sample説明。今回の経路の根拠。
- **S2** [Desktop automation / ShellExecuteFromExplorer](https://devblogs.microsoft.com/oldnewthing/20131118-00/?p=2643/)：desktop view内のApplicationに起動を依頼する方法。自前のtoken除去とは区別。
- **S3** [FindWindowSW](https://learn.microsoft.com/en-us/windows/win32/api/exdisp/nf-exdisp-ishellwindows-findwindowsw)：既存desktop dispatchを取得するAPI仕様。今回desktop=8/dispatch要求を使用。
- **S4** [IsInRole / UAC Remarks](https://learn.microsoft.com/en-us/dotnet/api/system.security.principal.windowsprincipal.isinrole?view=netframework-4.8.1)：標準user roleではfalseを返す。アカウント自体のAdministrators所属と現在process roleは別。
- **S5** [Windows8 and later](https://learn.microsoft.com/en-us/windows/win32/tbs/using-tbs)：TBSは一般userのaccessを許可する仕様だが各command/index認可は別。
- **S6** [Description / Return value](https://learn.microsoft.com/en-us/windows/win32/api/tbs/nf-tbs-tbsi_getdeviceinfo)：TPM version取得API。今回export名を確認しただけで、このAPIは呼び出していない。
- **S7** [TPM2 allowlist](https://learn.microsoft.com/en-us/windows/win32/tbs/command-blocking)：現Windowsのdriver command許可を別途確認する必要。registry変更による回避は行わない。
- **S8** [NvReadAccessChecks / errors](https://raw.githubusercontent.com/microsoft/ms-tpm-20-ref/main/TPMCmd/tpm/src/command/NVStorage/NV_Read.c)：NV_Readはindex認可/lock/初期化/rangeを検査する参照実装。Windows現PCでの実行許可を示す資料ではない。
- **S9** [About the TPM owner password](https://learn.microsoft.com/en-us/windows/security/hardware-security/tpm/change-the-tpm-owner-password)：Windows標準provisioningとowner認可取得は別問題。admin権限だけでNV作成できると仮定しない。
- **S10** [Non-volatile Storage](https://learn.microsoft.com/en-us/windows-hardware/test/hlk/testref/tpm-v20-command-and-signal-profile)：hardware profileのIncludedと、現在のWindowsアプリへの許可は別。
