#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum LocalAction {Hello,Time,Status,Stop}
pub fn offline_text(text:&str)->Option<LocalAction>{
    if text.encode_utf16().count()>120{return None}
    let mut buf=[0u8;480];let mut n=0;
    for c in text.chars(){if c.is_whitespace()||"、。！？!?".contains(c){continue}
        let len=c.len_utf8();c.encode_utf8(&mut buf[n..n+len]);n+=len;}
    match core::str::from_utf8(&buf[..n]).ok()?{
        "こんにちは"|"おはよう"|"こんばんは"|"スタックちゃん"=>Some(LocalAction::Hello),
        "今何時"|"何時"|"時間を教えて"=>Some(LocalAction::Time),
        "何ができる"|"できること"|"状態を教えて"=>Some(LocalAction::Status),
        "アラーム停止"|"アラームを止めて"|"タイマー停止"|"タイマーを止めて"=>Some(LocalAction::Stop),
        _=>None
    }
}
