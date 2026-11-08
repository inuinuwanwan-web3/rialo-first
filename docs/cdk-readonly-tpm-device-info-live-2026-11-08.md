# Tbsi_GetDeviceInfo：非管理者read-only実機検証 — 2026-11-08

## A. 総合判定：PARTIAL

**非昇格Windows processでTbsi_GetDeviceInfoを実際に1回呼び、TBS_SUCCESS=0とTPM2.0を取得した。** 以前のDLL export存在確認から、実API呼出し成功へ進んだ。

ただし独立した単調state・NV認可・TPM完全準備状態は未確認。実API成功を独立Anchor/rollback耐性の成立へ昇格しない。本番取得元UNVERIFIED、production_use_allowed=false、本番接続不可。

新規34件＋既存445件、計479件成功/0失敗。実機成功後のAPI再試行0回。

## B. TPM情報取得結果

観測JSONのUTC：2026-11-08T06:27:38.163Z（Helper envelope生成時刻であり、API所要時間の計測ではない）。

|項目|実測/実取得|意味|
|---|---|---|
|API|Tbsi_GetDeviceInfo|export確認だけでなくP/Invokeを実行|
|呼出しattempt|1|managed single-call guardと出力count。再試行0|
|入力Size|16bytes|Marshal.SizeOfで検査した4×UINT32|
|入力structVersion|2|公式指定TPM_VERSION_20|
|戻り値|0 / 0x00000000|TBS_SUCCESS|
|出力structVersion|1|返却原本として記録。入力2と出力1を混同しない|
|出力tpmVersion|2|TPM_VERSION_20 = TPM2.0|
|出力tpmInterfaceType|3|公式資料では予約field。interface種別/identity/counterへ解釈しない|
|出力tpmImpRevision|0|予約fieldの生値。firmware revisionの保証に使わない|
|今回のAPI読取利用可|VERIFIED|当該非昇格processでversion取得に成功した範囲|
|TPM完全準備状態|UNKNOWN|version APIだけでは確認できない|
|NV Counter認可/値|UNKNOWN|NV操作なし|

APIエラーは実機では発生しなかった。エラー時のコード/原因名の保存・拒否は合成testで確認し、実機で権限エラーを発生させたとは扱わない。

## C. 非管理者での実行と実装

### 実行経路

前回の既存Explorer desktop起動方式を再利用。WSL sandbox内の同じ失敗は繰り返さず、実行内容（Tbsi_GetDeviceInfo1回、引数16bytes/structVersion2、NV/key/controlなし）を提示してsandbox外実行の事前承認を得た。

controllerは既存elevated tokenだったが、既存Explorerのdesktop dispatchへ`open`で起動を依頼し、子のprobeはtoken_elevated=falseを返した。権限昇格/UAC/credential/自作token変更は行わない。Helper自身のadmin拒否を維持する。これは現在process roleの検証であり、WindowsアカウントがAdministratorsに属さないという意味ではない。

### 新規の限定probe

- `scripts/windows/tpm_device_info_readonly.ps1`：旧metadata Helperと同じtoken拒否/固定JSON方式を用いた独立probe。C#で許可したnative entrypointはTbsi_GetDeviceInfoのみ。System32限定DllImport、Sequential/Pack4の4×UInt32構造体、ABI size16を検査。
- C# ReadOnceはInterlockedによるprocess内1回制限。外部method/size/index/credential引数を受け取らず、TBS context、SubmitCommand、NV/key/OwnerAuth、service controlを実装しない。
- APIが0でない時は初期化済みbufferを成功dataとして出さず、code/hexとnull device_infoを返す。例外でcode未取得ならUNKNOWN/固定reasonで停止。
- `scripts/tpm_device_info_readonly.py`：既存launcherのbounded process transport、JSON深さ/サイズ/重複key検査、timestamp処理を再利用し、device-info専用schemaとAPI error名対応を追加。旧Helper/旧schemaは変更しない。
- input size/version、出力4fieldのUInt32型、statusとcode整合、code/hex一致、attempt1、時刻/鮮度、production/anchor=falseを検査。未知versionや未知codeはUNKNOWNのまま。
- source_authentication=UNVERIFIED、tpm_ready/NV=UNKNOWN、production_use_allowed/independent_anchor/rollback_protection=false。consumerへ接続しない。

親processは固定Helper原本のhashを検査してから、前回と同じ限定harnessを実行した。新規native Helperは実行後も同じhash。Pythonの失敗入力検査は取得後に強化し、保存済み原本を現在validatorでも再解析して成功を確認したが、これを新しい実取得/freshness証拠へ数えない。

通常launcherには10秒/合計64KiB上限がある。Explorer経由の調査harnessでは隔離/tmpへ出力し、最大30秒でcaptureを待った。今回は正常終了で、Windowsが実hangした場合に全子が必ず終了することは未資格化。測定していないAPI latency/CPU/RSSは推測しない。

## D. TPM NV Counter利用可能性

**UNKNOWN。** TBS一般user access仕様（S4）はあるが、各TPM commandのdriver許可（S5）、既存indexのpublic/policy/認可・lock/初期化（S6）は別条件。今回のAPIはNV indexを受け取らず、NV列挙/read/作成/write/increment/deleteは0件。

counter64bitの単調性を前提に設計するにしても、正規index管理主体、counterとhistory digestのbinding、identity/epoch、reset/clear/再install時の拒否契約が必要。Windows既定owner認可からアプリのNV作成が可能とは仮定しない（S8）。許可されるAPIの実施可否と、NV領域を実運用できることを分ける。

## E. rollback耐性

|攻撃|評価|必要条件・限界|
|---|---|---|
|Registry単独rollback|DETECTED_IN_EXISTING_MOCK|現在のCheckpointが保持されること。`tests/mock_rollback_guard.rs::registry_only_rollback`|
|Checkpoint単独rollback|DETECTED_IN_EXISTING_MOCK|現在のRegistryが保持されること。`tests/mock_rollback_guard.rs::witness_only_rollback`|
|Registry+Checkpoint同時rollback|CONDITIONAL_MOCK_ONLY|最新Mock Anchorが親メモリに残る場合だけ検出。今回のversion APIは単調stateを持たない。`tests/mock_rollback_guard.rs::simultaneous_rollback_detected_with_retained_anchor`|
|Anchorを含む同時rollback|NOT_DETECTED_CURRENT_DESIGN|整合した旧Anchor/旧pairを受理する限界を既存testで確認。`tests/mock_rollback_guard.rs::anchor_and_storage_rollback_together_remain_undetectable`|
|Windows側の復元|UNKNOWN_ACTUAL; NOT_PROTECTED_CURRENT_DESIGN|実復元なし。physical/vTPM種別、NV/reset/epoch維持は未確認。`No restore/provisioning experiment`|
|WSL側全file復元|UNKNOWN_ACTUAL; NO_DURABLE_ANCHOR|実VHD復元なし。versionを再取得できても過去Registryは識別できない。`TPM version API lacks monotonic history binding`|

TPM versionが過去と同じでも、古いRegistryと現在Registryを区別できない。同じversionの正しい応答を繰り返し得るため、今回の取得成功はrollback防御成功ではない。同user/adminによるHelper/consumer改変や旧API迂回も未解決。

## F. テスト成功・失敗

実機取得後、次を無変更の既存suiteと合わせて実行：

```bash
PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_tpm_device_info_readonly.py --output <未存在の一時JSON>
```

|対象|成功|失敗|
|---|---:|---:|
|新規device-info契約Mock/静的安全検査|34|0|
|既存回帰|445|0|
|合計|479|0|

成功、input/output structVersion区別、予約field、access denied、not found、bad parameter、service error、未知code、elevated拒否、API未取得、code/hex不一致、2回目attempt、size/version不正、型/JSON/重複/NaN/深さ/size、stale/未来、retryなし、旧Helper保全を確認。エラーを成功code0へ変換せず、サービス開始や昇格をしない。

Linux seccompでsocket/connect/bind/listen/accept/accept4/io_uringを全build/test/子へ継承して拒否。Cargo --offline --locked、IPv4/IPv6/Unix拒否probe確認。匿名Unix socketpairのローカルIPCだけを許可。offline testからWindows/TPMを呼ばない。既存child停止試験は既存件数内、補助ignoredを成功へ加算しない。Windows実機API1回は479件へ追加加算していない。

## G. 追加・変更

新規：
- scripts/windows/tpm_device_info_readonly.ps1
- scripts/tpm_device_info_readonly.py
- scripts/test_tpm_device_info_readonly.py
- 本Markdown・対応JSON

既存変更0件。開始時374ファイルのhash一致と既存未commit変更保持を確認。旧Helper/launcher、Registry/Checkpoint/Mock Anchor/Guard/consumer/解析/監視、依存、設定、本番dataは無変更。

## H. 未検証と安全境界

TPM fully-ready、NV権限/値/provisioning、hardware種別、firmware正当性、TPM reset/clear、Windows/WSL復元、同user/adminからの信頼基準保護、Windows hang時停止保証はUNKNOWN。DLL署名/ロード真正性の追加検証や暗号学的attestationをしたわけでもない。

TPM/API応答のversion確認と本番RPCの取得元認証は別課題。取得dataをAgentやconsumerへ渡していない。実機JSONはローカル調査証拠であって署名付きTPM証明ではない。

TPM書込/NV/counter/key/credential/署名/送金/サービス制御/設定変更/昇格/再起動、DevNet、本番Agent、AGP/Telegram/Latch、commit/push、Notion操作0件。TPM read-only APIの内部OS動作、compiler/cache/process監査の自動処理まで不変を保証しない。公開資料閲覧は実施した。

## I. 本番までの残作業

1. 正規のNV index管理者・利用可能なread認可・Windows driver/provisioning契約を公式/OEM資料で確定。既存の他用途NVを探索したり秘密値を読む回避策は使わない。
2. 保護counterとhistory digestの同高fork拒否binding、独立root/epoch、disk/NV commit・不確定状態復旧・reset時拒否を設計。
3. 唯一のGuard入口、consumer実行主体/認証契約、外部監査固定・retention/時計/長期運用を確定。
4. 本番RPC取得元認証を別途解決。version読取成功でproduction許可に切り替えない。

## J. 次の最小作業と概算

**version APIの再問い合わせは不要。** 次は「アプリ用NV indexを正規にprovision/manage/readできるか」の公式/OEM契約を絞って確認し、許可command/認可/失効/reset条件を表にする。0.5〜1人日目安、外部回答待ち除外。

契約が得られた場合だけ、NVそのものを触らずcounter/state bindingとreset/commit失敗のオフラインfixtureを作る案が1〜2人日目安。必要なら独立管理者の外部Anchor方式を比較する。NV実操作・鍵・追加sandbox外実行は別途明示承認が必要。実Anchor/本番資格化の総工数はUNKNOWN。

**結論：非昇格でTPM2.0 version読取APIは実用可能と確認。NV Counter/独立Anchorは未証明、本番接続不可、production_use_allowed=false。**

## 公式資料（確認日2026-11-08）

- **S1** [Syntax / Parameters / Return value](https://learn.microsoft.com/en-us/windows/win32/api/tbs/nf-tbs-tbsi_getdeviceinfo)：UINT32 SizeとTPM_DEVICE_INFO用buffer。成功0、bad parameter0x80284002、not found0x8028400F。version取得APIでありNV/ready状態の証明ではない。
- **S2** [Syntax / Members](https://learn.microsoft.com/en-us/windows/win32/api/tbs/ns-tbs-tpm_device_info)：4つのUINT32、16bytes。structVersion入力はTPM_VERSION_20、tpmVersionはTPM_VERSION_12/20。interface/revisionは予約field。
- **S3** [TBS_SUCCESS / error table](https://learn.microsoft.com/en-us/windows/win32/tbs/tbs-return-codes)：access denied0x80284012等を固定名へ対応。未知codeはUNKNOWN_TBS_ERRORのまま保存し再試行/昇格しない。
- **S4** [Windows8 and later](https://learn.microsoft.com/en-us/windows/win32/tbs/using-tbs)：一般userのTBS access仕様と、各command/NV indexの認可は別。
- **S5** [TPM2 allowed-command logic](https://learn.microsoft.com/en-us/windows/win32/tbs/command-blocking)：TPM2 command許可はdriver制限を受ける。アプリ用NV作成/利用可と仮定しない。前回確認を再利用。
- **S6** [NvReadAccessChecks / errors](https://raw.githubusercontent.com/microsoft/ms-tpm-20-ref/main/TPMCmd/tpm/src/command/NVStorage/NV_Read.c)：参照実装はNV readでindex認可/lock/初期化/rangeを検査。現PCのNV read成功を示さない。前回結果を再利用。
- **S7** [Execute In Explorer Sample](https://learn.microsoft.com/en-us/windows/win32/shell/samples-execinexplorer)：既存Explorerから非昇格process起動を依頼する方式。前回成功経路を再利用。
- **S8** [About owner authorization](https://learn.microsoft.com/en-us/windows/security/hardware-security/tpm/change-the-tpm-owner-password)：Windows既定owner認可管理とアプリNV provisioningは別。owner保持設定変更/clearは提案・実行しない。前回資料を再利用。
