//! Numeric scoreboard charge recognition. Blue ready indicator is independent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Charge { Percent(u8), Ready }
#[derive(Clone, Debug, Default)]
pub struct State { pub stable:Option<Charge>, candidate:Option<Charge>, streak:u32, pub reason:String, history:Vec<u8>, ready_hits:u32 }
const DIGITS:[[u8;12];10]=[
[28,126,99,67,195,195,195,67,99,127,126,24],
[255,255,240,240,240,240,240,240,240,240,240,240],
[60,126,99,99,96,112,120,56,24,124,254,126],
[60,126,98,96,96,56,96,224,224,255,62,60],
[96,112,120,104,108,110,102,98,255,96,96,96],
[124,124,12,14,62,254,224,192,192,255,63,8],
[56,28,12,14,62,127,195,195,195,127,126,24],
[255,127,112,56,56,24,24,12,12,6,6,3],
[60,126,226,226,102,62,102,226,227,255,126,56],
[60,126,67,195,195,119,126,112,56,56,12,12],
];
pub fn read(rgb:&[u8],w:usize,h:usize,r:[f32;4])->Option<Charge>{
 if w==0||h==0||rgb.len()!=w.checked_mul(h)?.checked_mul(3)?||!r.iter().all(|v|v.is_finite())||r[0]<0.||r[1]<0.||r[2]<=0.||r[3]<=0.||r[0]+r[2]>1.00001||r[1]+r[3]>1.00001{return None}
 let mut crop=[(0u8,0u8,0u8);62*79];
 for y in 0..79 {for x in 0..62 {
 let sx=((r[0] as f64+r[2] as f64*(x as f64+0.5)/62.)*w as f64) as usize;
 let sy=((r[1] as f64+r[3] as f64*(y as f64+0.5)/79.)*h as f64) as usize;
 let i=(sy.min(h-1)*w+sx.min(w-1))*3;
 crop[y*62+x]=(rgb[i],rgb[i+1],rgb[i+2]);
 }}
 let mut white=0;let mut cyan=0;
 for y in 20..62 {for x in 9..51 {let (a,b,c)=crop[y*62+x];if a>220&&b>220&&c>220{white+=1;}if a<100&&b>140&&c>170{cyan+=1;}}}
 if white>600&&cyan>180{return Some(Charge::Ready)}
 // Extract the central white digits, excluding the surrounding ring.
 let mut mask=[[false;62];79];let mut columns=[0usize;62];
 for y in 32..51 {for x in 16..44 {let (a,b,c)=crop[y*62+x];if a>190&&b>190&&c>190 {mask[y][x]=true;columns[x]+=1;}}}
 let mut spans=Vec::new();let mut x=16;
 while x<44 {if columns[x]==0{x+=1;continue}let start=x;while x<44&&columns[x]>0{x+=1;}if x-start>=2{spans.push((start,x));}}
 if spans.is_empty()||spans.len()>2{return None}
 let mut number=0u8;
 for (left,right) in spans {
 let mut top=51;let mut bottom=32;
 for y in 32..51 {for x in left..right {if mask[y][x]{top=top.min(y);bottom=bottom.max(y+1);}}}
 if bottom<=top||bottom-top<10||right-left>15{return None}
 let mut best=(usize::MAX,0usize);let mut second=usize::MAX;
 for (digit,template) in DIGITS.iter().enumerate(){
 let mut diff=0usize;
 for ty in 0..12 {for tx in 0..8 {
 let mut count=0;let mut total=0;
 for yy in top+(ty*(bottom-top)/12)..(top+((ty+1)*(bottom-top)/12)).max(top+ty*(bottom-top)/12+1).min(bottom) {
 for xx in left+(tx*(right-left)/8)..(left+((tx+1)*(right-left)/8)).max(left+tx*(right-left)/8+1).min(right) {total+=1;if mask[yy][xx]{count+=1;}}
 }
 let bit=count*2>=total&&total>0;let expected=(template[ty]>>tx)&1!=0;
 if bit!=expected{diff+=1;}
 }}
 if diff<best.0{second=best.0;best=(diff,digit);}else if diff<second{second=diff;}
 }
 if best.0>35||second.saturating_sub(best.0)<3{return None}
 number=number*10+best.1 as u8;
 }
 Some(Charge::Percent(number))
}
impl State {
 pub fn observe(&mut self,value:Option<Charge>,required:u32){
  let n=required.max(2);
  let valid=value.is_some();
  match value {
   Some(Charge::Ready)=>{
    self.ready_hits=self.ready_hits.saturating_add(1);
    self.history.clear(); self.candidate=None; self.streak=0;
    if self.ready_hits>=2 {self.stable=Some(Charge::Ready);self.reason="Ready indicator".into();}
    else {self.reason="Confirming ready".into();}
   }
   Some(Charge::Percent(p))=>{
    self.ready_hits=0;
    if self.stable==Some(Charge::Ready){self.stable=None;self.history.clear();self.candidate=None;self.streak=0;}
    match self.stable {
     Some(Charge::Percent(old)) if p==old=>{self.candidate=None;self.streak=0;self.reason="Stable".into();}
     Some(Charge::Percent(old)) if p>old && p-old<=3=>{
      self.stable=Some(Charge::Percent(p));self.candidate=None;self.streak=0;self.reason="Increasing".into();
     }
     _=>{
      let next=Some(Charge::Percent(p));
      if self.candidate==next {self.streak=self.streak.saturating_add(1);} else {self.candidate=next;self.streak=1;}
      if self.streak>=n {self.stable=Some(Charge::Percent(p));self.candidate=None;self.streak=0;self.reason="Confirmed".into();}
      else {self.reason="Confirming change".into();}
     }
    }
   }
   None=>{
    self.ready_hits=0;self.candidate=None;self.streak=0;
    self.history.push(0);
    if self.history.len()>=3 {self.stable=None;self.reason="Unreadable".into();}
    else {self.reason="Briefly unreadable".into();}
   }
  }
  if valid {self.history.clear();}
 }
}
#[cfg(test)] mod tests{use super::*;
 #[test] fn invalid(){assert_eq!(read(&[],0,0,[0.,0.,1.,1.]),None);}
 #[test] fn debounce(){let mut s=State::default();s.observe(Some(Charge::Ready),2);assert!(s.stable.is_none());s.observe(Some(Charge::Ready),2);assert_eq!(s.stable,Some(Charge::Ready));s.observe(None,2);assert!(s.stable.is_none());}
}
