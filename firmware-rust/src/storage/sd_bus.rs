//! CoreS3 shared LCD/SD bus ownership policy.
pub const MOSI: u8 = 37;
pub const SCK: u8 = 36;
pub const MISO: u8 = 35;
pub const SD_CS: u8 = 4;
pub const LCD_CS: u8 = 3;
pub const LCD_DC: u8 = 35;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner { Idle, Display, Sd, Fault }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusError { Busy, Hardware }
/// Adapter must complete DMA, deassert both CS lines before changing
/// GPIO35 direction, and configure SPI speed for the selected device.
pub trait Hardware {
    fn idle(&mut self) -> Result<(), BusError>;
    fn display_mode(&mut self) -> Result<(), BusError>;
    fn sd_mode(&mut self) -> Result<(), BusError>;
}
pub struct SharedBus<H> { hardware: H, owner: Owner }
impl<H: Hardware> SharedBus<H> {
    pub fn new(mut hardware: H) -> Result<Self, BusError> {
        hardware.idle()?;
        Ok(Self {hardware, owner: Owner::Idle})
    }
    pub fn owner(&self) -> Owner { self.owner }
    pub fn with_device<T>(&mut self, owner: Owner, f: impl FnOnce(&mut H)->Result<T,BusError>) -> Result<T,BusError> {
        if self.owner != Owner::Idle || !matches!(owner,Owner::Display|Owner::Sd) {
            return Err(BusError::Busy);
        }
        let setup = match owner {
            Owner::Display => self.hardware.display_mode(),
            Owner::Sd => self.hardware.sd_mode(),
            _ => unreachable!(),
        };
        if setup.is_err() {
            let _ = self.hardware.idle();
            self.owner = Owner::Fault;
            return Err(BusError::Hardware);
        }
        self.owner = owner;
        let result = f(&mut self.hardware);
        if self.hardware.idle().is_err() {
            self.owner = Owner::Fault;
            return Err(BusError::Hardware);
        }
        self.owner = Owner::Idle;
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Mock { mode: Owner, fail_idle: bool }
    impl Hardware for Mock {
        fn idle(&mut self)->Result<(),BusError>{
            if self.fail_idle{return Err(BusError::Hardware)}
            self.mode=Owner::Idle;Ok(())
        }
        fn display_mode(&mut self)->Result<(),BusError>{assert_eq!(self.mode,Owner::Idle);self.mode=Owner::Display;Ok(())}
        fn sd_mode(&mut self)->Result<(),BusError>{assert_eq!(self.mode,Owner::Idle);self.mode=Owner::Sd;Ok(())}
    }
    #[test] fn switches_and_releases_on_error(){
        let mut b=SharedBus::new(Mock{mode:Owner::Idle,fail_idle:false}).unwrap();
        assert_eq!(b.with_device(Owner::Sd,|h|{assert_eq!(h.mode,Owner::Sd);Err::<(),_>(BusError::Hardware)}),Err(BusError::Hardware));
        assert_eq!(b.owner(),Owner::Idle);
        b.with_device(Owner::Display,|h|{assert_eq!(h.mode,Owner::Display);Ok(())}).unwrap();
    }
    #[test] fn failed_cleanup_latches(){
        let mut b=SharedBus::new(Mock{mode:Owner::Idle,fail_idle:false}).unwrap();
        assert!(b.with_device(Owner::Sd,|h|{h.fail_idle=true;Ok(())}).is_err());
        assert_eq!(b.owner(),Owner::Fault);
        assert_eq!(b.with_device(Owner::Display,|_|Ok(())),Err(BusError::Busy));
    }
}
