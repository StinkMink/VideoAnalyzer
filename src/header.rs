//! Experimental fixed-scale header template. No OCR or model training.
use std::sync::OnceLock;
const W:usize=110; const H:usize=8;
fn template()-> &'static Vec<f32> { static T:OnceLock<Vec<f32>>=OnceLock::new(); T.get_or_init(||{
 let im=image::load_from_memory(include_bytes!("scoreboard-header.png")).expect("embedded header").to_rgb8();
 let small=image::imageops::resize(&im,W as u32,H as u32,image::imageops::FilterType::Triangle);
 small.pixels().map(|p|(p[0] as f32+p[1] as f32+p[2] as f32)/765.).collect()
}) }
/// Return horizontal offset from reference screenshot and score. Search near header.
/// Require a bright header background and agreement with the glyph pattern.
pub fn detect(p:&[u8],w:usize,h:usize)->Option<(f32,f32)> {
 if w<100||h<100||p.len()<w*h*3{return None}
 let t=template(); let sw=(w as f32*0.220).round().max(W as f32) as usize; let sh=(h as f32*0.02844).round().max(H as f32) as usize;
 let mut best=(f32::MAX,0usize,0usize);
 let x0=(w as f32*0.30) as usize; let x1=(w as f32*0.41) as usize;
 let y0=(h as f32*0.115) as usize; let y1=(h as f32*0.17) as usize;
 let step_x=(w/500).max(1);let step_y=(h/400).max(1);
 for y in (y0..=y1).step_by(step_y) {for x in (x0..=x1).step_by(step_x) {
  if x+sw>w||y+sh>h {continue}
  let mut err=0.; let mut bright=0.;
  for j in 0..H {for i in 0..W {let k=((y+j*sh/H)*w+x+i*sw/W)*3; let v=(p[k] as f32+p[k+1] as f32+p[k+2] as f32)/765.; let d=v-t[j*W+i];err+=d*d;bright+=v;}}
  if bright/((W*H) as f32)<0.62 {continue} err/=(W*H) as f32;
  if err<best.0 {best=(err,x,y);}
 }}
 if best.0<0.035 {Some((best.1 as f32/w as f32-0.355,1.-best.0))} else {None}
}
