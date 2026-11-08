# CLI観測JSONの安全保存と既存解析接続 — 2026-11-08

## A. 総合判定：PASS（オフライン合成fixture限定）

既存のproducer/consumer調査、11/8wrapperと直近read-only調査の結論を再利用。実producerはstdoutのみ、自動保存なし、本番認証/consumer契約未確定という前提を変えない。新しいAgent、RPC、署名/送金、サービス操作を追加しない。

## B/C. 最小実装と呼び出し

明示した専用private directoryを先に用意し、合成CLI stdoutをstdinへ渡す：

```bash
# 下記は例。指定先は自分が所有する空の0700テストディレクトリにする。
cargo run --offline --locked --example cdk_save_observation -- \
  --destination /absolute/private-test-store/observation.json \
  --now 1970-01-01T00:00:09.000Z --max-age-ms 7000 \
  --target 11111111111111111111111111111111 \
  --fixture-policy synthetic-v1 \
  < tests/fixtures/observation_metadata/synthetic-1.json
```

7000msと1970年時刻はsynthetic試験用で、公式運用値ではない。実CLIの--executeを起動する機能はない。入力は最大1MiB、保存先の既定値/自動parent作成なし。任意command/認証情報を受け取らない。

entry：`examples/cdk_save_observation.rs:5`、保存API：`examples/support/safe_observation_save.rs:143`。既存wrapperは検証関数を同178行のvalidate_fixtureへ抽出し、storageと共用。synthetic-v2 fixtureを更新試験用に追加（同225行policy registry）。既存consumer解析処理を変更していない。

## D. 安全保存

- 明示absolute path、最終名observation.jsonのみ。traversal/秘密情報を含み得るpath/シンボリックリンクを拒否。
- Linux rootからdirectory FDをno-followで辿り、/proc/self/fdで保存先を固定。専用ディレクトリは所有uid一致・0700、fileは所有uid/0600/regular/nlink1を確認。未知の既存ファイルがあるdirectoryは拒否。
- `.observation.lock`のtry_lockで同時publicationを直列化。保存直前にdirectory/lock identityを再確認。
- create_newした`.observation.pending`へ書込→file fsync→readback一致検証→同directory内atomic rename→directory fsync→確定したobservation.jsonを読み戻す。
- 読み戻した同一bytesを既存wrapperへ渡し、鮮度/ポリシー/digestを再検証して既存analyzeを呼ぶ。原schema/元データは変換しない。
- rename前の失敗は旧observationを保持し、自分が作ったpendingだけを清掃。起動前からあるpendingは勝手に消さずrecovery_requiredで拒否。
- rename後の耐久性不確定はconsumerを呼ばず停止。完全な検証済み状態を残し、危険なrollbackはしない。停電後の耐久性/復旧まで保証しない。

根拠：safe_observation_save.rsのdirectory29行、publish204行、try_lock229行、sync270行、rename282行、directory sync287行。

同一の確定bytesはduplicate_skipped・exit3でconsumerを省略。既存より古い完了時刻への巻き戻しも拒否。保存と解析は単一transactionではなく、commit後crashで解析未実施になる可能性がある。再入力は自動解析せず停止するため、exactly-once保証とは呼ばない。異なる観測の解析完了順序や、wrapperを別途直接呼ぶ経路の重複までは制御しない。

## E. 取得元の信頼性

本番の取得元認証はUNVERIFIED、production_use_allowed=false。sourceラベルやSHA256だけを認証と扱わない。受入れるのはcompiled synthetic-v1/v2の明示的な合成producer識別・method/endpoint/transport/network/targetと、pinned bytesが全て一致するfixtureのみ。追加の自由文や秘密風fieldはdigest不一致で拒否し保存/ログへ反射しない。

stdoutのprovenanceにはproducer_id、source、取得method、観測完了時刻、network、target、validation_scope、policy_id、sha256を記録。保存reportのverification=not_assertedを保持する。これは自己申告を信頼済みに格上げした記録ではなくテストscopeのreceipt。本番の認証済みmanifest/永続監査receiptは未実装。

## F. wrapper/consumer接続

合成CLI出力bytes→既存validate_fixture→安全確定保存→確定bytes再読込→既存wrapperの毎回gate評価→既存report_analysisと同じanalyze→解析結果を確認した。fixture1のnot_found、fixture2のsuccessという元statusを維持するが、account_existence_verified/transaction_success_verified/action_authorized/source_authentication_verifiedはfalseのまま。

consumer拒否/失敗は解析結果なし。解析失敗でも確定した正常reportを破壊せず、同一入力の自動再試行をしない。保存の成否とconsumerの成否はsave_status/consumer_invoked/analysisで分離する。

## G/H. テスト

```bash
PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_safe_observation_save.py \
  --output /tmp/safe-observation-save-new-run.json
```

Linux seccompでsocket/connect/bind等を拒否し、全build/CLI/test childへ継承。既存ローカル依存のみ、Cargo --offline --lockedで実行。

- 新規単体27成功/0失敗。
- 新規保存CLI統合13成功/0失敗。
- 既存185成功/0失敗（wrapper単体22/CLI16/contract13/E2E16/回帰118）。
- 最終合計225成功/失敗0。開発中の保存戻り値bool→Option変更時の型エラーは修正済みで、最終検証は全件成功。

JSON破損/欠損/サイズ、不正path/traversal/parent・target・pending symlink、非private dir、途中書込・staged破損・rename前後故障、stale/未来、source/target/network/hash不一致、duplicate/rollback、busy lock、未知の旧data保全、追加field非反射、consumer failure後の正常report保持を確認。CLIは別process重複と正常更新も確認した。実disk full/停電/長時間運用を資格化したものではない。

## 変更一覧

追加：
- `examples/cdk_save_observation.rs`
- `examples/support/safe_observation_save.rs`
- `tests/safe_observation_save.rs`
- `tests/fixtures/trusted_sources/synthetic-v2.json`
- `scripts/test_safe_observation_save.py`
- `docs/cdk-readonly-safe-observation-save-2026-11-08.md`
- `docs/cdk-readonly-safe-observation-save-results-2026-11-08.json`

変更：`examples/support/gated_report_analysis.rs`（検証共通化と合成v2登録のみ）。他の既存320ファイルと無関係な未commit変更はhash/Git状態で保全確認。旧reportのsource hashは当時の記録として変更しない。今回の更新hashは対応JSONへ保存。

## I/J. 本番までの残作業と最優先事項

producerの実行主体/consumer owner、真正な取得境界、trust登録・配布/更新権限、時計と用途別鮮度、永続receipt、crash後の解析再開/重複契約が未確定。本番認証情報は作成・保存していない。まずsource認証・receipt所有権と復旧/idempotency契約を定め、fixture制限を広げる前にofflineで検証する。本番Agent/AGP/Telegramには接続しない。

今回の実RPC/HTTP、秘密鍵/wallet/署名/送金、AGP/Telegram/service操作、本番設定変更、commit/push、Notion書込は0。既存本番data/サービスへ操作していない。アカウント原因調査はPAUSED_UNKNOWN維持。作業完了後停止。
