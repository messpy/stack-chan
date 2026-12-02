use std::{env,fs,path::PathBuf,fmt::Write};
fn main(){
    let root=PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let overlay=root.join("assets/k8x12.ttf");
    let path=if overlay.exists(){overlay}else{root.join("../firmware/host/modules/ui/assets/fonts/k8x12.ttf")};
    println!("cargo:rerun-if-changed={}",path.display());
    println!("cargo:rerun-if-changed=build.rs");
    let font=fontdue::Font::from_bytes(fs::read(path).expect("existing k8x12 font"),fontdue::FontSettings::default()).expect("parse k8x12");
    let mut output=String::new();
    let mut chars:Vec<char>=(32u8..=126).map(char::from).collect();
    chars.extend("設定ミニアプリタイマー開始停止切替中利用不可コードのみ・接続未顔シンプルいぬ画像ジト目表情通常うれしい怒り悲しい暑い眠い吹き出し手カメラ見回すサーボ音を再生録音と再生配色白黒戻るアラーム秒分時間を選んで残終了解除済み予約一覧なし前へ次へこの登録毎日回繰返時刻同期保存音量言語オフライン表示ゾン指離確認ま赤外線リモコン操作守履歴話人択スケジュールぶ試送信受待家電失敗上左右下央可能ありホボタン処理ちはから声会時計本体（日本）年目項日月変更する日時保電源必要くださきません".chars());
    // Keep the existing glyph subset in sync with the native UI source.
    for source in [include_str!("src/ui/mod.rs"),include_str!("src/ui/menu.rs"),include_str!("src/ui/drawer.rs"),include_str!("src/ui/local_apps.rs")]{
        chars.extend(source.chars().filter(|c|!c.is_ascii()));
    }
    for path in ["src/ui/mod.rs","src/ui/menu.rs","src/ui/drawer.rs","src/ui/local_apps.rs"]{println!("cargo:rerun-if-changed={path}");}
    // File names are runtime strings. Include the supported kana glyphs.
    chars.extend((0x3041..=0x30ff).filter_map(char::from_u32).filter(|&c|font.has_glyph(c)));
    chars.sort_unstable();chars.dedup();
    for (name,size,list) in [("SMALL",12.0,chars),("LARGE",24.0,"0123456789:-".chars().collect())]{
        writeln!(output,"static {name}: &[Glyph] = &[").unwrap();
        for ch in list{
            assert!(font.has_glyph(ch),"missing k8x12 glyph U+{:04X}",ch as u32);
            let (m,bitmap)=font.rasterize(ch,size);
            assert!(m.width<=32&&m.height<=32);
            let mut rows=[0u32;32];
            for y in 0..m.height{for x in 0..m.width{if bitmap[y*m.width+x]>=128{rows[y]|=1<<x;}}}
            writeln!(output,"Glyph{{ch:{ch:?},advance:{},left:{},top:{},width:{},height:{},rows:{rows:?}}},",m.advance_width.round().max(1.0) as u16,m.xmin,size as i32-m.ymin-m.height as i32,m.width,m.height).unwrap();
        }
        writeln!(output,"];").unwrap();
    }
    fs::write(PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("ui_font.rs"),output).unwrap();
}
