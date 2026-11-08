# Mock取得元Registryの永続保存・復旧・監査 — 2026-11-08

## A. 総合判定：PARTIAL

オフラインMockの登録/安全保存/更新/失効/再読込/監査/復旧/Verifier統合は実装・検証済み。新規46件、既存334件、合計380件成功・0失敗。

**未保証の境界：Registryと独立チェックポイントを同時に古い整合した状態へ巻き戻す攻撃は検出できない。** ローカル2ファイルのhash一致は真正性や改ざん不能性を証明しない。外部の信頼できる単調anchorが未実装のため、無条件のrollback耐性や本番利用までPASSとしない。source_authentication=UNVERIFIED、production_use_allowed=falseを維持する。

既存公式RPC調査・Mock Adapter・Verifier・安全保存・wrapper/consumer/監査を再利用し、実DevNet認証仕様の再調査や新しいAgentは追加していない。

## B. 実装機能

|機能|実装/根拠|範囲・制約|
|---|---|---|
|登録・永続policy|`examples/support/persistent_mock_registry.rs:260`|既存Verifierで完全一致のcompiled mock fixtureだけを登録。policy全文をSnapshotのmock_policyへ保存し、読み出し時もcompiled fixtureに照合。任意source/credentialの自己登録は禁止。|
|監査と状態の一体保存|`examples/support/persistent_mock_registry.rs:33`, `examples/support/persistent_mock_registry.rs:69`|version/scope/production=false/mock_policy/events。各eventはseq/action/revision/at_utc。管理監査から状態を再構成し、別々に食い違うauthフラグを持たない。|
|再読込・照合|`examples/support/persistent_mock_registry.rs:240`|型、必須field、未知/重複JSON key、scope、時刻、順序、状態遷移、件数、チェックポイントgeneration/hashを検査。欠落や破損を空registryへ変換しない。|
|更新・失効|`examples/support/persistent_mock_registry.rs:265`|updateはpolicy revisionのみの増加。network/address/method/認証方式/期限は既存固定fixtureのまま。失効は終端状態で、再登録・更新・古いrevisionを拒否。|
|競合制御|`examples/support/persistent_mock_registry.rs:284`|両storeの排他lockとexpected_generationによるCAS。保持中は別writerを拒否。generationとpolicy revisionを区別する。|
|安全保存|`examples/support/persistent_mock_registry.rs:135`|private一時file、write、file fsync、読戻し、atomic rename、親dir fsync。既存safe_observation_saveのdirectory/private_file/read/unchanged/dirfd固定処理を再利用。|
|復旧|`examples/support/persistent_mock_registry.rs:317`|pendingがあれば通常open/runを拒否。明示recoverで検証済みcheckpointに一致するbefore/afterだけを選択し、復旧eventを耐久保存。consumerや不確定な操作の自動再実行なし。|
|Verifier接続|`examples/support/persistent_mock_registry.rs:373`, `examples/support/offline_source_verifier.rs:37`|loadごとに状態を再検証し、そのrevision/失効状態からMock Verifierを復元。registry lockをconsumer終了まで保持して、通常writerの失効競合を防ぐ。|

管理失敗/拒否は固定のResult理由を返す。成功した登録/更新/失効と完了した復旧はregistry内eventsへ耐久記録する。監査を書けない場合、成功を返さず保留状態にする。拒否された管理API呼出し全件の独立した永続監査は未実装で、必要なら別の信頼できる監査入口が必要。破損しているRegistryへ拒否ログを無理に追記しない。

## C. 保存先・コミット・復旧

保存先はcallerが指定する**存在済みの絶対パスのprivateディレクトリ2個**。本番既定保存先を持たない。片方を他方の配下にはできず、同じinodeの別名も拒否する。

```
<registry-dir>/registry.json       policy + 完全な管理events
<registry-dir>/transaction.json    更新中のみ、検証済みbefore/after
<registry-dir>/.registry.pending   一時書込（残存時は通常利用拒否）
<registry-dir>/.observation.lock   既存方式の排他lock
<witness-dir>/head.json           generation + Snapshot SHA-256
<witness-dir>/.registry.pending   チェックポイント一時書込
<witness-dir>/.observation.lock
```

更新順序：

1. 現状態とwitnessを照合、expected_generationとrevision/時刻を検査。
2. before/afterを含むtransactionを一時file→fsync→rename→dir fsyncで確定。
3. 監査とpolicy/stateを含む新registryを同じ手順で確定。
4. witnessを同じ手順で確定。
5. transactionを削除してdir fsync。成功を返す。

監査とstateが一つのSnapshotなので、監査に失敗したのに認証stateだけが成功するコミットを作らない。段階途中で失敗するとtransaction/pendingが残り、通常利用はfail-closed。旧完全状態はtransaction.beforeと旧witnessで追跡できる。

明示recoverはwitnessがbeforeを示すならbefore、afterを示すならafterを選ぶ。どちらにも一致しなければ停止。symlink/権限不正/破損transaction/不正時刻も停止する。最後にrecover eventを新しいtransactionとして保存し、復旧操作が途中停止しても通常入口はpendingを拒否する。

**未確定の失効intentを自動再試行しない。** witness更新前に停止した失効は未コミットなので、明示recoverで失効前状態へ戻る。失効成功とは記録しない。運用者はeventsを確認して、必要なら新しいgenerationを指定して失効を改めて行う。witnessが失効後を示せば失効を維持する。失敗戻り値だけで「必ず未コミット」と判断せず、再読込/復旧で確定段階を確認する。

初期化は両storeが未初期化の場合のみ明示実行する。片側欠損/初期化途中/既存状態があれば初期化で上書きしない。初期化途中の損傷を自動修復する機能はなく、保留のままにする。

## D. Verifier統合

```
Mock producer (既存private mock evidence)
 → 永続Registryの現在状態・witness照合
 → 復元Verifier (登録/失効/期限/network/address/method/hash/time)
 → 安全保存
 → 既存wrapper
 → 既存report_analysisの解析ロジック
 → consumer監査
```

既存Verifier::runが模擬peer結果・形式・鮮度を判断し、拒否時には既存のconsumer監査へ理由を残す。Registry自身のload失敗時はstatus=blocked/consumer_invoked=falseを返し、保存/解析には進まない。この場合、信頼できないregistry監査へ新規成功記録は作らず、理由は戻りJSONに残す。

空registry、失効、期限切れ、古いrevision、stale、改ざん、registry破損はconsumerに渡さない。保存/解析ロジックは無変更。freshやMock認証成功をaccount存在/Tx成功/実取得元認証として扱わない。

## E. テスト結果

実行：`PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_persistent_mock_registry.py --output <未存在の一時JSONパス>`。

Linux seccompでsocket/connect/bind/listen/accept/accept4/io_uringを拒否し、全Cargo build/test/子processへ継承。Cargo --offline --locked。匿名Unix socketpairのローカルIPCのみ許可。IPv4/IPv6/Unix拒否probeを確認。新規依存を取得していない。

|対象|成功|失敗|
|---|---:|---:|
|新規Registry単体・統合|46|0|
|既存Verifier|32|0|
|以前の既存回帰|302|0|
|既存合計|334|0|
|全体|380|0|

通常終了・再起動検証は別test executableを4回起動し、登録→新process読込→失効→新process読込を確認。稼働中サービスを再起動していない。

transaction.json/registry.json/head.json各々について、created/partial/before_fsync/after_fsync/before_rename/after_rename/committedの計21点でテスト子processを実SIGKILL。残存状態の通常利用拒否と明示復旧、witness確定に対応したbefore/after選択を確認。1つのパラメータ化テストに含み、21を成功件数へ重複加算しない。通常ignoreのchild driver1件も成功へ加算しない。既存の停止試験11点は既存334件に含む。

ほか、登録全文binding、重複/失効後再登録、policy revision更新/rollback、期限切れ、stale/改ざん、JSON破損、audit改変/保存途中エラー、欠損、lock/並列更新CAS、パストラバーサル、symlink、hardlink、権限、片側rollback、件数上限128、既存consumer data保全を確認した。

**両側同時rollbackテストは「検出不能という限界」を確認するテスト**。このテストの成功をrollback防止の保証として数え替えない。全テスト成功と総合PARTIALは矛盾しない。

## F. 追加・変更ファイル

新規：
- examples/support/persistent_mock_registry.rs
- tests/persistent_mock_registry.rs
- scripts/test_persistent_mock_registry.py
- 本Markdown・対応JSON

変更：examples/support/offline_source_verifier.rs:37。検証済みMock revision/失効状態のcrate内復元関数のみ追加。旧API・解析意味を維持。

Cargo.toml/lock、実producer、既存safe save/audit/解析、過去記録、本番設定は無変更。

## G. 既存機能・保全

既存334件は今回runnerからすべて再実行して成功。以前の成功実績の流用ではない。開始時350ファイルのうち、意図したVerifier1ファイル以外の349ファイルはhash一致。無関係な未commit変更を保持し、新規は実装/テスト/runner/報告書2件の5ファイル。ビルド成果物と隔離一時テストdataは開発用であり本番dataではない。

DevNet/RPC/HTTP、署名/送金/秘密鍵、本番Agent、AGP/Telegram/Latch、サービス操作、GitHub commit/push、Notion、本番設定変更は0件。production_use_allowed=falseを維持。サービスの自律的な状態変化まで監視して不変を保証した意味ではない。

## H. 未検証・未保証

- 両store同時rollback、同UIDによるhistory再構成とhead再hash、store全削除後の再bootstrapを阻止する外部anchor/権限分離は未実装。witnessは独立したrollback範囲で保持するという運用前提。
- hashは内容整合性と独立保存状態の比較のみ。署名や実取得元の認証ではない。
- policy内容変更/期限延長/複数source/復帰許可は未実装。既存単一Mock fixtureのrevision更新に限定。
- 全管理失敗試行の永続監査、復旧自身の全停止点、初期化途中自動復旧、実停電/媒体故障/OS以外のfilesystem保証は未資格化。
- 監査128events上限で停止。自動rotation/削除/期限切れ/空き容量管理なし。復旧eventの余地がなければ復旧もfail-closed。
- 実TLS/公式proof/台帳identity、実clock/許容鮮度、本番consumer契約/迂回防止、global exactly-once、長期運用は未検証。

## I. 次の優先作業

1. 単調checkpointの信頼境界を確定：registryと同時rollbackできない保持方法・owner・更新/失効承認・保管/復元手順を設計。まずオフラインの保護anchor契約と拒否fixtureから進める。
2. 明示復旧のbefore/after判断を運用者へ構造化表示し、失効intent未コミット時の再失効手順と管理拒否監査を整備。
3. 復旧途中の停止・容量上限/rotation・長期運用を追加検証。

## J. 本番までの残作業・概算

外部anchor契約/運用設計0.5〜1人日、合意した契約のオフラインadapter/否定テスト1〜2人日を次の目安とする。実anchor方式/権限の変更は別途承認が必要で、今回は実施していない。

正規HTTPS endpoint/信頼authority/consumer保証契約は資料取得後0.5〜1人日、実TLS/evidence adapterと否定試験は仕様確定後2〜5人日目安。公式proof・実保存/consumer/時計/監査運用・長期資格化の総工数は要求未確定のためUNKNOWN。見積りは提案であり実測や確約ではなく、外部回答待ち/通信承認待ちを含まない。

**本番接続不可。** 今回の成果はMock永続化と限定脅威モデル下の復旧・拒否検証まで。実通信・本番接続・権限変更は行わず終了する。
