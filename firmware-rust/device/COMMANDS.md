# StackChan Rust 操作コマンド

## USB 接続（kmac）

他のシリアルモニターを閉じ、`ls -l /dev/serial/by-id/` で対象を確認する。以下は Bash 用。リポジトリのルートで実行する。

```bash
PORT=/dev/serial/by-id/usb-Espressif_USB_JTAG_serial_debug_unit_44:1B:F6:DF:5A:D0-if00
sc() { python3 firmware-rust/device/rust-mcp-bridge.py "$@" --usb "$PORT"; }
sc check
sc sync
sc alarm-add --at 07:30 --daily
sc alarm-list
# sc alarm-delete --id 1
# sc alarm-stop
# sc timer --seconds 180
```

2026-12-03: USB 時刻同期、単発アラーム登録、実機鳴動をユーザーが確認。フリーズ後のリセットで復旧したとの報告あり。原因は未確定。USB タイムアウト後は登録一覧を確認し、無条件に再送しない。上記の全コマンドの実機検証が済んだわけではない。CLI 登録は RAM のみで永続化を保証しない。

## SD 音声指定（未実装・設計要件）

以下は予定インターフェースであり、現時点では実行不可。

```bash
stackchan sound-set --alarm /sd/music/alarm.wav
stackchan sound-set --timer /sd/music/timer.wav
stackchan alarm-add --at 07:30 --daily --file /sd/music/morning.wav
stackchan sound-list
stackchan sound-set --alarm builtin
```

- 個別指定 → 種別ごとの標準ファイル → 内蔵音の順でフォールバック。
- 標準設定と個別指定を永続化し、既存設定の読み込み互換性を維持する。
- SD 未装着、抜去、破損、未対応 WAV、再生失敗時も内蔵音で鳴動する。
- Wi-Fi 不要。タッチ停止を維持。長時間 PCM WAV を連続 DMA で再生し、顔描画を継続する。
- LCD と SD の SPI2 および GPIO35 (LCD DC / SD MISO) の排他制御が必要。現状は起動時 SD probe のみ。ランタイムマウント、連続 DMA、設定スキーマ、API/CLI、実機テストが未完了。
- 完了条件: 標準アラーム・タイマー、個別上書き、再起動保持、SD なし・破損時の内蔵音、停止操作、顔描画継続を実機確認する。
