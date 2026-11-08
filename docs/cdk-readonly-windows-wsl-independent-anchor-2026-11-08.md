# Windows + WSL2：独立信頼基準の能力調査 — 2026-11-08

## A. 総合判定：PARTIAL

既存407件をネットワーク遮断下で再実行して全成功。既存実装/設定は無変更。WindowsからTPM2.0の認識と保護機能の存在を初めて確認できたが、Registryの同時rollbackを防ぐ**実用可能な独立信頼基準は今回確保できていない**。TPMは有力候補に進んだものの、NV counter/権限/初期登録/reset検知/状態digest結合はUNKNOWN。

本番取得元認証UNVERIFIED、production_use_allowed=falseを維持。本番接続不可。今回の能力確認はmetadataのread-only照会までで、保護領域への書込・TPM操作・鍵生成・暗号化・署名・実credentialの利用を行わない。

## B. 環境の確認

|項目|結果|確度・取得方法|
|---|---|---|
|Windows|Windows 11 Pro、CIM Version10.0.26300/Build26300、wsl表示10.0.26300.9818|VERIFIED metadata。Get-CimInstance Win32_OperatingSystemのCaption/Version/BuildNumberのみ|
|WSL package|2.7.12.0|VERIFIED version number。wsl.exe --versionのASCII数字部分|
|WSL kernel|6.18.33.2-microsoft-standard-WSL2|VERIFIED。/proc/sys/kernel/osrelease|
|default distro/version|Ubuntu-24.04 / 2|VERIFIED表示値。wsl.exe --status|
|Ubuntu|24.04.4 LTS (Noble Numbat)|VERIFIED。/etc/os-release|
|WSL config|systemd=true、default user=pc|VERIFIED。/etc/wsl.confの既存値を読取。変更なし|
|Linux TPM|/dev/tpm0・/dev/tpmrm0なし、/sys/class/tpm空、tpm2_getcapなし|VERIFIED visibility only。Windows TPMの不存在を意味しない|
|Windows TPM|Trusted Platform Module 2.0 / Status OK / SecurityDevices|VERIFIED PnP metadata。NV使用可・物理TPM・利用権限までは保証しない|
|Windowsコマンド|Get-Tpm/Get-TpmEndorsementKeyInfo/Get-PnpDevice/Get-WinEvent/Get-CimInstance/cmdkey.exe/wevtutil.exeが存在|VERIFIED command discovery。Get-Tpm/endorsement command/cmdkey操作を実行した意味ではない|
|Windows相互運用|powershell.exeをWSLから起動しmetadata取得成功|VERIFIED。ただしsandbox外実行と既存elevated tokenという制限あり|
|DPAPI|System.Security.Cryptography.ProtectedData型の存在|VERIFIED API type。Protect/Unprotectは未実行|
|Credential Manager|cmdkey.exeとAdvapi32.dllが存在|PARTIAL。APIの実関数呼出し・credential列挙/読取/保存は未実行|
|イベントログ|Application有効、LogMode0(Circular)、最大20,971,520bytes、EventLog service Running|VERIFIED metadata。本文/secret/Windows Security logは読まない|
|保存領域|/mnt/cが見え、repositoryとは別device、findmntは9p|VERIFIED mount visibility。NTFS ACL・書込・復元範囲・独立ownerは未検証|

### 調査上の制限と権限

最初のsandbox内PowerShell起動は `UtilBindVsockAnyPort: socket failed 1` で失敗。開発環境の制約によるため、sandbox外で同じ種類のread-only能力照会を行った。**OS管理者権限を取得するRunAs/UAC/sudo等は実行していない。**

Windows側プロセスは起動時点で既にelevated=trueだった。この観測は非管理者でのAPI利用成功を意味しない。管理者必須操作は呼ばず、Get-Tpm（OwnerAuth等を返し得る）、TPM initialization/NV/鍵/署名、資格情報、ログ変更・削除、ACL変更には進まない。追加のWindows操作は行わず、非管理者能力はUNKNOWNとした。

PowerShellのnative wsl出力に日本語ラベルの文字化け/NULが混じったため、保存された結果からNULを除いてASCII version/distroを抽出した。日本語ラベルを復元したとは扱わず、数字が保持されている項目だけ採用。生の文字化け出力や不要なprogress streamは報告JSONへコピーしない。

## C. TPM2.0の利用可否

「WindowsがTPM2.0を認識」は確認済み。「Registry用単調NVカウンタとして非管理者WSLアプリから安全に使える」はUNKNOWN。Linux deviceがなくてもWindows API/bridgeの候補はある。公式TBSはWindowsのTPMアクセス仲介機能であり、Tbsi_GetDeviceInfoはversion取得候補（MS5/MS6）。どちらも今回呼び出しておらず、TPM操作の許可とみなさない。

NV provisioning、Windows TPM command policy、read/increment/undefine/clear/reset権限、実機かvTPMか、故障/PC移行/Windows image復元時のcounter保持、counterとhead digestの不可分更新を確定する必要がある。counterの数字だけでは同じ高さの偽historyを識別できない。

## D. DPAPI / Credential Manager

DPAPIはuser/machine scopeの保護APIであり、古い正しい暗号文を新しい状態と区別する単調機構ではない（MS2）。型存在だけを実行成功/最新性保証へ昇格しない。

Credential Managerのlogon-sessionやPersistによる保持（MS3/MS4）は保存能力であって単調性ではない。同userから操作できる範囲の最新headを、同user攻撃者から独立したauthorityとは扱わない。秘密情報を読む必要のある確認は避け、既存credentialには一切触れていない。

## E. 保護方式の比較

次表は「現在確認した能力」と「設計上の候補」を区別する。再起動、復元、保護領域への実書込は実施していない。「通常保持」は仕様/設計上の見込みであって本環境での実証ではない。

|方式|WSLからの実利用|費用・追加ソフト|管理者要否|再起動保持|同時rollback|Windows全体復元|同権限の限界・難度/運用|
|---|---|---|---|---|---|---|---|
|A. TPM 2.0|PARTIAL: Windows PnPでTPM2.0 Status OK。Linux TPM deviceなし。Windows metadata interopは成功。NV/TBS利用はUNKNOWN|既存TPMの認識まで追加サービス契約なし。NV利用条件/開発保守費は未確認。Windows bridge/adapterが必要候補。tpm2-toolsは未導入で自動取得しない|metadataは取得済みだが既存token elevated。NV provisioning/authorizationの権限要件はUNKNOWN、必要なら本タスク範囲外|NVは永続counter候補。実counter/再起動未試験|物理的に独立した最新NVと状態digestを結合できれば候補。現在未実装/未証明|物理NVがimage外で維持される場合は候補。vTPM/clear/resetを含めUNKNOWN|host管理者のclear/reset/NV再作成、broker侵害、vTPM snapshot。reset時に新規trustへ自動復帰させない契約が必要。難度高。NV権限、counter+digest binding、reset/移行/故障時fail-closed|
|B. Windows DPAPI|PARTIAL: System.Security.Cryptography.ProtectedData型の存在をWindowsで確認。Protect/Unprotect実行なし|Windows標準API。追加サービスは未利用、開発保守費別。WSLから呼ぶbridgeが必要。System.Security assemblyは既存|user-scope APIがあるが非管理者sessionでの実行は未検証。設定変更/管理権限取得なし|ciphertextと対応user/machine keyが保持されれば通常再利用可能。今回未試験|単独では防げない。旧ciphertextも正しいデータとして復号可能|単調最新性の保証なし。旧blob/関連profile復元に対する防御未成立|同scopeで復号/再保護できる主体に対する独立counterではない。難度暗号化だけなら低〜中、rollback防御は別途高。scope/ユーザー移行/鍵喪失の運用。暗号化を最新性へ昇格しない|
|C. Windows Credential Manager|PARTIAL: cmdkey.exeとAdvapi32.dllの存在確認。CredRead/Write/Enumerateは実行せず実利用UNKNOWN|Windows標準機能。追加サービスは未利用、開発保守費別。専用bridge/保存契約が必要。既存cmdkeyはある|通常user credential scopeがあるが今回非管理者で未検証。資格情報は一切操作しない|Persistの選択で異なる。LOCAL_MACHINE等は後続sessionに保持する仕様、実験なし|単独では単調性なし。保存できることと旧state拒否は別|旧credential/profile/backupからの復元耐性は未証明|同user scopeからの読取/更新/削除を独立管理主体と扱えない。難度中、rollback対応は別途必要。namespace/権限/backup/失効。既存secretへ流用しない|
|D. Windowsイベントログ|VERIFIED metadata only: Get-WinEvent -ListLog Applicationに成功。メッセージ本文は読まない|既存Windows機能。外部固定/保管先の料金はUNKNOWN。API clientは候補。新provider/source/転送先の設定は今回は行わない|Application metadataは既存elevated tokenで取得。非管理者ACL/書込/clear権限未検証。Security logは別権限|通常ディスク保持、今回再起動未試験。現設定Circular20MiBで永続無限履歴ではない|同じWindowsのログは外部固定ではない。削除/循環/古いログ復元への保証なし|保証なし。restore方式やログbackupを含む評価未実施|Clear/Write権限や管理者を考慮する必要。イベントID/RecordIdだけを不変counterにしない。難度中、強い外部固定は高。retention/overflow/forwarding/ACL/監査異常時停止|
|E. Windows側の別ディレクトリ|VERIFIED visibility: /mnt/cは別deviceの9p mount。保存/ACL試験は行わない|既存ディスク範囲の候補。容量・backup運用費別。保存adapter/必要なら別権限broker。既存安全保存はLinux専用で、そのままDrvFsへ適用する保証なし|既存user directoryの可視性のみ。安全な権限分離の新設は未実施/要別承認|通常disk保持、今回未試験|WSL VHDだけの復元に対する分離候補。ただのdirectoryでは同権限改ざんを防げない|Windowsを含むimage/backup復元には保護なし|同user/管理者が両領域を書き換えれば独立信頼にならない。難度保存だけなら低、保護境界の確立は中〜高。ACL/owner/atomicity/fsync相当/backup範囲/削除管理|
|F. 外部の信頼済みAnchor|UNKNOWN: 対象authority/接続/認証は未登録・未検証。今回は外部Anchorへ通信しない|無料可否UNKNOWN。サービス/管理主体を先に選定する必要。認証済みclient/最新性・CAS・失効adapterが必要|client自体に管理者を要しない構成は候補だが実構成UNKNOWN|外部authorityが保持する契約なら候補、未実証|同PCのrollbackから独立したauthorityが最新headを保持し、freshに認証取得できる場合に有効|PC外で最新headが保持される設計は候補。実耐性UNKNOWN|local credential窃取/authority操作権限/古い応答replay、authority自身のrollback。難度高（trust契約/認証仕様次第）。別管理主体、可用性、freshness、audit、失効・障害時拒否|
|G. 署名付きチェックポイント|UNKNOWN: authority/trust key/形式未確定。署名/鍵作成は実施しない|選定なし。実鍵保護/発行運用が無料とは断定しない。検証client/公開trust root/最新head authorityが必要|公開証拠検証自体と鍵保護/provisioningは別。実権限要件UNKNOWN|署名bytesは保存可能だが、最新性は別途保持が必要|署名単独では防げない。正しく署名された古いcheckpointも有効|署名だけでは保護なし。外部の最新head又は保護counterが必要|valid old proof replay、信頼root差替え、鍵/発行元侵害。難度高（canonical format/鍵失効/最新性）。公開root配布、sequence/freshness、発行と失効、鍵侵害対応|

イベントログのread/write/clearは別の権限で、現在のApplicationログは循環型である（MS7/MS10）。ローカルログを外部固定された不変Anchorとみなさない。Windows directoryがWSL VHD外に見えることと、同user/管理者/全PC復元から独立していることは別。

## F. 攻撃モデル再評価

VERIFIEDは既存の隔離Mockによる限定的検証。Windowsの実復元耐性を示す表現ではない。

|攻撃|分類|根拠・条件|
|---|---|---|
|1. Registryのみ巻き戻し|VERIFIED|隔離Mockで検出済み。既存registryと現在witness不一致で拒否。`tests/mock_rollback_guard.rs::registry_only_rollback; tests/persistent_mock_registry.rs::old_registry_rollback_detected`|
|2. チェックポイントのみ巻き戻し|VERIFIED|隔離Mockで検出済み。現在Registryとの不一致を拒否。`tests/mock_rollback_guard.rs::witness_only_rollback`|
|3. Registryとチェックポイントの同時巻き戻し|PARTIAL|最新Mock Anchorを親memoryに保持する間だけ検出。本番永続Anchorは未確保。`tests/mock_rollback_guard.rs::simultaneous_rollback_detected_with_retained_anchor`|
|4. Anchorも含めた同時巻き戻し|NOT PROTECTED|旧Anchor+整合旧pairの再利用は受理されることをMockで確認。`tests/mock_rollback_guard.rs::anchor_and_storage_rollback_together_remain_undetectable`|
|5. Windows復元ポイントによる巻き戻し|UNKNOWN|実System Restore未実行。標準System Restoreはpersonal filesを戻さない説明であり全disk rollbackと同義ではない。採用先の復元範囲未確認。`MS8 System Restore overview; no restore experiments`|
|6. WSL仮想ディスク全体の復元|UNKNOWN|実VHD復元未実施。Windows別mountは分離候補だが復元範囲/ACL未証明。Mock Anchorは親process喪失に耐えない。`local /mnt/c separate device; MS9 WSL export/import; Mock anchor memory-only`|
|7. 同一ユーザー権限による改ざん|NOT PROTECTED|現実装は全state再登録/legacy bypassに未対応。Windows同userのAPI権限とACLは今回未実測。`tests/mock_rollback_guard.rs::reenrollment_after_anchor_loss_is_not_safe_recovery; legacy_unguarded_path_can_bypass_retained_anchor`|
|8. 管理者権限による改ざん|NOT PROTECTED|管理者から隔離されたauthorityを現実装は持たない。Windows改ざん実験は行っていない。`Mock memory/同PC file trust model; existing Windows token elevated; no protected authority configured`|

通常のWindows System Restoreはsystem files/Windows registry/settings/programsを戻し、personal filesは対象外という公式説明（MS8）。完全image復元、WSL VHD snapshot、別のpoint-in-time restore製品と同じものとして扱わない。実保存先の復元対象を確認せず「Windows復元で必ず戻る/必ず残る」と断定しない。

現在Windows起動tokenがelevatedであることからも、同権限攻撃者に対して単に同じWindows userのDPAPI/credential/ディレクトリへ移す案を独立信頼として採用しない。APIが動くことは防御境界の成立とは別。

## G. 推奨方式

**同一PC上の全状態rollbackや同権限管理者まで対象にするなら、F：別管理主体の外部最新Anchorを第一候補とする。** ただし外部authorityは未選定・未接続で、「現在利用可能」とは認定しない。認証済み最新head、sequence/CAS、replay拒否、失効、authority自身のbackup/復元、障害時fail-closedを契約化する必要がある。Gの署名はその補助になり得るが、署名単独で最新性は示せない。

ローカル完結が必要ならA：認識されたTPM2.0を第二候補として、非管理者でのread-only capability確認とNV/reset契約を先に調べる。TPM provisioning/鍵/NV書込/Windows設定・権限変更は今回範囲外。まだ利用可能と確認できていないhardware anchorを本番前提にしない。

B/C/Dは機密性や補助監査、EはWSL VHDからの保存範囲分離の候補であり、現時点で単独のrollback防御として推奨しない。

## H. オフラインテスト

既存 `scripts/test_mock_rollback_guard.py` を変更せず実行：

```bash
PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_mock_rollback_guard.py --output <新規の一時JSONパス>
```

Linux seccompでsocket/connect/bind/listen/accept/accept4/io_uringを拒否し、Cargo --offline --lockedと全子へ継承。IPv4/IPv6/Unix拒否probe確認。匿名Unix socketpairのローカルIPCのみ許可。407件成功/0失敗（Mock Guard27＋既存380）。新規テスト0件、既存helper ignored数を成功へ加算しない。限界確認テストの成功は防御成立を意味しない。PC/サービス再起動はせず、既存の隔離child停止試験だけを実行。

Windows機能の能力照会はテスト407件へ加算していない。Windows read-onlyプロセスはネットワーク遮断runnerとは別であり、外部へ意図的なリクエストはしていないがOS内部通信全体を計測して0と証明したものではない。公開資料閲覧も別途許可範囲で行った。

## I. 追加・変更ファイルと保全

新規は本Markdownと対応JSONだけ。Registry/Verifier/Mock Anchor/解析consumer、テスト/runner、Cargo依存、既存設定・過去記録を変更していない。開始時360ファイルのhash一致を確認し、既存の未commit変更を保持。

調査用コードと検証出力は/tmpに限定。Windows側はmetadata照会のみで、保護領域・credential・TPMへの明示書込、設定変更、管理者取得、サービス/PC再起動、DevNet通信、署名/送金/秘密鍵操作、AGP/Telegram/Latch、本番Agent、GitHub/Notion書込は0件。

Windowsによる通常のprocess監査/モジュールcache等の自動OS処理まで不変と保証していない。新たな保護情報を作ったり既存credential/ユーザーデータを攻撃試験に利用したりしていない。

## J. 次の最小作業・概算

1. 外部authorityのowner、対象脅威（一般user/管理者/全PC復元）、保持期間/費用/認証、最新head/CAS/失効・復旧契約を決める。0.5〜1人日目安、外部回答待ち除外。
2. 契約が決まった場合だけ、既存Mock Guardの同一Snapshot入口へproviderの判定結果を結合するオフライン契約fixture/否定試験を追加。1〜2人日目安。既存と重複する新しいMock Anchorは作らない。
3. ローカル案を優先する場合は、**管理者を取得しない別の標準user session**でTBS/version等の安全なread-only能力を確認する方法とNV policy資料をレビュー。0.5〜1人日目安。標準user起動ができない場合はUNKNOWNを維持。権限変更・TPM操作は別承認・別タスク。

実外部接続・credential作成・TPM実adapter・本番資格化の総工数は方式未確定のためUNKNOWN。見積りは実測/確約ではない。

**結論：Windowsの保護部品は存在するが、今回のread-only確認だけでは、本環境で同時rollbackに耐える独立した信頼基準を確保したとは判定できない。現時点は未確保で、本番接続不可。**

## 公式出典（確認日2026-11-08）

- **MS1** [Command-line interop](https://learn.microsoft.com/en-us/windows/dev-environment/wsl-interop)：Windows実行ファイルをWSLから起動できる仕様。今回の成功は管理者tokenを継承したmetadata照会であり、非管理者API利用の証明ではない。
- **MS2** [Description / flags / Remarks](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata)：ユーザー/マシンscopeの暗号化保護。古い正しいciphertextの再利用防止とは別。今回はAPI型の存在だけ確認し暗号化/復号を実行していない。
- **MS3** [Description / Requirements](https://learn.microsoft.com/en-us/windows/win32/api/wincred/nf-wincred-credreadw)：current tokenのlogon sessionに結び付いたcredential setを読むAPI。今回既存資格情報を読んでいない。
- **MS4** [Persist](https://learn.microsoft.com/en-us/windows/win32/api/wincred/ns-wincred-credentialw)：session/local-machine/enterpriseで保持範囲が異なる。永続性は単調性を意味しない。
- **MS5** [Purpose](https://learn.microsoft.com/en-us/windows/win32/tbs/tpm-base-services-portal)：Windows TBSはTPM accessを仲介する機能。現在のNV counter権限・reset耐性はこの説明だけで確定しない。
- **MS6** [Description / Return value](https://learn.microsoft.com/en-us/windows/win32/api/tbs/nf-tbs-tbsi_getdeviceinfo)：TPM version取得のread-only API候補。今回このAPIは呼び出していない。
- **MS7** [Fields: Circular = 0](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.eventing.reader.eventlogmode?view=windowsdesktop-9.0)：観測したApplication LogMode=0は循環型。外部固定された単調Anchorとは扱わない。
- **MS8** [System Restore overview](https://support.microsoft.com/en-us/windows/experience/backup-recovery/system-restore)：通常のSystem Restoreはsystem files/Windows registry/settings/programsを戻し、personal filesへ影響しない説明。完全ディスクimage復元と混同しない。
- **MS9** [Export a distribution / Import a distribution](https://learn.microsoft.com/en-us/windows/wsl/basic-commands)：WSL snapshotのexport/import機能。実行していない。
- **MS10** [Summary](https://learn.microsoft.com/en-us/troubleshoot/windows-server/group-policy/set-event-log-security-locally-or-via-group-policy)：イベントログはRead/Write/Clearの権限を持つ。設定変更はしない。

追加参考：
- [Outputs](https://learn.microsoft.com/en-us/powershell/module/trustedplatformmodule/get-tpm?view=windowsserver2025-ps)：TPM情報cmdletにはOwnerAuth等も含まれる。今回Get-Tpmは存在のみ照会し実行しない。
- [Description / authorization options](https://tpm2-tools.readthedocs.io/en/latest/man/tpm2_nvincrement.1/)：NV counterを増加するツール仕様。Windowsでこのcounterが利用可能との証明ではない。ツール実行/インストールなし。
