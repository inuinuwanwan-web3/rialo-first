# Registry rollback攻撃モデル・Mock Anchor検証 — 2026-11-08

## A. 総合判定：PARTIAL

新規27件・既存380件、計407件成功/0失敗。独立した**本番**信頼基準は未確保。完全なrollback防止、本番取得元認証、本番接続を許可したとは扱わない。production_use_allowed=false、実取得元UNVERIFIEDを維持。

既存永続Registry/復旧/単調revision/失効状態遷移/保存/Verifier/consumer/監査を再利用した。採用したのはテスト親processのメモリに最新generationと完全管理history digestを保持する**Mock独立Anchor**。ディスク2領域だけの巻き戻しを検出できる条件と、Anchor喪失・同時巻き戻し・旧API迂回の限界を両方テストした。

## B. 攻撃別の検出範囲

前提：攻撃対象は隔離temp内の合成Registry/witnessのみ。「既存」は追加Guardを通さない従来経路。「今回」はGuard入口を通り、正しい最新Anchorを親メモリに保持している場合。既存のlockは通常writerの協調排他であり、ファイルを直接書き換える同UID攻撃者を強制隔離する権限境界ではない。

|攻撃|既存の検出範囲|今回の追加範囲と限界|根拠テスト|
|---|---|---|---|
|A. Registryのみ巻き戻し|検出可能：現在witnessとのhash/generation不一致|既存照合で拒否。Mock Guard追加は不要。|`tests/mock_rollback_guard.rs:141`|
|B. チェックポイントのみ巻き戻し|検出可能：現在Registryとの不一致|既存照合で拒否。|`tests/mock_rollback_guard.rs:149`|
|C. 両方の同時巻き戻し|検出不能：整合した旧ペアなら受理|最新Mock Anchorが親メモリに残る場合のみ検出。Anchorも戻る/失われる場合は検出不能。|`tests/mock_rollback_guard.rs:157`|
|D. 失効済み取得元の復活|通常APIの再登録/更新は拒否。旧ペア復元や整合したhistory書換えは検出不能|失効を含む既知historyの削除・改変を保持Anchorで検出。非Guard経路の迂回は未防止。|`tests/mock_rollback_guard.rs:166`|
|E. revision偽装|不正な遷移/減少は検出。妥当な大きいrevisionとhead再hashは検出不能|同じ高さの既知history改変を検出。新しい未承認historyも拒否。explicit advanceは管理者認証ではない。|`tests/mock_rollback_guard.rs:184`|
|F. Registryファイル差し替え|symlink/hardlink/不正権限/不整合は検出。整合した偽ペアや同一内容差替えは限界|既知historyの差替えは検出。同一の内容と意味を保つ差替え自体は検出不能。|`tests/mock_rollback_guard.rs:208`|
|G. 古いバックアップ復元|片側のみなら検出。旧ペア全体なら検出不能|保持Anchorより古いgenerationを拒否。Anchor込みの旧バックアップは検出不能。|`tests/mock_rollback_guard.rs:175`|
|H. 並列更新中の不一致|通常writerは排他lock/CAS。途中状態はpendingで拒否|同一loaded SnapshotへGuardを適用してVerifierを復元。lockを無視する同UID/ホスト攻撃まで保証しない。|`tests/mock_rollback_guard.rs:449`|
|I. 監査削除・巻き戻し|管理監査=Snapshotなので片側不整合は検出。管理監査とhead同時rollbackは検出不能|管理historyの削除/巻き戻し/時刻書換えを保持Anchorで検出。拒否/consumer監査の外部固定は未実装。|`tests/mock_rollback_guard.rs:238`|

既存根拠：`examples/support/persistent_mock_registry.rs:69` のseq/revision/失効状態遷移、`:240` のpending/witness照合、`:284` のCAS/耐久commit、`:317` の明示復旧。symlink/hardlink/owner/permissionは既存safe_observation_saveのdirectory/private_file/read/unchangedを再利用。

検出不能を明示的に確認したケース：

- `tests/mock_rollback_guard.rs:262`：anchor_and_storage_rollback_together_remain_undetectable。テスト成功は防御成功ではなく、限界を再現できたという意味。
- `tests/mock_rollback_guard.rs:271`：reenrollment_after_anchor_loss_is_not_safe_recovery。テスト成功は防御成功ではなく、限界を再現できたという意味。
- `tests/mock_rollback_guard.rs:362`：legacy_unguarded_path_can_bypass_retained_anchor。テスト成功は防御成功ではなく、限界を再現できたという意味。
- `tests/mock_rollback_guard.rs:227`：identical_file_replacement_is_semantically_indistinguishable。テスト成功は防御成功ではなく、限界を再現できたという意味。
- `tests/mock_rollback_guard.rs:381`：acknowledging_forged_extension_is_not_authentication。テスト成功は防御成功ではなく、限界を再現できたという意味。

## C/D. 独立信頼基準の比較・環境確認

この環境はkernel `6.18.33.2-microsoft-standard-WSL2`。read-onlyで確認したところ、/sys/class/tpmは空、/dev/tpm0と/dev/tpmrm0は見えず、tpm2_getcapも未インストール。Windowsホストの物理TPM有無や別broker利用可否はUNKNOWN。デバイス・Windows設定・ACL・サービスを変更せず、TPMコマンドも実行していない。

本番用外部checkpoint/署名authority/外部append-only監査の登録・接続・認証は未実装/未確認。ローカルの別directoryを「独立した保護領域」とは認定しない。公式WSL資料にはsnapshot export/importがあり、同じimageに含まれる状態を一緒に復元する脅威を考慮する（末尾出典）。実際のexport/importは行っていない。

以下は設計比較であり、利用可能性の実測やサービス推奨ではない。料金・機器・権限・認証が不明なものは無料/利用可能と断定しない。

|方式|攻撃/同時rollback検出条件|難度|無料可否|WSL2現状|運用負担・残存経路|
|---|---|---|---|---|---|
|1. 保護領域の単調カウンタ＋状態digest|独立領域に保持した最新counterとdigestで古い状態・同高forkを拒否。counter単独は同高の改ざんを識別できない。。保護領域が同じrollback対象でなく、読取/更新authorityも信頼できる場合のみ有効。|中〜高|Mockは外部課金なし。実ACL分離/host brokerの利用可否・追加費用は未確認|同じWSL内の別directoryだけでは不十分。ホスト側broker/別owner等は未構成・UNKNOWN|権限・原子的更新・障害復旧・counter再初期化禁止の管理が必要。保護領域のreset/backup rollback、同UID/host権限、counterとdigestの不整合。|
|2. 外部の信頼済みチェックポイント|認証した外部authorityが保持する最新generation/digestへ照合。外部authorityが独立して最新状態を保持する場合に有効。|中〜高|サービス未選定、無料可否UNKNOWN|client実装は候補だが接続・認証・可用性は未検証|authority owner/利用権・認証/失効・障害時fail-closed・監査。外部応答のreplay、authority compromise、停止、照会先偽装。|
|3. 署名付き状態証明|信頼鍵で署名者と対象bytesを結合できるが、正しい古い署名も検証に通る。署名だけでは防げない。信頼できる最新sequence/時刻/失効情報が別途必要。|高（形式/鍵/鮮度/authority仕様待ち）|ライブラリがあっても鍵保護/発行運用を無料と断定できない|実方式はUNKNOWN。今回は署名/秘密鍵を一切使用しない|鍵登録/rotation/失効・canonical encoding・replay防止。有効な旧証明のreplay、鍵侵害、失効情報のrollback。|
|4. TPM等ハードウェア保護|TPM NV counterは候補。状態digest/authorityと結合する設計が必要。物理NVがディスクbackupと独立して保持される前提で有効。vTPMやreset耐性は別途確認。|高|tpm2-toolsは公開されているが、既存ハード有無/追加費用はUNKNOWN|この実行環境では/dev/tpm0,/dev/tpmrm0なし、/sys/class/tpm空、tpm2_getcapなし。Windows hostのTPM不存在は意味しない|NV provisioning/権限/reset/消耗・障害復旧/host broker。clear/reset、NV再作成、VMとvTPM同時snapshot、host侵害。|
|5. 監査ログの外部固定|外部に固定した最新headと完全性/整合性証拠で削除・履歴分岐を検知する構成。外部headが保持され、最新headを信頼して取得できる場合に有効。|中〜高|保存先/料金/保持保証は未選定、UNKNOWN|接続・認証・append-only/削除権限を含め未検証|retention/rotation/公開or機密範囲・最新head配布・障害時拒否。ログ運営者/削除権限侵害、古いhead配布、誤った独立性。|

## E. 採用した最小防御と同時rollback耐性

`examples/support/mock_rollback_guard.rs:28` のcapture_for_testは、正しい初期状態を信頼するテストcontrollerが既存Registryからgeneration/history digestを保持するだけ。これは認証済みbootstrapではない。JSONからAnchor成功を自己申告するconstructorや実signature/secretを追加していない。

`:37` のprefix検査はgeneration減少と既知prefix改変を拒否し、`:61` のcheck_eventsは最新Anchorと完全一致しなければ拒否。新しい正常状態も `anchor_not_current` として止め、`:48` の明示advance_for_testで既知prefixを保った延長だけを承認する。Anchorの保存・復元・永続署名はない。

`:68` のrunは既存Registryの `run_with_guard` (`examples/support/persistent_mock_registry.rs:385`) に接続する。**同一loaded Snapshot**にAnchor判定を適用し、そのままVerifierを復元する。判定用読込とconsumer用再読込の隙間を作らない。通常writerのlockはconsumer完了まで維持する。

拒否理由はanchor_unavailable/stale_state/history_mismatch/not_current/registry_invalidの固定5種類。既存の耐久拒否監査へ追加し、拒否データを保存/consumerへ渡さない。監査失敗でも成功や解析へfallbackしない。監査にはMock source context/run ID/input hashと固定理由が残る。実credentialや環境変数を記録しない。

出力にanchor_scope=OFFLINE_TEST_PARENT_MEMORY_ONLY、independent_production_anchor_verified=false、production_use_allowed=falseを明示する。MATCHED_TEST_MEMORYは模擬Anchor一致だけで、実RPC認証/account存在/Tx成功を意味しない。

保証は**最新Anchorを攻撃対象の外に保持できるテスト実行中だけ**。親processの再起動・喪失・memory rollback・同UIDによるprocess侵害・新たなcaptureでの誤った再登録には耐えない。明示advanceは管理者認証ではなく、整合した偽の延長をcontrollerが承認すれば受理できる。既存Registry::runを直接使う経路は互換性のため残っており、Guard強制/迂回防止は未実装。

## F. オフライン検証

実行：

```bash
PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_mock_rollback_guard.py --output <未存在の一時JSON>
```

Linux seccompを導入してからCargo --offline --lockedと既存runnerを実行。IPv4/IPv6/Unix socket拒否probeを確認。socket/connect/bind/listen/accept/accept4/io_uringの外部通信経路を子へ継承して拒否し、匿名Unix socketpairのローカルIPCだけを許可。

|対象|成功|失敗|
|---|---:|---:|
|新規Mock Anchor/攻撃再現|27|0|
|既存永続Registry|46|0|
|従前回帰|334|0|
|既存合計|380|0|
|全体|407|0|

全既存380件は今回実行した結果。新規1件の実SIGKILLで、親Anchorを残したまま子の書込を中断→通常open拒否→明示recover→Anchorの再承認が必要、を確認。既存Registry21停止点と以前11停止点は既存単体に含む。ignored child driverを別成功へ数えず、停止点の数も成功件数へ重複加算しない。

初回一括406件の成功後、同一SnapshotへのGuard接続とテスト1件を追加し、全407件を再実行して成功。新規ケースの詳細と既存runner結果を対応JSONへ格納した。限界確認テストも含むため、この数字は407種類の攻撃を防げるという意味ではない。

## G. 追加・変更ファイル

追加：
- examples/support/mock_rollback_guard.rs
- tests/mock_rollback_guard.rs
- scripts/test_mock_rollback_guard.py
- 本Markdown・対応JSON

変更：
- examples/support/persistent_mock_registry.rs:385 — 同一Snapshotに判定callbackを適用するcrate内入口。旧runは従来どおり許可callbackで呼び、既存API互換性を維持。
- examples/support/audited_observation_save.rs:439 — Anchorの固定拒否理由5種類だけを監査allowlistへ追加。

## H. 影響と保全

既存解析・Verifier・保存ロジック・依存関係・本番設定は変更しない。開始時355ファイル中、意図した2ファイル以外353ファイルのhash一致を確認し、既存の無関係な未commit変更を維持。実Registry/ユーザーデータではなく、隔離tempの合成dataだけで攻撃再現。新規本番保存先/認証情報は作成していない。

DevNet RPC/HTTP、署名/送金/秘密鍵、本番Agent、AGP/Telegram/Latch、稼働サービス操作、commit/push、Notionは0件。比較に必要な公式公開ドキュメントの閲覧のみ実施したので、作業全体のHTTPが0件とは報告しない。オフラインテストの外部通信は0件。

## I. 未検証・残存リスク

- 本番独立anchor・永続性・認証されたbootstrap/更新/失効authorityは未確保。
- Anchorを含む全状態のrollback、親process喪失/再起動、root/host管理者/同UID侵害、再登録、非Guard経路の迂回。
- 拒否監査やconsumer監査自体の外部固定・削除/rollback耐性。今回固定したのは管理historyの既知prefixだけ。
- 新しいhistory延長の実管理者認証、同一内容file差替えの検知、実停電/媒体故障、長期容量/retention/rotation。
- 公式RPC認証/ledger proof/台帳識別・信頼時刻・本番consumer契約は前回同様未確定。

## J. 次の優先作業と概算

最優先は**何を攻撃者が変更できるかを定め、WSL imageと一緒に戻らない最新headのownerと保護領域を選ぶこと**。host側broker、別管理主体のcheckpoint、保護hardware等を利用可能と決め付けない。必要なread-only確認と仕様合意0.5〜1人日目安。採用した保護anchor契約のオフラインadapter/否定fixtureは1〜2人日目安。

本番実装には、認証された初期登録/更新/CAS・永続anchor・Anchor喪失時の復旧拒否・唯一のconsumer入口・外部監査固定を先に確定する。新しい外部接続・サービス・host権限/ACL・TPM操作は別途承認が必要で、今回は実行しない。実方式・待ち時間・長期運用を含む総工数はUNKNOWN。概算は確約/実測値ではない。

**本番接続不可。完全なrollback防止実装とは判定しない。**

## 公開一次資料（確認日2026-11-08）

- [Export a distribution / Import a distribution](https://learn.microsoft.com/en-us/windows/wsl/basic-commands)：WSL distribution snapshotのexport/import機能を公式資料で確認。今回実行していない。独立していない同一image内データは一緒に復元されうるという脅威整理の根拠。
- [DESCRIPTION / OPTIONS](https://tpm2-tools.readthedocs.io/en/latest/man/tpm2_nvincrement.1/)：NV index counterのincrementと認可hierarchyの説明。現在のWSLで利用可能とは示していない。
- [NV Counter (search-indexed specification excerpt)](https://trustedcomputinggroup.org/wp-content/uploads/Trusted-Platform-Module-2.0-Library-Part-1_Architecture-V185-RC4_12Dec2025.pdf)：NV counter読取値の単調性に関するTCG仕様記述。検索索引の該当説明のみ確認。実TPMへの通信/操作なし。
