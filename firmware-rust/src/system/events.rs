//! Small bounded, credential-free event ring. No allocation, no payload text.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Kind{Command,Appearance,Ap,Job,Settings}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Outcome{Accepted,Completed,Failed,Cancelled}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Event{pub seq:u32,pub at_ms:u64,pub kind:Kind,pub outcome:Outcome,pub job_id:Option<u32>}
pub const CAPACITY:usize=16;
pub struct Ring{next:u32,slots:[Option<Event>;CAPACITY],cursor:usize}
impl Ring{
    pub const fn new()->Self{Self{next:1,slots:[None;CAPACITY],cursor:0}}
    pub fn push(&mut self,at_ms:u64,kind:Kind,outcome:Outcome,job_id:Option<u32>){
        let Some(next)=self.next.checked_add(1)else{return;};
        self.slots[self.cursor]=Some(Event{seq:self.next,at_ms,kind,outcome,job_id});
        self.next=next;self.cursor=(self.cursor+1)%CAPACITY;
    }
    pub fn after(&self,seq:u32)->[Option<Event>;CAPACITY]{
        let mut out=[None;CAPACITY];let mut n=0;
        for i in 0..CAPACITY{if let Some(e)=self.slots[(self.cursor+i)%CAPACITY]{if e.seq>seq{out[n]=Some(e);n+=1;}}}
        out
    }
}
#[cfg(test)]mod tests{use super::*;
#[test]fn bounded_ordered_ring(){
    let mut r=Ring::new();
    for t in 0..20{r.push(t,Kind::Command,Outcome::Accepted,None);}
    let a=r.after(0);assert_eq!(a[0].unwrap().seq,5);assert_eq!(a[15].unwrap().seq,20);
    let a=r.after(18);assert_eq!(a[0].unwrap().seq,19);assert_eq!(a[1].unwrap().seq,20);assert!(a[2].is_none());
}}
