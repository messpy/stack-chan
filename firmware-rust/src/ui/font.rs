//! Build-time rasterized existing k8x12 glyphs, no runtime font parser.
struct Glyph{ch:char,advance:u16,left:i32,top:i32,width:usize,height:usize,rows:[u32;32]}
include!(concat!(env!("OUT_DIR"),"/ui_font.rs"));
fn find(ch:char,size:u16)->Option<&'static Glyph>{
    let list=if size==24{LARGE}else{SMALL};
    if size==24{list.iter().find(|g|g.ch==ch)}else{list.binary_search_by_key(&ch,|g|g.ch).ok().map(|i|&list[i])}
}
pub fn width(text:&str,size:u16)->u16{
    text.chars().map(|ch|find(ch,size).or_else(||find('?',size)).map_or(size,|g|g.advance)).fold(0,u16::saturating_add)
}
pub fn pixel(text:&str,x:u16,y:u16,left:u16,top:u16,size:u16)->bool{
    if y<top||y>=top.saturating_add(size+3){return false;}
    let mut cursor=i32::from(left);
    for ch in text.chars(){
        if let Some(g)=find(ch,size).or_else(||find('?',size)){
            let dx=i32::from(x)-cursor-g.left;
            let dy=i32::from(y)-i32::from(top)-g.top;
            if dx>=0&&dy>=0&&(dx as usize)<g.width&&(dy as usize)<g.height&&g.rows[dy as usize]&(1u32<<dx)!=0{return true;}
            cursor+=i32::from(g.advance);
        }else{cursor+=i32::from(size);}
        if cursor>i32::from(x)+4{return false;}
    }
    false
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn ui_source_glyph_coverage(){
        for source in [include_str!("mod.rs"),include_str!("menu.rs"),include_str!("drawer.rs"),include_str!("local_apps.rs")]{
            for ch in source.chars().filter(|c| !c.is_ascii()){
                assert!(find(ch,12).is_some(),"missing UI glyph {ch}");
            }
        }
    }
    #[test]fn japanese_and_clock(){
        for ch in "Wi-Fi設定ミニアプリタイマー開始・停止QRコード".chars(){assert!(find(ch,12).is_some(),"{ch}");}
        assert!(width("12:34",24)>0);
        assert!((0..20).any(|x|(0..16).any(|y|pixel("設",x,y,0,0,12))));
    }
}
