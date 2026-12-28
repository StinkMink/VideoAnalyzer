//! Experimental 10% charge reader, calibrated on 62x79 scoreboard crops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Charge { Percent(u8), Ready }
#[derive(Clone, Debug, Default)]
pub struct State { pub stable:Option<Charge>, candidate:Option<Charge>, streak:u32, pub reason:String, history:Vec<u8>, ready_hits:u32 }
pub fn read(rgb:&[u8],w:usize,h:usize,r:[f32;4])->Option<Charge>{
 if w==0||h==0||rgb.len()!=w.checked_mul(h)?.checked_mul(3)?||!r.iter().all(|v|v.is_finite())||r[0]<0.||r[1]<0.||r[2]<=0.||r[3]<=0.||r[0]+r[2]>1.00001||r[1]+r[3]>1.00001{return None}
 let (mut orange,mut cyan,mut teal,mut white)=(0usize,0usize,0usize,0usize);
 for y in 0..79 {for x in 0..62 {
 let sx=((r[0] as f64+r[2] as f64*(x as f64+0.5)/62.)*w as f64) as usize;
 let sy=((r[1] as f64+r[3] as f64*(y as f64+0.5)/79.)*h as f64) as usize;
 let i=(sy.min(h-1)*w+sx.min(w-1))*3;let (a,b,c)=(rgb[i] as i32,rgb[i+1] as i32,rgb[i+2] as i32);
 let radius=((x as f64-28.).powi(2)+(y as f64-41.).powi(2)).sqrt();
 if b>45&&b<150&&c>65&&c<190&&a<55&&c>b{teal+=1;}
 if a>220&&b>220&&c>220&&radius<19.{white+=1;}
 if c>170&&b>140&&a<100{cyan+=1;}
 if (19.0..=28.0).contains(&radius)&&a>180&&b>55&&b<185&&c<100&&(a as f64)>b as f64*1.25{orange+=1;}
 }}
 if white>600&&cyan>300&&orange<80{return Some(Charge::Ready)}
 if teal<900||white<35||white>350||orange>730{return None}
 let pct=(orange as f64*100./710.).round().clamp(0.,99.) as u8;
 Some(Charge::Percent(pct))
}
impl State {
 pub fn observe(&mut self,value:Option<Charge>,required:u32){
  // Each region owns its own state. A valid ready marker takes precedence.
  if value==Some(Charge::Ready){self.stable=value;self.candidate=None;self.streak=0;self.reason="Ready indicator".into();return}
  if value.is_none(){self.candidate=None;self.streak=0;self.reason="Unreadable".into();return}
  if self.candidate==value{self.streak=self.streak.saturating_add(1)}else{self.candidate=value.clone();self.streak=1}
  if self.streak>=required.max(1){self.stable=value;self.reason="Confirmed".into()}else{self.reason="Confirming".into()}
 }
}
#[cfg(test)] mod tests{use super::*;
 #[test] fn invalid(){assert_eq!(read(&[],0,0,[0.,0.,1.,1.]),None);}
 #[test] fn debounce(){let mut s=State::default();s.observe(Some(Charge::Ready),2);assert!(s.stable.is_none());s.observe(Some(Charge::Ready),2);assert_eq!(s.stable,Some(Charge::Ready));s.observe(None,2);assert!(s.stable.is_none());}
}impl State {
 pub fn observe(&mut self,value:Option<Charge>,required:u32){
  let n=required.max(1);
  match value {
   Some(Charge::Ready)=>{
    self.ready_hits=self.ready_hits.saturating_add(1);
    self.history.clear(); self.candidate=None; self.streak=0;
    if self.ready_hits>=2 {self.stable=Some(Charge::Ready);self.reason="Ready indicator".into();}
    else {self.reason="Confirming ready".into();}
   }
   Some(Charge::Percent(p))=>{
    self.ready_hits=0;
    if self.stable==Some(Charge::Ready){self.history.clear();}
    self.history.push(p);
    let limit=n.min(15) as usize;
    if self.history.len()>limit{self.history.remove(0);}
    if self.history.len()>=limit{
     let mut sorted=self.history.clone();sorted.sort_unstable();
     self.stable=Some(Charge::Percent(sorted[sorted.len()/2]));
     self.reason="Smoothed".into();
    }else{self.reason="Confirming".into();}
   }
   None=>{self.ready_hits=0;self.history.clear();self.stable=None;self.reason="Unreadable".into();}
  }
 }
}
#[cfg(test)] mod tests{use super::*;
 #[test] fn invalid(){assert_eq!(read(&[],0,0,[0.,0.,1.,1.]),None);}
 #[test] fn debounce(){let mut s=State::default();s.observe(Some(Charge::Ready),2);assert!(s.stable.is_none());s.observe(Some(Charge::Ready),2);assert_eq!(s.stable,Some(Charge::Ready));s.observe(None,2);assert!(s.stable.is_none());}
}
