    use super::*;
    #[test] fn routing(){
        assert_eq!(offline_text("今 何時？"),Some(LocalAction::Time));
        assert_eq!(offline_text("アラームを止めないで"),None);
    }
    #[test] fn confirmation(){
        let mut c=Controller::default();
        assert_eq!(c.execute(Command::ShutdownConfirm,0,50),Decision::Ignored);
        assert_eq!(c.execute(Command::ShutdownRequest,100,50),Decision::ConfirmShutdown);
        assert_eq!(c.execute(Command::ShutdownConfirm,10101,50),Decision::Ignored);
        c.execute(Command::ShutdownRequest,20000,50);
        assert_eq!(c.execute(Command::Cancel,20001,50),Decision::Cancelled);
        assert_eq!(c.execute(Command::ShutdownConfirm,20002,50),Decision::Ignored);
        c.execute(Command::ShutdownRequest,21000,50);
        assert_eq!(c.execute(Command::ShutdownConfirm,21001,50),Decision::PowerOff);
        assert_eq!(c.execute(Command::VolumeDelta(32767),30000,90),Decision::Volume(100));
    }
