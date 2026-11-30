    use super::*;
    #[test] fn official_neutral_geometry(){
        let p=Pose::default();
        assert!(white_pixel(p,90,93));assert!(white_pixel(p,230,96));
        assert!(!white_pixel(p,98,93));assert!(!white_pixel(p,90,84));
        assert_eq!(mouth_rect(p),Tile{x:115,y:144,w:90,h:8});
        assert!(white_pixel(p,204,151));assert!(!white_pixel(p,205,151));
        let p=Pose{mouth_open:100,..p};
        assert_eq!(mouth_rect(p),Tile{x:135,y:119,w:50,h:58});
    }
    #[test] fn eyelid_and_breath(){
        let p=Pose{left:Eye{open:0,..Eye::default()},breath_y:6,..Pose::default()};
        assert!(!white_pixel(p,90,99));assert!(white_pixel(p,230,102));
        assert_eq!(mouth_rect(p).y,150);
        let p=Pose{emotion:Emotion::Happy,..Pose::default()};
        assert!(white_pixel(p,90,90));assert!(!white_pixel(p,90,99));
    }
    #[test] fn tiles_contain_every_pixel(){
        for breath in [-6,0,6]{for mouth in [0,50,100]{for open in [0,6,12]{
            let eye=Eye{open,gaze_x:12,gaze_y:-12};
            let p=Pose{left:eye,right:eye,breath_y:breath,mouth_open:mouth,..Pose::default()};
            for y in 0..HEIGHT{for x in 0..WIDTH{if white_pixel(p,x,y){
                assert!(TILES.iter().any(|t|x>=t.x&&x<t.x+t.w&&y>=t.y&&y<t.y+t.h));
            }}}
        }}}
    }
    #[test] fn band_bounds_and_motion(){
        let mut buf=[0;MAX_BAND_BYTES];
        assert_eq!(render_band(Pose::default(),TILES[2],0,8,&mut buf),Ok(MAX_BAND_BYTES));
        assert!(render_band(Pose::default(),TILES[2],69,2,&mut buf).is_err());
        let mut m=Motion::new(1);
        for t in (0..60000).step_by(33){let p=m.at(t);assert!((2..=12).contains(&p.left.open));assert!((-6..=6).contains(&p.breath_y));}
    }
