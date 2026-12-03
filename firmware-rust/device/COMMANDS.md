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

2026-12-03: USB 時刻同期、単発アラーム登録、実機鳴動をユーザーが確認。フリーズ後のリセットで復旧したとの報告あり。原因は未確定。USB タイムアウト後は登録一覧を確認し、無条件に再送しない。上記の全コマンドの実機検証が済んだわけではない。CLI 登録と設定変更は、下記の明示的な保存までは RAM に保持される。

## SD カードの MP3・WAV を探す

```bash
sc sd-audio-list
sc sd-audio-list --directory /sd/music
```

サブディレクトリも調べ、各ファイルのパスとバイト数を返す。
接続済みの FAT32 カードを USB 経由で読み取る。日本語の長い名前にも
対応する。MP3 は一覧に表示されるが、アラーム・タイマー再生は対応する
WAV のみ。現在の音声設定は、従来どおり `sc sound-list` で確認する。

## USB でファイルを SD カードへ送る

```bash
sc sd-upload --file ~/work/photo.jpg
sc sd-upload --file ~/work/memo.txt --name 今日のメモ.txt
sc sd-upload --file ~/work/movie.mp4 --directory /sd/AUDIO
sc sd-upload --file ~/work/スーパーニシテ.mp3 --directory /sd/stackchan --name Supernisite.wav
```

既定では SD のルート `/sd` に入力名で保存する。`--directory` には
既存のフォルダーを指定する。`--name` は転送開始時に適用される。
名前の先頭が非 ASCII 文字の場合、本体が `file-` を付ける。
MP3 の保存名を `.wav` に指定すると、PC 側の ffmpeg がアラーム用
24 kHz・モノラル・16-bit PCM WAV に変換する。画像・テキスト・動画は
そのまま保存する。

同名ファイルがある場合は停止する。サイズと CRC32 を照合してから
最終名で公開する。USB が切れた場合は、一時ファイルが残ることがある。
完了応答だけを取り逃した場合は再送する前に SD を確認する。

## SD 上の音声を改名する

```bash
sc sd-rename --file /sd/stackchan/alarm-5a2349f93b69b06a-audio.wav --name Supernisite.wav
```

同じフォルダーと拡張子のまま、既存の FAT 長い名前を更新する。
新しい名前には英数字、空白、ピリオド、ハイフン、アンダースコアが使える。
既存名と重複する場合、既存の長い名前の領域に収まらない場合や
複数セクターにまたがる場合は拒否する。短い別名と音声データは保持する。
予約や保存済み設定が旧名を参照している間は、改名を拒否する。
参照を外して保存してから改名し、使う予約には新しいパスを設定する。

## SD 音声と設定保存

FAT32 のカードを起動前に挿入する。音声は 24 kHz・モノラル・16-bit
PCM の標準 44 バイトヘッダー付き WAV を使用する。ファイルは小分けに
読み出すため、HTTP の 1 秒アップロード上限は適用されない。パスは
`/sd/` から始まる 96 UTF-8 バイト以内。日本語の長いファイル名は
SD 上の表記と一致させる。

```bash
ffmpeg -i input.mp3 -map_metadata -1 -ac 1 -ar 24000 -c:a pcm_s16le \
  -fflags +bitexact alarm.wav

sc sound-set --alarm /sd/music/alarm.wav
sc sound-set --timer /sd/music/timer.wav
sc alarm-add --at 07:30 --daily --file /sd/music/朝.wav
sc sound-list
sc alarm-stop

# アラームの標準音を内蔵音へ戻す。個別指定は保持される。
sc sound-set --alarm builtin
```

個別指定、種別ごとの標準音、内蔵音の順に試す。SD がない場合、パスが
見つからない場合、対応外の形式や読み取りエラーの場合も内蔵音まで
フォールバックする。SD 音声の再生中は顔の下に「停止」が表示される。
タップまたは `sc alarm-stop` で今回の鳴動を停止できる。日次予約は残る。

設定はまず RAM に反映される。`scsettings` が事前に用意されている端末では、
USB から明示的に保存できる。タイマー、鳴動、録音などの処理が終わって
から保存する。USB の応答は保存要求の受理を示し、フラッシュへの書き込みと
読み戻し検証に成功すると本体が再起動する。再接続後、一覧から確認する。

```bash
sc settings-status
sc settings-save
# 再起動後
sc settings-status
sc sound-list
sc alarm-list
```

`available: false` の端末では保存を利用できない。既存の app-only
書き込み手順はパーティション表を変更しない。保存には別途
`scsettings` が登録されている実機が必要。既存の設定パーティションは
`0xff9000` を含む対応位置で読み込む。新規のアドレスは自動割り当てしない。
同じ実機の検証済み履歴と読み取った末尾領域が一致する場合は、
`--provision-settings` で以前の割り当てを復元できる。経過時間で動くタイマー予約は、
従来どおり再起動後には復元されない。

## CoreS3 ビルドのみ

`usb_token` を含む既存の非公開設定ファイルを指定する。Wi-Fi なしで
動作確認する場合は `mode` を `off` とし、`ssid` と `password` を空にする。
USB CLI の `--ap-config` にも同じファイルを指定する。

```bash
source "$HOME/export-esp.sh"
CONFIG="$HOME/.config/stackchan/rust-local-ap.json"
bash firmware-rust/device/build-cores3.sh --wifi-config "$CONFIG"
sc() { python3 firmware-rust/device/rust-mcp-bridge.py "$@" --usb "$PORT" --ap-config "$CONFIG"; }
```

## CoreS3 の共有配線

公式 StackChan の CoreS3 実装は SD 操作の前に LCD の SPI 設定を解除し、
GPIO35 を SPI MISO 入力にして、SD 操作後に LCD DC 出力へ戻す。
CoreS3 の公開ピン表でも両者は GPIO35 を共有する。

Rust 版では BSP `fd5c590d`、m5drivers-rs `3834eb4e`、esp-hal
`1.1.2` を使用する。LCD ウィンドウの DMA 完了後に両方の CS を上げ、
SD に切り替える。SD セクター操作後は SD を非選択にしてアイドルクロックを
送り、GPIO35 と 40 MHz の LCD 設定を復元する。

参照先は [公式 StackChan の SD ハンドオフ](https://github.com/stack-chan/stack-chan/blob/develop/firmware/host/platforms/m5stackchan_cores3/sd-card.c) と
[M5Stack CoreS3 ピン表](https://docs.m5stack.com/en/core/CoreS3)。

## PR #131: 安全な通常更新と設定永続化の制約

通常更新では設定パーティションを新規作成しない。専用作業ツリーで実行する。スクリプトが PR の先端を取得し、専用ディレクトリに展開してビルドする。

```bash
bash firmware-rust/device/update-cores3.sh --write --yes --pr131 --local-ap
```

既存の検証済み全フラッシュバックアップから端末IDを自動取得する。異なる端末IDが複数ある場合は停止する。通常更新では上書き対象セクターを独立に読み取り SHA256 照合し、書き込み後は対象外領域も比較する。

以前の割り当てを復元する場合は、同じコマンドに `--provision-settings` を追加する。
同一チップの履歴、元のパーティション表、末尾 64 KiB が一致しなければ
書き込み前に停止する。設定領域がなく、割り当てを復元しない通常更新では
設定を RAM に保持する。

部分復旧は flash-cores3.py の restore モードと対象バックアップディレクトリを使用する。新形式の app-backup.json、独立読み取り2ファイル、端末ID、パーティションハッシュが必要。復旧前に全フラッシュを保存する。実機での復旧動作は未検証。
