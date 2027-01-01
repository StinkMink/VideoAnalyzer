//! Independent panel matching against captured scoreboard samples.
//! Coordinates are normalized to the captured frame. Baseline regions remain unchanged.
use std::collections::BTreeMap;
#[derive(Clone,Copy,Debug,Default)]
pub struct Perk { pub present:bool, pub score:f32, pub rect:[f32;4] }
#[derive(Default)]
pub struct Layout { pub boxes:BTreeMap<usize,[f32;4]>, pub perks:BTreeMap<usize,Perk>, pub friendly:bool, pub enemy:bool, pub transforms:BTreeMap<String,([f32;4],[f32;4])> }
type Region=(String,bool,[f32;4]);
fn stat(name:&str)->bool {
 let s=name.to_ascii_lowercase();
 ["eliminations","assists","deaths","damage","healing","mitigation"].iter().any(|v|s.contains(v))
}
fn score(p:&[u8],w:usize,h:usize,r:[f32;4],reference:&[u8])->f32 {
 let [x,y,rw,rh]=r;
 if x<0. || y<0. || x+rw>1. || y+rh>1. || rw<=0. || rh<=0. {return f32::MAX}
 let mut err=0u32;
 for gy in 0..16 {for gx in 0..32 {
  let px=((x+rw*(gx as f32+0.5)/32.)*w as f32) as usize;
  let py=((y+rh*(gy as f32+0.5)/16.)*h as f32) as usize;
  if px>=w || py>=h {return f32::MAX}
  let k=(py*w+px)*3; let j=(gy*32+gx)*3;
  for c in 0..3 {err+=p[k+c].abs_diff(reference[j+c]) as u32;}
 }}
 err as f32/(32.*16.*3.)
}
fn panel(p:&[u8],w:usize,h:usize,base:[f32;4],reference:&[u8])->Option<[f32;4]> {
 if w<100||h<100||w.checked_mul(h)?.checked_mul(3)?!=p.len(){return None}
 let mut best=(f32::MAX,base);
 // Search width and height independently, anchored at the panel center.
 // A single uniform scale cannot represent a change in scoreboard aspect ratio.
 for sx in [0.80_f32,0.90,1.0,1.10,1.20] {
  for sy in [0.80_f32,0.90,1.0,1.10,1.20] {
   let rw=base[2]*sx; let rh=base[3]*sy;
   for dy in -4..=4 {for dx in -4..=4 {
    let r=[base[0]+(base[2]-rw)*0.5+dx as f32*0.008,
           base[1]+(base[3]-rh)*0.5+dy as f32*0.008,rw,rh];
    let e=score(p,w,h,r,reference); if e<best.0 {best=(e,r);}
   }}
  }
 }
 for step in [0.02_f32,0.01,0.005] {
  let center=best.1;
  for sx in -1..=1 {for sy in -1..=1 {for dx in -1..=1 {for dy in -1..=1 {
   let r=[center[0]+dx as f32*step*0.5,center[1]+dy as f32*step*0.5,
          center[2]+sx as f32*base[2]*step,center[3]+sy as f32*base[3]*step];
   let e=score(p,w,h,r,reference);if e<best.0 {best=(e,r);}
  }}}}
 }
 if best.0<24. {Some(best.1)} else {None}
}
pub fn update_panels(p:&[u8],w:usize,h:usize,regions:&[Region],_offset:Option<f32>)->Layout {
 let mut out=Layout::default();
 for (side,reference) in [("friendly", &include_bytes!("friendly-panel.rgb")[..]),("enemy", &include_bytes!("enemy-panel.rgb")[..])] {
  let label=format!("{side} scoreboard");
  let Some((_,_,base))=regions.iter().find(|(n,_,_)|n.eq_ignore_ascii_case(&label)) else{continue};
  let Some(found)=panel(p,w,h,*base,reference) else{continue};
  if side=="friendly" {out.friendly=true;} else {out.enemy=true;}
  out.transforms.insert(side.to_string(),(*base,found));
  for (i,(name,_,r)) in regions.iter().enumerate() {
   if !name.to_ascii_lowercase().starts_with(side) || !stat(name){continue}
   let q=map_rect(*r,*base,found);
   if q[0]>=0.&&q[1]>=0.&&q[0]+q[2]<=1.&&q[1]+q[3]<=1. {out.boxes.insert(i,q);}
  }
 }
 out
}

/// Map a configured region into the detected panel coordinate system.
pub fn map_rect(r:[f32;4],base:[f32;4],found:[f32;4])->[f32;4] {
 let sx=found[2]/base[2]; let sy=found[3]/base[3];
 [found[0]+(r[0]-base[0])*sx,found[1]+(r[1]-base[1])*sy,r[2]*sx,r[3]*sy]
}
pub fn panel_region(layout:&Layout,name:&str,r:[f32;4])->[f32;4] {
 let n=name.to_ascii_lowercase();
 for side in ["friendly","enemy"] {
  if n.starts_with(side) {if let Some((base,found))=layout.transforms.get(side){return map_rect(r,*base,*found);}}
 }
 r
}
fn slot(name:&str)->Option<usize> {name.split_whitespace().last()?.parse().ok()}
/// Apply a confirmed portrait's row displacement only when it agrees with the panel.
pub fn align_rows(layout:&mut Layout, regions:&[Region], tracked:&BTreeMap<usize,[f32;4]>) {
 let transforms=layout.transforms.clone();
 for (i,q) in layout.boxes.iter_mut() {
  let (name,_,base)=&regions[*i];
  let side=if name.to_ascii_lowercase().starts_with("friendly ") {"friendly "} else {"enemy "};
  let Some(row)=slot(name) else{continue};
  for (pi,(pn,portrait,pb)) in regions.iter().enumerate() {
   if !*portrait || !pn.to_ascii_lowercase().starts_with(side) || slot(pn)!=Some(row) {continue}
   let Some(actual)=tracked.get(&pi) else{continue};
   let expected=transforms.get(side.trim()).map(|(b,f)|map_rect(*pb,*b,*f)).unwrap_or(*pb);
   let dx=actual[0]-expected[0]; let dy=actual[1]-expected[1];
   let panel_dx=0.;let panel_dy=0.;
   if (dx-panel_dx).abs()<0.008 && (dy-panel_dy).abs()<0.008 {
    q[0]+=dx;q[1]+=dy;
   }
   break;
  }
 }
}
