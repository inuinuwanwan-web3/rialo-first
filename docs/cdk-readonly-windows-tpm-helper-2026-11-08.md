# Windows TPM読み取り専用Helper試作 — 2026-11-08

## A. 総合判定：PARTIAL

Helper試作、WSL側のbounded launcher/形式・鮮度検証、Mock/ローカル子process試験は完了。新規35件・既存407件、合計442件成功/0失敗。ただしWSLからWindowsへの実機呼出しが相互運用エラーで失敗し、Windows PowerShell/C#部分は実行・コンパイル・PE読取の実機確認ができていない。TPM NV Counter/本番AnchorはUNKNOWN。production_use_allowed=false、本番取得元UNVERIFIEDを維持する。

今回の「既存サービスへ接続しない」を厳格に適用し、Helperはサービス経由になり得るTPM runtime/準備状態照会を行わない。サービスフリーなDLLのexportメタデータ検査までとし、現在のTPM認識/ready/resetを推測で埋めずUNKNOWNにする。実TPM状態確認の完成を主張しない。

## B. Windows TPM利用可能性（証拠の種類を区別）

|項目|公式仕様|実機事実|今回の結論|
|---|---|---|---|
|TPM2認識|MS1/MS2にversion取得API|前回PnPでTPM2.0/Status OK確認済み。今回は再取得なし|以前の認識はVERIFIED、現在helperでの認識はUNKNOWN|
|利用準備状態|versionとready/NV認可は別項目|今回はruntime queryなし|UNKNOWN|
|Windows API|Tbsi_GetDeviceInfo、CNG/PCPの仕様あり|前回DLL存在確認。今回実export列挙は未到達|API仕様VERIFIED、実callはUNKNOWN|
|一般user|MS3でTBSへのアクセス仕様あり|前回tokenは既存elevated。今回Helperはelevatedを拒否する設計|標準userでの実行は未確認|
|NV counter|MS4のdriver許可、hierarchy/index認可が別途必要|read/create/increment/write/delete一切なし|UNKNOWN|
|reset/reinstall|MS5のprovisioning影響あり|実reset/reinstallは実施なし|現在resetの有無/永続性はUNKNOWN|

前回までの根拠は `docs/cdk-readonly-tpm-anchor-feasibility-2026-11-08.md` と `docs/cdk-readonly-windows-wsl-independent-anchor-2026-11-08.md` および対応JSONを再利用。TPMの認識を同時rollback耐性へ昇格しない。

## C. Helper実装

### Windows側：scripts/windows/tpm_readonly_metadata.ps1

- 引数/任意command/URL/認証情報を受け取らない。
- 現在tokenがelevatedなら、DLL検査前に `elevated_token_rejected` のJSONで終了。RunAs/UAC/権限要求はしない。
- 非管理者の場合だけ、固定のSystem32 tbs.dll/ncrypt.dllを**データとして読む**C# PE export parserを使い、Tbsi_GetDeviceInfo/NCryptOpenStorageProviderという名前のexport有無を確認する設計。
- DLLのLoadLibrary/GetProcAddress/PInvokeによる実行、TPM API call、TBS context/service接続、Get-Tpm/CIM/Get-Service、secret/key/NV操作はしない。
- PE file上限16MiB、section上限96、export名数上限65,536、name長上限256。欠損/読取不可/不正PEはnull（UNKNOWN）。actual Windows PE parserの実行は未検証。
- schema/scope/観測UTC/token/status/固定reason/API export presenceと、UNKNOWNのtpm_recognition/tpm_ready/reset_stateだけを返す。生の例外・既存credential・TPMログは出さない。
- Add-Typeは既存.NETのC# compiler機能を利用する設計だが、compiler利用可否と一時cache動作も実機では未確認。外部依存をinstall/downloadしない。

TPM APIがexportされていることは、TPM hardwareが存在/ready/NV操作可能であることの証明ではない。今回は実TPM queryの副作用/サービス境界が未確定なため呼ばず、取得不能な値をUNKNOWNで維持した。

### WSL側：scripts/tpm_readonly_helper.py

- 固定PowerShell executableと固定HelperのみをEncodedCommandで起動。shell/任意command/URL/test scenarioの外部入力なし。
- 1回だけ起動、retry/昇格/設定変更なし。全体10秒、stdout+stderr合計64KiB。timeout時はLinux process groupを終了して成功扱いにしない。
- stdoutのみJSON解析し、stderrは出力しない。既知のWSL interop errorは固定理由へ正規化する。
- 必須field/type/scope/固定enum/重複key/NaN/UTF8/サイズ/日時を検証。JSONデコード前に引用符/escapeを考慮した深さ16の上限を設け、runnerの再帰上限に依存せず過深JSONを拒否。freshnessを毎回再評価し、stale/未来/invalid timeを拒否。
- `--max-age-ms`は明示必須。今回の実行/fixtureは7000msというテスト用値であり、本番SLOではない。
- 全出力でproduction_use_allowed=false、rollback_protection_verified=false、independent_anchor_verified=false、nv_counter_support=UNKNOWN、consumer_invoked=false。保存/Registry更新/解析consumerへの接続はしない。
- metadata_onlyは形式/鮮度条件を満たす非認証metadataという意味。入力JSONの自己申告を認証されたTPM応答へ変換しない。source_authenticationは常にUNVERIFIED。

## D. WSL実機呼出し結果

```bash
PYTHONDONTWRITEBYTECODE=1 python3 scripts/tpm_readonly_helper.py --max-age-ms 7000
```

結果：exit2、reason=wsl_interop_unavailable。Windows起動前段でWSL相互運用のsocketエラーとなり、Helper JSONを受け取れなかった。生のstderrを報告へ出さず固定理由だけを記録。

**実機起動試行は1回。再試行/require_escalated/管理者取得/設定変更は行わない。** 実機試行後に、WindowsスクリプトをDLL実行を行わないPEデータ読取方式へ修正したが、最終版を追加起動していない。最終Windows版は未到達/未検証と明示する。

WSL失敗をTPM不存在や権限不足と断定しない。以前のsandbox外でのWindows metadata成功を、今回Helper成功として流用しない。Linux子processのtimeout/killはMockで確認したが、Windows側processの完全な終了保証は実機未確認。

## E. TPM NV Counter利用可否

UNKNOWN。NV領域の参照/列挙/作成/更新/削除、初期化/clear/鍵作成は0件。API名やDLLの存在、TPM認識、ready、暗号化/署名だけで単調最新状態の保護を認めない。Windows一般userのTBS接続仕様と、NV provisioning/index認可/driver許可/実counter stateは別。

## F. rollback防御評価

本Helperは**能力metadata取得の試作**でありAnchorではない。Registryとcheckpointを一緒に戻しても、同じTPM metadataが返り得る。独立して保持するcounter/保護digest/epochを確認できていないため、Helper利用可能でもrollback_protection_verifiedは常にfalse。

既存Guard/Registryの限界は変更しない。最新Mock Anchor保持中の同時rollback検知、Anchor自体の巻き戻し/喪失・再登録・旧API迂回の未防御は既存407件で再確認。Helperを既存Guardの認証成功や本番許可へ接続する実装は追加しない。

## G. テスト結果

実行：

```bash
PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_tpm_readonly_helper.py --output <未存在の一時JSON>
```

Linux seccompでsocket/connect/bind/listen/accept/accept4/io_uringを拒否、IPv4/IPv6/Unix拒否probeを確認。Cargo --offline --locked。ローカルIPCの匿名Unix socketpairのみ許可し、隔離tempの既存子process停止試験を含む。実Windows Helperはoffline suiteから起動しない。

|対象|成功|失敗|
|---|---:|---:|
|新規Python Mock・ローカル子process・静的安全確認|35|0|
|既存回帰|407|0|
|合計|442|0|

利用可能/不可、permission、API未対応、helper停止、timeout、JSON欠損/型/重複/NaN/過深/UTF8/size、stale/未来/invalid timestamp、reset疑い、metadataがrollbackを証明しないこと、retryなし、stderr秘匿を確認。Windowsコードの静的禁止API検査は含むが、PowerShell構文・C#コンパイル・PE parser動作・実準備状態取得の検証ではない。

35件目追加時に1件の期待値不一致があった。深いarrayは環境によってJSON構文解析を通り、その後schema不一致として拒否されるため、構文エラーかshapeエラーかではなく、構造化拒否/consumer未呼出を検証する期待値に修正した。安全条件は緩めず全442件を再実行して成功。さらにデコード前の深さ制限追加後にも全442件を再実行して成功。最終失敗0と開発中の不一致を区別する。

## H. 追加ファイルと保全

- scripts/windows/tpm_readonly_metadata.ps1
- scripts/tpm_readonly_helper.py
- scripts/test_tpm_readonly_helper.py
- 本Markdown・対応JSON

既存ファイル変更0件。開始時364ファイルのSHA-256一致と既存未commit変更の保持を確認。Registry/Verifier/Mock Anchor/Guard/consumer/監視/依存/設定/過去dataは無変更。

## I. 未検証・安全制限

- 標準userの実Windows起動、PowerShell/C# compile/PE parsing、runtime TPM metadata/ready/NV認可、native helperの実時間/停止保証。
- 現在の「サービス非接続」を守る範囲ではruntime TPM queryを行わない。今後行う場合は使用APIとサービス境界を別途明確化する。
- Helperコード/JSONの取得元認証、trusted clock、TPM reset検知、同PC全state rollback、admin/同user改ざん、唯一のconsumer入口は未解決。
- Windowsが実行する通常のcompiler/cache/process監査等の副作用も未実機確認。本番サービスの不変を監視して証明した意味ではない。

今回TPM初期化/clear/NV/鍵/認証情報/署名/送金/Windows設定/管理者取得/Windows・WSL再起動/DevNet/本番Agent/AGP/Telegram/Latch/commit/push/Notion操作は0件。Windows entryに到達した実行も0件。公開仕様閲覧は行ったが、テスト/Helperに外部通信機能を追加していない。

## J. 次の最小作業・概算

承認された標準userのWindows実行環境で、同じHelperの構文/C#compile/固定DLL metadata読取を確認する。昇格や設定変更で失敗を回避せず、再び失敗ならUNKNOWNで終了。レビュー/実機確認は0.5〜1人日目安。

runtime TPM queryが必要なら、サービス境界を明確化し、許可されたread-only APIだけを使う契約を先に確定する。準備状態/NV認可の公式仕様レビューとオフラインfixtureは1〜2人日目安。NV/鍵/provisioningは別タスク・別承認で、今は実装しない。実Anchor/本番接続の総工数はUNKNOWN。

**結論：読み取り専用metadata Helperの試作とMock検証まで。Windows実行は未確認、単調増加Anchor未確保、本番接続不可、production_use_allowed=false。**

## 公式資料（確認日2026-11-08）

- **MS1** [Description / Return value](https://learn.microsoft.com/en-us/windows/win32/api/tbs/nf-tbs-tbsi_getdeviceinfo)：TPM version取得API。version成功だけで準備状態/NV権限は確定しない。今回は呼び出さない。
- **MS2** [Members](https://learn.microsoft.com/en-us/windows/win32/api/tbs/ns-tbs-tpm_device_info)：TPM version等の構造体仕様。予約fieldを独立Anchorのidentity/reset counterとして使わない。
- **MS3** [Windows8 and later](https://learn.microsoft.com/en-us/windows/win32/tbs/using-tbs)：TBS一般user accessは公式仕様で確認済み。サービスへの接続と個別command/NV認可は別。前フェーズの仕様確認を再利用。
- **MS4** [TPM2 allowlist](https://learn.microsoft.com/en-us/windows/win32/tbs/command-blocking)：TPM2 commandの許可はdriver/認可に依存する。現PCでNVが使えるとは未確認。前フェーズ結果を再利用。
- **MS5** [TPM Overview / PCP](https://learn.microsoft.com/en-us/windows/security/hardware-security/tpm/how-windows-uses-the-tpm)：TPM保護鍵の公式経路と再install時のreprovisioning影響。署名や暗号化を最新性保証と扱わない。前フェーズ結果を再利用。
