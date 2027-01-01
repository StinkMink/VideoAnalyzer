//! Offline RGB portrait matching. Lower scores are better; scores are distances, not probabilities.
use std::{collections::BTreeMap, path::Path};
const SIDE: usize = 48;
#[derive(Clone)]
pub struct Template { pub hero: String, pixels: Vec<u8> }
#[derive(Clone, Debug, Default)]
pub struct ResultRow { pub best: Option<(String,f32)>, pub second: Option<(String,f32)>, pub stable: Option<String>, pub accepted: bool, pub reason: String, pending: Option<String>, streak: u32 }
// Each immediate subfolder is a hero name; PNGs must be cropped portraits.
pub fn load(dir: &Path) -> Result<(Vec<Template>,Vec<String>),String> {
 if dir.is_file(){return load_zip(dir)}
 let mut entries: Vec<_> = std::fs::read_dir(dir).map_err(|e|e.to_string())?.collect::<Result<_,_>>().map_err(|e|e.to_string())?;
 entries.sort_by_key(|e|e.file_name()); let mut out=Vec::new(); let mut warnings=Vec::new();
 for e in entries { let p=e.path(); if !p.is_dir(){continue} let hero=e.file_name().to_string_lossy().into_owned();
 let files=match std::fs::read_dir(&p){Ok(v)=>v,Err(e)=>{warnings.push(e.to_string());continue}};
 let mut files:Vec<_>=files.filter_map(Result::ok).collect(); files.sort_by_key(|e|e.file_name());
 for f in files {let p=f.path(); if !p.extension().and_then(|s|s.to_str()).map_or(false,|s|s.eq_ignore_ascii_case("png")){continue}
 match image::open(&p){Ok(img)=>{let rgb=img.to_rgb8(); let w=rgb.width() as usize; let h=rgb.height() as usize;
 if let Some(pixels)=crop(rgb.as_raw(),w,h,[0.,0.,1.,1.]){out.push(Template{hero:hero.clone(),pixels});}},Err(e)=>warnings.push(format!("{}: {e}",p.display()))}
 }} Ok((out,warnings))
}
// Dataset Studio v1 archive; never extract paths to disk.
#[derive(serde::Deserialize)] struct Manifest { format_version:u32, samples:Vec<Sample> }
#[derive(serde::Deserialize)] struct Sample { label:String, image:String }
fn load_zip(path:&Path)->Result<(Vec<Template>,Vec<String>),String>{
 use std::io::Read;
 let file=std::fs::File::open(path).map_err(|e|e.to_string())?;
 let mut zip=zip::ZipArchive::new(file).map_err(|e|e.to_string())?;
 let manifest:Manifest={let entry=zip.by_name("manifest.json").map_err(|e|e.to_string())?;
 if entry.size()>8*1024*1024{return Err("manifest too large".into())}
 serde_json::from_reader(entry).map_err(|e|e.to_string())?};
 if manifest.format_version!=1{return Err("unsupported dataset format".into())}
 let mut out=Vec::new();let mut warnings=Vec::new();
 for sample in manifest.samples {
 let name=&sample.image;
 if sample.label.trim().is_empty()||!name.starts_with("portraits/")||!name.ends_with(".png")||name.contains('\\')||name.split('/').any(|s|s.is_empty()||s=="."||s==".."){warnings.push(format!("Invalid sample: {name}"));continue}
 let result=(||->Result<Vec<u8>,String>{let entry=zip.by_name(name).map_err(|e|e.to_string())?;
 if entry.size()>16*1024*1024{return Err("image too large".into())}let mut bytes=Vec::new();entry.take(16*1024*1024+1).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
 if bytes.len()>16*1024*1024{return Err("image too large".into())}
 let mut reader=image::ImageReader::with_format(std::io::Cursor::new(bytes),image::ImageFormat::Png);
 let mut limits=image::Limits::default();limits.max_image_width=Some(4096);limits.max_image_height=Some(4096);reader.limits(limits);
 let img=reader.decode().map_err(|e|e.to_string())?.to_rgb8();
 crop(img.as_raw(),img.width() as usize,img.height() as usize,[0.,0.,1.,1.]).ok_or_else(||"invalid dimensions".into())})();
 match result{Ok(pixels)=>out.push(Template{hero:sample.label,pixels}),Err(e)=>warnings.push(format!("{name}: {e}"))}
 }Ok((out,warnings))
}
// Normalized xywh, packed RGB. Bilinear sampling onto a common grid.
pub fn crop(rgb:&[u8],w:usize,h:usize,r:[f32;4])->Option<Vec<u8>>{
 if w==0||h==0||rgb.len()!=w.checked_mul(h)?.checked_mul(3)?||!r.iter().all(|x|x.is_finite())||r[0]<0.||r[1]<0.||r[2]<=0.||r[3]<=0.||r[0]+r[2]>1.00001||r[1]+r[3]>1.00001{return None}
 let mut out=Vec::with_capacity(SIDE*SIDE*3);
 for y in 0..SIDE {for x in 0..SIDE {
 let sx=((r[0] as f64+r[2] as f64*(x as f64+0.5)/SIDE as f64)*w as f64-0.5).clamp(0.,(w-1) as f64);
 let sy=((r[1] as f64+r[3] as f64*(y as f64+0.5)/SIDE as f64)*h as f64-0.5).clamp(0.,(h-1) as f64);
 let x0=sx.floor() as usize;let y0=sy.floor() as usize;let x1=(x0+1).min(w-1);let y1=(y0+1).min(h-1);let fx=sx-x0 as f64;let fy=sy-y0 as f64;
 for c in 0..3 {let at=|x:usize,y:usize|rgb[(y*w+x)*3+c] as f64;let a=at(x0,y0)*(1.-fx)+at(x1,y0)*fx;let b=at(x0,y1)*(1.-fx)+at(x1,y1)*fx;out.push((a*(1.-fy)+b*fy).round() as u8);}
 }} Some(out)
}
fn distance(a:&[u8],b:&[u8],dx:i32,dy:i32)->f32{
 let mut color=0u64;let mut edge=0u64;let mut n=0u64;
 let lum=|p:&[u8],i:usize| (77*p[i] as i32+150*p[i+1] as i32+29*p[i+2] as i32)/256;
 for y in 3..SIDE-3 {for x in 3..SIDE-3 {let i=(y*SIDE+x)*3;let j=(((y as i32+dy) as usize)*SIDE+(x as i32+dx) as usize)*3;
 for c in 0..3{color+=u64::from(a[i+c].abs_diff(b[j+c]));}
 let ax=lum(a,i+3)-lum(a,i-3);let bx=lum(b,j+3)-lum(b,j-3);let ay=lum(a,i+SIDE*3)-lum(a,i-SIDE*3);let by=lum(b,j+SIDE*3)-lum(b,j-SIDE*3);
 edge+=(ax-bx).unsigned_abs() as u64+(ay-by).unsigned_abs() as u64;n+=1;
 }} 0.75*color as f32/(n as f32*3.*255.)+0.25*edge as f32/(n as f32*4.*255.)+0.001*(dx.abs()+dy.abs()) as f32
}
pub fn rank(p:&[u8],templates:&[Template])->Vec<(String,f32)>{
 if p.len()!=SIDE*SIDE*3{return vec![]}
 let mut best=BTreeMap::<String,(usize,f32)>::new();
 for (i,t) in templates.iter().enumerate(){let d=distance(p,&t.pixels,0,0);best.entry(t.hero.clone()).and_modify(|v|{if d<v.1{*v=(i,d)}}).or_insert((i,d));}
 let mut v:Vec<_>=best.into_iter().collect();v.sort_by(|a,b|a.1.1.total_cmp(&b.1.1).then_with(||a.0.cmp(&b.0)));
 for (_, (i,d)) in v.iter_mut().take(4){for dy in -2..=2{for dx in -2..=2{*d=d.min(distance(p,&templates[*i].pixels,dx,dy));}}}
 let mut out:Vec<_>=v.into_iter().map(|(h,(_,d))|(h,d)).collect();out.sort_by(|a,b|a.1.total_cmp(&b.1).then_with(||a.0.cmp(&b.0)));out
}
// Blank/near-uniform crops are not hero evidence. Thresholds are conservative.
pub fn blank(p:&[u8])->bool {
 if p.len()!=SIDE*SIDE*3{return true}
 let mut sum=0f64;let mut sq=0f64;let mut n=0f64;
 for c in p.chunks_exact(3){let v=(77.0_f64*c[0] as f64+150.0_f64*c[1] as f64+29.0_f64*c[2] as f64)/256.;sum+=v;sq+=v*v;n+=1.;}
 let variance=(sq/n-(sum/n).powi(2)).max(0.);
 variance<12. || sum/n<5.
}
impl ResultRow {
 pub fn observe(&mut self,p:&[u8],templates:&[Template],max:f32,margin:f32,required:u32){
 if blank(p) {self.stable=None;self.best=None;self.second=None;self.accepted=false;self.pending=None;self.streak=0;self.reason="blank / scoreboard hidden".into();return}
 let v=rank(p,templates);self.best=v.first().cloned();self.second=v.get(1).cloned();
 self.accepted=match (&self.best,&self.second){(Some((_,a)),Some((_,b)))=>*a<=max&&b>a&&b-a>=margin,_=>false};
 if self.accepted {let hero=self.best.as_ref().unwrap().0.clone();if self.pending.as_ref()==Some(&hero){self.streak=self.streak.saturating_add(1)}else{self.pending=Some(hero.clone());self.streak=1;} if self.streak>=required.max(1){self.stable=Some(hero);}self.reason=if self.streak>=required.max(1){"stable"}else{"confirming"}.into();}
 else {self.stable=None;self.pending=None;self.streak=0;self.reason=if self.best.is_none(){"no templates"}else if self.second.is_none(){"need two distinct heroes"}else{"unknown"}.into();}
 }
}
#[cfg(test)] mod tests {use super::*;
 #[test] fn crop_bounds(){assert!(crop(&[1,2,3],1,1,[0.,0.,1.,1.]).is_some());assert!(crop(&[1,2,3],1,1,[0.8,0.,0.4,1.]).is_none());}
 #[test] fn stability(){let mut a=vec![0u8;SIDE*SIDE*3];let mut b=vec![0u8;SIDE*SIDE*3];for y in 0..SIDE{for x in 0..SIDE{let i=(y*SIDE+x)*3;if (x+y)%2==0{a[i]=255;b[i+1]=255;}}}let ts=vec![Template{hero:"A".into(),pixels:a.clone()},Template{hero:"B".into(),pixels:b}];let mut row=ResultRow::default();row.observe(&a,&ts,0.18,0.04,2);assert!(row.stable.is_none());row.observe(&a,&ts,0.18,0.04,2);assert_eq!(row.stable.as_deref(),Some("A"));row.observe(&a,&ts[..1],0.18,0.04,1);assert!(!row.accepted);}
}

/// Experimental horizontal portrait search. Returns a candidate crop and its offset.
/// Baseline regions are never modified. Search is limited to the local row.
pub fn track(rgb:&[u8], w:usize,h:usize, r:[f32;4], templates:&[Template])->([f32;4],f32) {
 if templates.is_empty() || w==0 || h==0 || rgb.len()!=w.saturating_mul(h).saturating_mul(3) {return (r,0.)}
 let mut best=(f32::INFINITY,r);
 // Compare sparse samples against every reference, then let the normal matcher
 // perform the full resolution ranking at the winning position.
 for step in -8i32..=8 {
  let dx=step as f32*r[2]*0.25;
  let x=r[0]+dx;
  if x<0. || x+r[2]>1. {continue}
  let mut samples=[0u8;192];
  for yy in 0..8 {for xx in 0..8 {
   let sx=((x+r[2]*(xx as f32+0.5)/8.)*w as f32) as usize;
   let sy=((r[1]+r[3]*(yy as f32+0.5)/8.)*h as f32) as usize;
   let i=(sy.min(h-1)*w+sx.min(w-1))*3; let j=(yy*8+xx)*3;
   samples[j..j+3].copy_from_slice(&rgb[i..i+3]);
  }}
  let mut d=u64::MAX;
  for t in templates {
   let mut sum=0u64;
   for yy in 0..8 {for xx in 0..8 {let i=(yy*8+xx)*3;let j=((yy*6+3)*SIDE+xx*6+3)*3;
    for c in 0..3 {sum+=samples[i+c].abs_diff(t.pixels[j+c]) as u64;}
   }}
   d=d.min(sum);
  }
  let score=d as f32/(192.*255.)+0.002*(step.abs() as f32);
  if score<best.0 {best=(score,[x,r[1],r[2],r[3]]);}
 }
 (best.1,best.1[0]-r[0])
}
