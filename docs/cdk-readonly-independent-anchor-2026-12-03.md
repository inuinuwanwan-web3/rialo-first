# Rialo CDK 独立Anchor検証（2026-12-03 JST）

iPhone上のiSHに登録済みの試験鍵で署名し、WSLで署名と合成Registry/Checkpointを検証した。実機試験は終了コード `0`。本番利用の判定は `production_use_allowed=false`。

## 前回の記録と更新

- GitHub上の前回記録は `docs/cdk-readonly-2026-11-08` の `0f6ecfcfa23508bfe82a9039a8d07bc0c869006b`。独立Anchor方式の比較・選定と当時の検証範囲は[方式選定記録](cdk-readonly-independent-anchor-selection-2026-11-08.md)に記載されている。
- ローカルの同記録には、2026-11-25のiPhone署名往復成功（ユーザー報告）、iSHの独立保存、登録・復旧設計が追記されていた。今回の試験では `sign-report` の応答を受信し、署名済みの現行照合値を使って同じ試験内で正常系とロールバックを確認した。
- USB経由で更新版 `scripts/ish_anchor_store.py` をiPhoneへ導入した。旧版・更新版・一時ファイルの各SHA-256照合、`sign-report --help`、`UPDATE SUCCESS` は端末側で確認済み。更新版の期待SHA-256は `5d7d6ac26a35441790b488d41312d71fb4fb197a570366133496f0f561014be6`。WSLからUSBへのコピー前後も同値だった。
- `sign-report`、iSH保存処理、Registry/Checkpoint、署名付き照合値の関連オフラインテスト30件と合成リハーサルが成功した。

## 転記エラーと改善

初回は画像からの転記でchecksumの59・60文字目（1始まり）が `65` から `56` に入れ替わった。nonceと有効期限は発行値と一致し、発行時のchecksumも再計算値と一致した。iSHは `fixture state: STOP (challenge_checksum_mismatch)` を返し、鍵を使う処理の前に停止した。

コマンドと応答の転送を、PCとiPhoneで開いた同じ会話からのテキストコピー＆ペーストに変更した。チャレンジを再発行する場合は個別承認とし、今回の再試行では承認後に1回だけ発行した。

## 実機試験の結果

| 検証項目 | 結果 |
| --- | --- |
| Payload SHA-256 | 発行済みチャレンジと期待する照合値から算出した値に一致 |
| Signature DER SHA-256 | 受信したDER署名を再計算した値に一致 |
| 実機署名 | 登録済み試験用P-256公開鍵によるECDSA検証に成功 |
| 有効期限 | 600秒の試験用チャレンジの期限内に受理 |
| 現行の合成Registry/Checkpoint | `Current Registry/Checkpoint: PASS` |
| 同時に旧版へ戻した合成Registry/Checkpoint | `Simultaneous rollback rejected: PASS` |
| 終了コード | `0` |

## 未検証項目

- 本番Registry/Checkpointと実リビジョンを使う統合、運用時の強制適用、本番環境でのロールバック防御。
- iSHの独立状態も同時に旧版へ戻る場合、端末紛失・機種変更からの復旧、鍵の失効と切替。
- B2・DevNetを使う接続試験と本番取引。送金は実施していない。

記録作成時に実機署名やチャレンジ発行は再実行していない。
