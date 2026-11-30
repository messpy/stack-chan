use crate::Error;
use super::{Pose, mouth_rect};
use super::eye::eye_pixel;

pub const WIDTH: u16 = 320;
pub const HEIGHT: u16 = 240;
pub const MAX_BAND_BYTES: usize = 90 * 8 * 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile { pub x: u16, pub y: u16, pub w: u16, pub h: u16 }
// Includes the original 24x24 eye clipping region plus +/-6 px breathing.
pub const TILES: [Tile; 3] = [
    Tile { x: 78, y: 75, w: 24, h: 36 },
    Tile { x: 218, y: 78, w: 24, h: 36 },
    Tile { x: 115, y: 113, w: 90, h: 70 },
];

pub fn white_pixel(pose:Pose,x:u16,y:u16)->bool {
    if x>=WIDTH||y>=HEIGHT{return false}
    let breath=i32::from(pose.breath_y.clamp(-6,6));
    if eye_pixel(i32::from(x),i32::from(y),90,93+breath,pose.left,pose.emotion,true)||
       eye_pixel(i32::from(x),i32::from(y),230,96+breath,pose.right,pose.emotion,false){return true}
    let m=mouth_rect(pose);
    x>=m.x && x<m.x+m.w && y>=m.y && y<m.y+m.h
}
/// Render at most eight scanlines of a dirty tile. RGB565 black/white are
/// endian-independent, so this needs no display-specific byte swap.
pub fn render_band(pose:Pose,tile:Tile,row:u16,rows:u16,out:&mut [u8])->Result<usize,Error>{
    if !TILES.contains(&tile)||rows==0||rows>8||row>=tile.h||rows>tile.h-row{return Err(Error::InvalidInput)}
    let len=usize::from(tile.w)*usize::from(rows)*2;
    if out.len()<len{return Err(Error::InvalidInput)}
    let mut i=0;
    for y in tile.y+row..tile.y+row+rows {for x in tile.x..tile.x+tile.w {
        let v=if white_pixel(pose,x,y){255}else{0};
        out[i]=v;out[i+1]=v;i+=2;
    }}
    Ok(len)
}
