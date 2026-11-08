# 実DevNet観測データ接続条件の証拠監査 — 2026-11-08

## A. 総合判定：PARTIAL

既存オフライン264検査は再実行して成功。実source認証・本番consumer契約・長期運用は未成立のため本番接続可とはしない。既存実装/設定は無変更、新規は本Markdownと対応JSONのみ。過去の原本探索やDevNet照会は繰り返さない。

## B. producer・保存・consumer

|段階|分類|入出力/呼出しと実行条件|更新/不足|根拠|
|---|---|---|---|---|
|DevNet producer|VERIFIED|public address/flags → AccountObservation。過去実行記録あり。今回取得しない。|明示1起動1観測、schedulerなし|`src/bin/devnet_account.rs:110`|
|JSON生成|VERIFIED|Report/Tracking → stdout common JSON。caller=devnet_account main。|自動ファイル名/保存なし|`src/bin/devnet_account.rs:176`|
|保存CLI|VERIFIED_FIXTURE_ONLY|合成stdin →明示private directory/observation.json。caller=手動CLI/試験。|呼出時のみ、定期更新なし|`examples/cdk_save_observation.rs:5`|
|監査付き保存|VERIFIED_FIXTURE_ONLY|合成stdin →store/data/observation.json + store/audit.json。checkpoint/errorで安全停止。|専用rootとrun-idを明示。既存flat storeの自動移行なし|`examples/support/audited_observation_save.rs:222`|
|形式/鮮度/source検証|VERIFIED_FIXTURE_ONLY|schema/target/source/time/digest →gateまたは拒否。|毎回caller now/max-age。実source policy未登録|`examples/support/gated_report_analysis.rs:188`|
|consumer引渡し|VERIFIED_FIXTURE_ONLY|同一検証済みbytesをprivate snapshotへ渡して既存analyzeを呼ぶ。|自動再解析なし。consumer失敗は成功にしない|`examples/support/gated_report_analysis.rs:166`|
|本番実接続|MISSING_OR_UNKNOWN|実producerから保存CLIへの本番orchestration・writer owner・Agent callsite未特定。|本番保存先/周期・実Agent consumer・認証契約UNKNOWN|`examples/support/audited_observation_save.rs:222`|

producerは--execute省略なら取得しない（`src/bin/devnet_account.rs:66`）。--json/--observation-metadataが共通形式/source時刻の生成条件。保存先は明示指定で、監査rootにaudit.json、data/observation.jsonを置く。rootやrun IDの実運用設定を推測で選ばない。手動CLI/試験callerはあるが自動schedulerや本番Agentのcallsiteは未特定。report_analysis（`src/bin/report_analysis.rs:25`）の通常の歴史解析と、最新情報のgate付き用途は区別する。AGP ObservationReaderとの独立性は前回調査を再利用し、今回AGPやLatchを操作しない。

## C. 取得元認証：識別・整合性・認証を区別

- **接続先/取得方法：実装済み**。SDK URL_DEVNET固定のgetAccountInfo。明示executeが必要。bounded経路はredirect/retry禁止と制限あり。HTTP endpoint固定はpeer認証ではない。 根拠：`src/bin/devnet_account.rs:110`, `src/bounded_http.rs:84`, `target/debug/build/rialo-cdk-13f613af066df994/out/url_constants.rs:8`。
- **JSON/取得元metadata：実装済み**。--jsonと--observation-metadataで共通reportとsource/取得開始完了/record時刻を出力。metadataはローカルの主張で署名された証跡ではない。 根拠：`src/bin/devnet_account.rs:176`, `src/readonly_report/observation.rs:27`。
- **本番RPC peer/producer認証：未実装**。調査したproducer/transport/wrapperに認証証跡の検証とdataへのbindingなし。固定URL/HTTP200/account owner/SHA256を取得元認証へ昇格しない。 根拠：`src/bounded_http.rs:91`, `examples/support/gated_report_analysis.rs:188`。
- **認証の外部契約：外部仕様待ち**。利用可能な認証済みtransportまたは第三者検証可能なreceipt、信頼anchorとowner、server/producer identity、時刻/ledger bindingの公式・運用仕様が資料中で確定していない。未確認は外部機能不存在の断定ではない。 根拠：`docs/cdk-readonly-audited-observation-save-2026-11-08.md:112`, `src/readonly_report/observation.rs:27`。
- **未認証/未登録の拒否：実装済み・合成範囲限定**。現wrapperはsynthetic-v1/v2のみ受入れ。本番データの認証経路はなく、UNVERIFIEDとproduction_use_allowed=falseを維持。 根拠：`examples/support/gated_report_analysis.rs:188`, `examples/support/audited_observation_save.rs:220`。

現接続先はローカル生成SDK定数でhttp://devnet.rialo.io:4100。JSON-RPC id/結果型/URL allowlistは入力・routing上の制限で、相手の身元認証ではない。account.ownerの公開keyもRPCサーバ/producer認証ではない。外部認証の仕様が今回資料で未確定であることを「公式機能が存在しない」と断定しない。source_authentication=UNVERIFIEDとproduction_use_allowed=falseを維持する。

## D. 安全条件10項目

提示された不正JSON/改ざんを分け、10項目として評価。PASSは現在のfixture入口・明示clock/policy下での既存テスト範囲に限定する。PARTIALを本番保証へ昇格しない。

|項目|判定|証拠で確認できる範囲|根拠|
|---|---|---|---|
|1. 未認証データ拒否|PARTIAL|合成policy以外は拒否。本番sourceを認証して受け入れる経路は未実装。|`examples/support/gated_report_analysis.rs:188`, `examples/support/audited_observation_save.rs:220`|
|2. stale/unknown拒否|PASS|指定now/max-age下で拒否。現在時刻の真正性/運用SLOは別途未検証。|`examples/support/observation_freshness.rs:50`, `examples/support/agent_observation_gate.rs:29`|
|3. 改ざん検出|PARTIAL|pinned fixture hash/監査checksum/片側rollbackは検出。再hashやaudit+data同時rollbackは未保証。|`examples/support/audited_observation_save.rs:171`, `tests/audited_observation_save.rs:149`, `tests/audited_observation_save.rs:449`|
|4. 不正JSON・欠損・型不一致|PASS|既存schema/required/type検証でconsumer前に拒否。|`src/offline_reports/mod.rs:196`, `examples/support/gated_report_analysis.rs:178`|
|5. 重複処理防止|PARTIAL|同storeのID/入力hash保持・並列lockは実装。store削除/別store/迂回のglobal保証やexactly-onceはない。|`examples/support/audited_observation_save.rs:257`, `tests/audited_observation_save.rs:160`|
|6. 保存途中の異常終了|PASS|隔離childの10停止点で正常旧/完全新dataを保持。実停電/hardware故障は未資格化。|`tests/audited_observation_save.rs:379`, `examples/support/safe_observation_save.rs:214`|
|7. 復旧時の誤成功防止|PASS|inspectは未完了/UNKNOWNを成功にせず、自動再実行を拒否。運用再開/保留解除は未実装。|`examples/support/audited_observation_save.rs:500`, `examples/support/audited_observation_save.rs:464`|
|8. 監査整合性|PARTIAL|atomic保存/順序/ID/checksum/data帰属を確認。外部認証/anchor・改ざん防止保証なし。|`examples/support/audited_observation_save.rs:171`, `examples/support/audited_observation_save.rs:69`|
|9. 保存期間・容量・削除|PARTIAL|128recordsで停止。自動期限切れ/削除なし。archive/rotation/正式retention未定義。|`examples/support/audited_observation_save.rs:18`, `examples/support/audited_observation_save.rs:289`|
|10. consumer誤引渡し防止|PASS|このfixture入口では全検証・耐久監査通過時だけ同一bytesを解析。実consumer契約/迂回防止はUNKNOWN。|`examples/support/audited_observation_save.rs:464`, `examples/support/gated_report_analysis.rs:166`|

補足：auditとdataは一つのtransactionではない。consumer_startedから終了監査未確定なら結果UNKNOWN、再解析禁止。inspectionは状態判別/停止までで、archive/保留解除/運用再開を実装していない。重複キーはstore内run IDと検証済み入力hash、保持はstore維持中・自動expiryなし、上限128件で停止。exactly-onceは保証しない。overdueは観測ageの超過で、producer process停止そのものを調べていない。

## E. オフライン検証

既存test_audited_observation_saveを変更せず利用。Linux seccompでsocket/connect/bind等を拒否して全build/test childへ継承し、Cargo --offline --lockedで実行。新規test/接続コード追加なし。

- 監査単体29成功、CLI10成功、既存225成功。
- 合計264成功/0失敗。10強制終了試験は単体数に含む。
- child driver1件は通常suiteではignoreだが停止試験から起動する補助入口。成功件数へ二重加算しない。
- 成功は合成fixture・隔離temp内の検証であり実DevNet/test-serviceの成功ではない。

## F. 不足機能と優先順位

### A：認証契約と検証adapter

認証済み接続または検証可能な取得receiptの仕様を確定し、hash/network/target/method/timeへ結合。証拠なし・自己申告だけは必ず拒否。

変更候補：`新規source verification module（名称未確定、今回は作成しない）`, `examples/support/gated_report_analysis.rs`, `src/bounded_http.rs（方式合意時のみ検討）`。今回は変更しない。

追加試験：自己申告source/hash一致だけでは認証不可、proofとdata/network/target/time不一致拒否、fixture modeでproduction=true禁止、期限切れ/未知anchor拒否。

依存：信頼anchor/ownerと利用可能な認証方式の仕様。現在のHTTP URLだけでは成立しない。

### A：実producer→保存→consumer契約

実行主体・入力保存先・実consumerの用途/ownerを確定。認証証跡付き同一snapshotだけを既存保存/解析へ渡す限定orchestratorを設計。

変更候補：`src/bin/devnet_account.rs`, `examples/cdk_audited_observation.rs`, `examples/support/audited_observation_save.rs`。今回は変更しない。

追加試験：producer非0/出力欠損で保存・consumer禁止、同一bytes/proof binding、解析/監査失敗は非0、raw/cached fallback禁止。

依存：実latest-data consumer未特定。report_analysisは実装済みだが歴史解析。実通信/本番接続は別承認。

### A：時計・鮮度と迂回防止

用途別max-age、trusted clock/skew、判断毎再評価、唯一のlatest-data入口を確定。任意の過去now/古いAdmissionで本番判定できないようにする。

変更候補：`examples/support/observation_freshness.rs`, `examples/cdk_audited_observation.rs`, `src/readonly_report/observation.rs`。今回は変更しない。

追加試験：clock rollback/skew、保存/監査時刻でageを更新しない、cache/raw bypass拒否、account/Tx/actionの誤保証禁止。

依存：consumer要件・時計信頼境界。7000msは合成試験値のみ。

### B：明示的な保留解除・復旧

UNKNOWNの手動確認・解析しない確定/保留継続などを耐久監査する手順。副作用不明で再実行しない。

変更候補：`examples/support/audited_observation_save.rs`, `tests/audited_observation_save.rs`。今回は変更しない。

追加試験：全kill点からの明示解決、誤ったsuccess/再解析なし、audit/data不整合時は停止。

依存：operator責任、consumer idempotency契約。exactly-onceを前提にしない。

### B：監査archive・容量・dedup保持

128recordsを超える運用の保持/削除/archivalと、archiveをまたぐdedupキー保持を定義。

変更候補：`examples/support/audited_observation_save.rs`, `scripts/test_audited_observation_save.py`。今回は変更しない。

追加試験：cap境界/rotation失敗、archive後の重複拒否、監査欠落/改ざん/rollback検出範囲。

依存：正式retention/容量・外部anchorと権限の方針。現状削除はしない。

### B：監査保護と長期health運用

脅威モデルに応じた外部audit anchor/閲覧更新権限、周期的health評価、実storage故障/並行writer運用を検証。

変更候補：`examples/support/audited_observation_save.rs`, `scripts/test_audited_observation_save.py`, `運用設計資料`。今回は変更しない。

追加試験：整合したaudit+data rollbackの脅威、clock/overdue監視、disk-full/power-loss相当/長時間、他writer排他。

依存：外部仕様/運用owner。 hostile rollbackを許容できない場合はBからAへ繰上げ。サービス/通知変更は今回禁止。

### C：scope拡張・利便性

需要が確認された場合だけstatus/history等の共通report、schema配布、診断表示を拡張。

変更候補：`examples/support/observation_freshness.rs`, `examples/support/gated_report_analysis.rs`, `関連tests/docs`。今回は変更しない。

追加試験：operation間の誤適用拒否、後方互換、上限/性能。

依存：実需要。旧DevNet原因調査を再開する根拠にはしない。


## G. 新規報告書

- `docs/cdk-readonly-real-source-connection-conditions-2026-11-08.md`
- `docs/cdk-readonly-real-source-connection-conditions-results-2026-11-08.json`

既存334ファイルの内容を開始時hashと比較して不変確認。Gitの既存未commit状態を保持し、差分は上記2文書だけ。試験一時dataは所有tempで作成/清掃し、既存本番dataやserviceを操作しない。

## H/I. 本番までの条件と最小次案・概算

最初に認証可能なsourceの仕様とconsumer owner/use-caseを文書で確定する。0.5〜1人日程度。次に既存wrapperの前段へproof interfaceと未確認拒否のmock-only adapter、data/network/target/method/time bindingの否定試験を追加する案は、契約確定後1〜2人日程度。

実認証adapterは仕様未確定のため工数確定不可。認証方式と信頼材料が揃った場合の初期案は2〜5人日で、仕様により再見積りする。外部仕様・合意待ち時間、実通信/本番環境・運用資格化は含まない。コード追加自体を目的にせず、契約が不明なら引き続き実装/本番接続を保留する。

認証済みtransport/receiptの可用性を推測で決めず、本番credentialを新設しない。実通信・本番consumer起動は次段階でも別途承認が必要。今回は新しいproduction接続機能なし。

## J. 本番接続判定

**許可できる段階ではない。** fixture policyを実観測へ差し替えるだけでは取得元認証にならない。本番source検証契約、時計、consumer入口、長期の保持/復旧が未確定。production_use_allowed=falseを維持。

今回の実RPC/HTTP、新Tx、秘密鍵/wallet/署名/送金、AGP/Telegram/Latch操作、本番Agent/consumer/service操作、設定変更、commit/push、Notion書込0。アカウント原因調査PAUSED_UNKNOWNも維持し、本調査を終了する。
