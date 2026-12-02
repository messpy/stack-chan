use crate::Error;
    use super::*;
    #[test] fn memory_thresholds() {
        assert_eq!(voice_memory_admission(None, true), Admission::Unmeasured);
        assert_eq!(voice_memory_admission(Some(Heap {internal_free:101135,internal_largest:24576}),true),Admission::Blocked{free_shortfall:13553,largest_shortfall:0});
        assert_eq!(voice_memory_admission(Some(Heap {internal_free:81920,internal_largest:24576}),false),Admission::Pass);
    }
    #[test] fn offline_debounce_and_reconnect() {
        let mut p=OfflinePolicy::default();
        for _ in 0..38 { assert!(!p.observe(Observation{enabled:true,..Default::default()})); }
        assert!(p.observe(Observation{enabled:true,..Default::default()}));
        p.entered_offline();
        assert!(!p.observe(Observation{enabled:true,..Default::default()}));
        assert!(!p.observe(Observation{enabled:true,wifi:true,..Default::default()}));
        for _ in 0..9 { assert!(!p.observe(Observation{enabled:true,..Default::default()})); }
        assert!(p.observe(Observation{enabled:true,..Default::default()}));
    }
    #[test] fn idle_and_timer() {
        let mut p=IdlePolicy::default();
        assert!(!p.advance(599999)); assert!(p.advance(1)); assert_eq!(p.stage(),IdleStage::Drowsy);
        assert!(p.advance(u32::MAX)); assert_eq!(p.stage(),IdleStage::Deep); assert!(p.activity());
        let mut t=Countdown::new(100,10).unwrap(); assert_eq!(t.remaining_ms(1000),9100);
        assert!(!t.tick(10099)); assert!(t.tick(10100)); assert!(!t.tick(10101)); t.stop();
        assert_eq!(t.state(),TimerState::Stopped);
    }
    #[test] fn jst_alarm_and_schedule() {
        assert_eq!(japanese_clock(0),Ok((9,0)));
        assert_eq!(next_daily_due(0,9,0),Ok(86400000));
        assert_eq!(next_daily_due(0,9,1),Ok(60000));
        assert_eq!(next_daily_due(0,24,0),Err(Error::InvalidInput));
        let s=AiSchedule::new(true,0,1439).unwrap(); let mut t=ScheduleTracker::default();
        assert_eq!(t.tick(Some(1438),s,false),None);
        assert_eq!(t.tick(Some(1439),s,false),Some(false));
        assert_eq!(t.tick(Some(1440),s,false),Some(true));
        assert_eq!(t.tick(Some(2880),s,false),None);
        assert_eq!(t.tick(None,s,false),None);
        assert_eq!(t.tick(Some(4320),s,false),None);
    }
