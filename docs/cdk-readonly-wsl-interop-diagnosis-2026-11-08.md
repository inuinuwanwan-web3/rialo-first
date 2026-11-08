# WSL interop失敗の切り分け・Helper実機確認 — 2026-11-08

## A. 総合判定：PARTIAL

**起動前段の原因は特定できた：Codexサンドボックス内のAF_VSOCK作成拒否が直接の障害。WSL本体のinterop無効化ではなかった。** 承認済みsandbox外比較でAF_VSOCK/PowerShell/既存Helperへの到達を実証した。

ただし外側の既存Windows tokenはelevatedで、Helperは設計どおりelevated_token_rejectedとして停止した。非管理者経路のC#compile/PE読取やTPM状態は未検証なので、全体をPASSとはしない。production_use_allowed=false、本番取得元UNVERIFIEDを維持。

新規診断test3件＋既存442件＝445成功/0失敗。既存Helper・解析・Registryは無変更。

## B/C. 原因とサンドボックス内外の比較

|確認項目|sandbox内|承認済みsandbox外|判定|
|---|---|---|---|
|NoNewPrivs|1|0|異なる実行制限を観測。Windows管理者権限とは別のLinux属性|
|Seccomp/filter数|2 / 1|0 / 0|内部にsyscall filterあり、外側なし|
|AF_UNIX作成|許可（接続なし）|許可（接続なし）|UNIX socket全般の故障ではない|
|AF_INET作成|EPERM|許可（接続なし）|sandboxでsocket制限を確認。ネットワーク接続はしない|
|AF_VSOCK作成|EPERM|許可（接続なし）|interopで必要な種類のsocketが内側で拒否される|
|/proc/sys/fs/binfmt_misc/WSLInterop|ENOENT（不可視）|enabled、interpreter /init、magic4d5a|内側の不可視をWSL無効化と扱わない|
|binfmt_misc/status|ENOENT（不可視）|enabled|VM側の登録は有効|
|/etc/wsl.conf|boot.systemd=true/user.default=pc、interop無効化指定なし|同じWSLでWindows起動成功|設定を書き換える理由は見つからない|
|Windows executable|PowerShell/cmd/wslのpathが見える|既存固定PowerShell pathで起動成功|実行fileの欠落ではない|
|WSL_INTEROP env|存在、指すsocket pathは不可視/存在確認不可|存在、指すpathは同じく確認できない|これだけで障害原因とはいえない。外側は起動可能|
|PowerShell起動|最小WriteLineだけでもinterop失敗|構文解析process起動成功、Helper process起動成功|Helper内容がなくても起きる前段障害|

socket試験は作成して即closeするだけで、TCP/Unix/vsock接続は行わない。外部へのrequestはしない。正確なBPF filterの全命令やsandboxの全実装をdumpしたわけではないが、同じWSL/実行fileで制約の有無と起動結果の差を実測した。NoNewPrivs単独を原因と決め付けず、実際のAF_VSOCK EPERMとWSLエラーを根拠とする。

公式WSL説明（MS1）は、binfmtで/initに渡しinterop serverとのhvsocket経路を使う構造を記載している。/procの可視性やWSL_INTEROP pathだけでWSL再起動/登録の修復を提案しない。今回、mount/設定変更/環境変数の書換えによる回避は一切していない。

## wsl_interop_unavailableの生成箇所

`ただのHelper JSONエラー`ではなく、Windows起動前段のstderrをlauncherが正規化したもの。

1. `scripts/tpm_readonly_helper.py:79` が固定Windows executableをPopen。
2. WSL /initがvsock作成で失敗。最小のPowerShell WriteLineでもmarkerを受け取れない。
3. `scripts/tpm_readonly_helper.py:94` がstderrのUtilBindVsockAnyPortを検出し、`:100` でwsl_interop_unavailableを返す。
4. Helper JSONを取得できていないため、TPM unavailableやPowerShell構文不正と同一視しない。

対照試験ではPowerShell構文解析と既存Helper起動が外側で成功した。よって今回の根本的なinterop停止と、後段のtoken guard拒否を別事象として確定する。

## D. Windows Helper実機結果

Windows executableのsandbox外起動は追加承認を得てから実行した。/tmpのread-only診断scriptは既存Helper/launcherのhashを固定してから起動する。任意command/TPM/資格情報/設定変更/サービス操作は含めない。

- **PowerShell構文：VERIFIED PASS**。WindowsのParser.ParseInputを使い、syntax_valid=true、parse_error_ids=[]。
- **既存Helper起動：VERIFIED到達**。変更せず既存collectを呼び、正規schemaのJSONをlauncherが解析してreason=elevated_token_rejectedを返した。
- **token guard：VERIFIED拒否**。`:13` の現在token判定と`:15` の拒否分岐に到達。`:18` のAdd-Type以降には進んでいない。
- **JSON出力/解析：VERIFIED拒否ケース**。任意の生stdout/stderrではなく、schema/型/時刻検証後の固定結果を保存。
- **C#compile/PE parser/通常metadata経路：UNKNOWN**。管理者guardを回避しないため未到達。
- **timeout：設定とMockはPASS**。外側の実行はtimeoutしなかった。Windowsで本当にhangした場合の全process終了は未検証。

sandbox内は最小起動1試行、外側は構文解析1process＋既存Helper1process。Windows entryに到達した成功起動は2件で、TPM操作の件数ではない。WindowsのRunAs/UACや管理者取得をしておらず、既存のelevated tokenを観測しただけ。sandbox外許可とWindows昇格を混同しない。

## E. TPM情報取得

|情報|今回の結果|
|---|---|
|現在TPM2認識|UNKNOWN。前回PnPの認識記録を変更しないが、今回は新取得していない|
|現在TPM準備状態|UNKNOWN|
|NV Counter/認可/保護状態|UNKNOWN、操作0件|
|reset/clearの有無|UNKNOWN|
|独立Anchor/rollback防御|未確保・未証明|

`scripts/windows/tpm_readonly_metadata.ps1:9` がrecognition/ready/resetをUNKNOWNで初期化し、現在の設計はサービスへ接続せずDLL exportメタデータまでに限定している。したがって標準userで動いたとしても、TPM準備状態が取れない点はinteropエラーとは別の**意図した実装範囲**。TPM本体の故障という結論にはならない。

## F. テスト

最後に、既存442件と新規の診断分類3件を1つのrunnerから再実行した。

```bash
PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_tpm_interop_diagnosis.py --output <未存在の一時JSON>
```

|対象|成功|失敗|
|---|---:|---:|
|新規interop診断分類|3|0|
|既存Helper/Mock/Registry等|442|0|
|合計|445|0|

新規はvsock stderrがmetadataなしのtransport failureとなること、一般process failureをWSL故障と誤分類しないこと、stdout内の同じ文字列でWSL診断を発火しないことを確認。実Windows実験をtest数へ混ぜない。

offline suiteはLinux seccompでsocket/connect/bind/listen/accept/accept4/io_uringを拒否し、Cargo --offline --locked、全子へ継承。IPv4/IPv6/Unix拒否probe確認。既存の隔離child停止試験だけを実行し、サービスを再起動しない。Windows起動試験はoffline suiteとは別枠の承認済みread-only比較。

## G. 追加・変更ファイル

追加は3件：
- scripts/test_tpm_interop_diagnosis.py
- 本Markdown
- 対応JSON

既存Helper/launcher/既存test/Registry/Verifier/Mock Anchor/Guard/consumer/設定/依存/過去dataの変更0件。開始時369ファイルのhash一致を確認し、既存未commit変更を保持。/tmpの診断script/resultsは調査一時物であり、本番保存先を作っていない。

## H. 未検証・安全条件

非管理者Windows sessionでのHelper metadata経路、C#compile/PE実読取、runtime TPM state/ready/NV認可、Windows hang時の全process停止、独立AnchorはUNKNOWN。PowerShell構文が正しくてもC#や実hardware機能が成功する証明ではない。

今回、TPM NV/鍵/初期化/clear/secret/資格情報、Windows/WSL設定・mount・権限変更、サービス/PC/WSL再起動、DevNet、AGP/Telegram/Latch、本番Agent、commit/push、Notion操作は0件。AF_INET等はsocket作成だけで接続なし。公開資料閲覧のHTTPは別途行ったため、作業全体のHTTP0とは主張しない。Windowsによる通常のprocess監査などの自動OS処理まで不変を保証していない。

## I. 次の最小作業・所要時間

**まず既存の非昇格Windows sessionから、同じHelperを変更せず確認する。** 正常な標準user sessionでの構文/C#compile/PE読取確認は0.5〜1人日目安。管理者guardを削除したり、トークンやWSL設定を変更して回避したりしない。sandbox内での同じ起動試行の反復やWSL再起動は不要。

runtime TPM ready等が必要なら、現在のサービス非接続範囲を越えるAPI境界を別途確定する。許可されたread-only API/権限/JSON契約の整理とfixtureは1〜2人日目安。NV/鍵/本番Anchorは今回対象外で、実方式/本番総工数はUNKNOWN。

**結論：wsl_interop_unavailableの直接原因はsandbox側のvsock拒否。外側のWSL/PowerShellは動作し、既存Helperは管理者tokenを安全に拒否した。TPM取得・本番接続は未証明、production_use_allowed=false。**

## 公式出典（確認日2026-11-08）

- **MS1** [binfmt interpreters; Connecting to interop servers](https://github.com/microsoft/WSL/blob/master/doc/docs/technical-documentation/interop.md)：WSLはbinfmtから/initへ渡し、interop serverとhvsocket経路でWindows processを起動する。WSL_INTEROPのほか親process経路のfallbackがある。
- **MS2** [Interop settings](https://learn.microsoft.com/en-us/windows/wsl/wsl-config)：wsl.confのinterop設定とdefaultを参照。今回ファイルにinterop無効化指定はなく、外側で有効状態も実証。設定は変更しない。
