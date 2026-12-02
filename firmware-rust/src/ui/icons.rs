//! Pixel geometry from existing foundation/controls.ts drawIcon.
#[derive(Clone,Copy)]
pub enum Icon{Apps,Menu,Back,Wifi,Clock}
fn r(x:i32,y:i32,l:i32,t:i32,w:i32,h:i32)->bool{x>=l&&x<l+w&&y>=t&&y<t+h}
/// Coordinates relative to icon center. Some(false) is original background cutout.
pub fn pixel(icon:Icon,x:i32,y:i32)->Option<bool>{
    let on=match icon{
        Icon::Apps=>[-8,2].iter().any(|&a|[-8,2].iter().any(|&b|r(x,y,a,b,7,7))),
        Icon::Menu=>[-7,-1,5].iter().any(|&b|r(x,y,-9,b,18,3)),
        Icon::Back=>r(x,y,-8,-1,17,3)||[(-8,-1),(-5,-4),(-2,-7),(-5,2),(-2,5)].iter().any(|&(a,b)|r(x,y,a,b,3,3)),
        Icon::Wifi=>r(x,y,-2,6,4,4)||r(x,y,-6,1,12,3)||r(x,y,-10,-4,20,3),
        Icon::Clock=>{
            if r(x,y,-1,-5,3,7)||r(x,y,0,0,6,3){return Some(true);}
            if r(x,y,-6,-6,12,12){return Some(false);}
            r(x,y,-9,-7,18,14)||r(x,y,-7,-9,14,18)
        }
    };
    if on{Some(true)}else{None}
}
#[cfg(test)]mod tests{use super::*;#[test]fn exact_geometry(){
    assert_eq!(pixel(Icon::Apps,-8,-8),Some(true));assert_eq!(pixel(Icon::Apps,-1,-8),None);
    assert_eq!(pixel(Icon::Menu,-9,-7),Some(true));assert_eq!(pixel(Icon::Menu,9,-7),None);
    assert_eq!(pixel(Icon::Clock,4,-4),Some(false));
}}
