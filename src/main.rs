use eframe::egui;
mod recognition;
mod ultimate;
mod sample_review;
use std::collections::BTreeMap;
use std::{io::Read, process::{Child, Command, Stdio}, sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc}, thread, time::{Duration, Instant, SystemTime, UNIX_EPOCH}, path::PathBuf};
use serde::{Serialize, Deserialize};

#[derive(Clone, Serialize, Deserialize)]
struct Region { name: String, #[serde(default)] portrait: bool, x: f32, y: f32, w: f32, h: f32 }
#[derive(Serialize, Deserialize)]
struct Profile { regions: Vec<Region> }
struct Frame { pixels: Vec<u8>, w: usize, h: usize, seconds: f64 }
#[derive(Clone, Copy, PartialEq)]
enum Handle { Move, Left, Right, Top, Bottom, TopLeft, TopRight, BottomLeft, BottomRight }
#[derive(Clone, Copy)]
struct Drag { index: usize, handle: Handle, original: [f32; 4], start: egui::Pos2 }
fn handles(r: egui::Rect) -> [(egui::Pos2, Handle); 8] {
 use Handle::*;
 [(r.left_top(),TopLeft),(r.right_top(),TopRight),(r.left_bottom(),BottomLeft),(r.right_bottom(),BottomRight),
 (r.left_center(),Left),(r.right_center(),Right),(r.center_top(),Top),(r.center_bottom(),Bottom)]
}
fn hit(r: egui::Rect, p: egui::Pos2) -> Option<Handle> {
 use Handle::*;
 for (point,h) in handles(r) { if point.distance(p)<=7. {return Some(h)} }
 let t=5.;
 if p.y>=r.top() && p.y<=r.bottom() {if (p.x-r.left()).abs()<=t{return Some(Left)} if (p.x-r.right()).abs()<=t{return Some(Right)}}
 if p.x>=r.left() && p.x<=r.right() {if (p.y-r.top()).abs()<=t{return Some(Top)} if (p.y-r.bottom()).abs()<=t{return Some(Bottom)}}
 if r.contains(p){Some(Move)}else{None}
}
fn bounds(r: &Region, canvas: egui::Rect) -> egui::Rect {
 let min=canvas.min+egui::vec2(r.x*canvas.width(),r.y*canvas.height());
 egui::Rect::from_min_size(min,egui::vec2(r.w*canvas.width(),r.h*canvas.height()))
}
fn edit(mut a: [f32;4], h: Handle, dx:f32, dy:f32) -> [f32;4] {
 use Handle::*; let min=0.005_f32;
 if h==Move {a[0]=(a[0]+dx).clamp(0.,1.-a[2]); a[1]=(a[1]+dy).clamp(0.,1.-a[3]);return a}
 let (mut l,mut t,mut r,mut b)=(a[0],a[1],a[0]+a[2],a[1]+a[3]);
 if matches!(h,Left|TopLeft|BottomLeft){l=(l+dx).clamp(0.,r-min)}
 if matches!(h,Right|TopRight|BottomRight){r=(r+dx).clamp(l+min,1.)}
 if matches!(h,Top|TopLeft|TopRight){t=(t+dy).clamp(0.,b-min)}
 if matches!(h,Bottom|BottomLeft|BottomRight){b=(b+dy).clamp(t+min,1.)}
 [l,t,r-l,b-t]
}
#[derive(Default)]
struct AnalysisState { ultimates:BTreeMap<usize,ultimate::State>, raw_ultimates:BTreeMap<usize,Option<ultimate::Charge>>, rows:BTreeMap<usize,recognition::ResultRow>, last:BTreeMap<usize,Vec<u8>>, last_time:f64, unknown:u64, skipped:u64, saved:u64, events:u64 }
struct Analyzer {
    review: sample_review::Review,
    templates: Vec<recognition::Template>, reference_path:String, reference_status:String, recognition_on:bool, collect_unknown:bool, max_distance:f32, min_margin:f32, stable_frames:u32, duplicate_threshold:f32, analysis:AnalysisState, analysis_status:String,
    source: String, live: bool, ffmpeg: String, fps: u32, width: usize, height: usize,
    frozen: bool, freeze_delay: u32, freeze_at: Option<Instant>, running: bool, stop: Arc<AtomicBool>, rx: Option<mpsc::Receiver<Result<Frame,String>>>,
    texture: Option<egui::TextureHandle>, frame: Option<Frame>, status: String,
    regions: Vec<Region>, selected: usize, out: String, auto: bool, interval: f64,
    last_save: f64, count: u64, session: String, region_name: String, drag: Option<Drag>,
}
impl Default for Analyzer {
 fn default()->Self { Self { review:sample_review::Review::default(), templates:Vec::new(),reference_path:r"C:\Users\Calister\Documents\AICodedPrograms\OverwatchVisor\VIDEO ANAYLER\CharacterDatabase-filtered.zip".into(),reference_status:"Load a folder of hero portrait references".into(),recognition_on:false,collect_unknown:false,max_distance:0.18,min_margin:0.015,stable_frames:3,duplicate_threshold:0.015,analysis:AnalysisState::default(),analysis_status:"Recognition idle".into(),source:String::new(),live:true,ffmpeg:"ffmpeg".into(),fps:5,width:1280,height:720,frozen:false,freeze_delay:5,freeze_at:None,running:false,stop:Arc::new(AtomicBool::new(false)),rx:None,texture:None,frame:None,status:"Ready. Start Overwatch for Game Capture, or select a video file.".into(),regions:std::fs::read_to_string("visor-regions.json").ok().and_then(|s|serde_json::from_str::<Profile>(&s).ok()).filter(|p|!p.regions.is_empty()).or_else(||serde_json::from_str::<Profile>(include_str!("visor-regions.json")).ok()).map(|p|p.regions).unwrap_or_else(||vec![Region{name:"Full frame".into(),portrait:false,x:0.,y:0.,w:1.,h:1.}]),selected:0,out:"samples".into(),auto:false,interval:2.,last_save:-1.,count:0,session:String::new(),region_name:"HUD region".into(),drag:None } }
}
fn stamp()->u128 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() }
impl Analyzer {
 fn start(&mut self) {
  if self.running {return} self.freeze_at=None; self.frozen=false; self.analysis=AnalysisState::default(); self.analysis_status="Recognition idle".into(); self.frame=None; self.texture=None; if !self.live && self.source.trim().is_empty(){self.status="Enter a video file path.".into();return}
  let (tx,rx)=mpsc::sync_channel(2); let stop=Arc::new(AtomicBool::new(false));
  if self.live {
   #[cfg(not(windows))] {self.status="Game Capture requires Windows.".into();return;}
   #[cfg(windows)] {
    let fps=self.fps; let worker_stop=stop.clone();
    self.stop=stop; self.rx=Some(rx); self.running=true; self.count=0; self.last_save=-1.; self.session=stamp().to_string(); self.status="Starting Overwatch game capture…".into();
    thread::spawn(move || game_capture(tx,worker_stop,fps)); return;
   }
  }
  let mut cmd=Command::new(&self.ffmpeg); cmd.args(["-hide_banner","-loglevel","error","-nostdin"]);
  cmd.args(["-re","-i",&self.source]);
  let (w,h,fps)=(self.width,self.height,self.fps);
  cmd.args(["-an","-vf", &format!("fps={fps},scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"),"-pix_fmt","rgb24","-f","rawvideo","pipe:1"]).stdout(Stdio::piped()).stderr(Stdio::null());
  let child=match cmd.spawn(){Ok(c)=>c,Err(e)=>{self.status=format!("Cannot start FFmpeg: {e}");return}};
  self.stop=stop.clone(); self.rx=Some(rx); self.running=true; self.count=0; self.last_save=-1.; self.session=stamp().to_string(); self.status="Analyzing (passive capture)".into();
  thread::spawn(move || { let mut child:Child=child; let mut stdout=child.stdout.take().unwrap(); let mut n=0u64;
   loop {if stop.load(Ordering::Relaxed){break} let mut pixels=vec![0;w*h*3]; if stdout.read_exact(&mut pixels).is_err(){break}
    let frame=Frame{pixels,w,h,seconds:n as f64/fps as f64}; n+=1;
    match tx.try_send(Ok(frame)){Ok(())=>{},Err(mpsc::TrySendError::Full(_))=>{},Err(mpsc::TrySendError::Disconnected(_))=>break}
   } let _=child.kill(); let status=child.wait(); if !stop.load(Ordering::Relaxed){let _=tx.send(Err(format!("Capture ended ({status:?}). Check FFmpeg input and capture permissions if unexpected.")));}
  });
 }
 fn halt(&mut self){self.freeze_at=None;self.stop.store(true,Ordering::Relaxed);self.rx=None;self.running=false;self.status="Stopped".into();}
 fn save_one(&mut self){let Some(f)=self.frame.as_ref() else{return}; let Some(r)=self.regions.get(self.selected) else{return};
  let x=(r.x*f.w as f32).round() as usize; let y=(r.y*f.h as f32).round() as usize;
  let w=((r.w*f.w as f32).round() as usize).max(1).min(f.w.saturating_sub(x)); let h=((r.h*f.h as f32).round() as usize).max(1).min(f.h.saturating_sub(y)); if w==0||h==0{return}
  let dir=PathBuf::from(&self.out).join(&self.session); let result=(||->Result<(),String>{std::fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
   let mut img=image::RgbImage::new(w as u32,h as u32); for yy in 0..h {for xx in 0..w {let i=((y+yy)*f.w+x+xx)*3; img.put_pixel(xx as u32,yy as u32,image::Rgb([f.pixels[i],f.pixels[i+1],f.pixels[i+2]]));}}
   let name=format!("sample_{:06}",self.count); img.save(dir.join(format!("{name}.png"))).map_err(|e|e.to_string())?;
   let meta=serde_json::json!({"timestamp_seconds":f.seconds,"region":r,"source":if self.live {"game_capture"} else {&self.source},"frame_width":f.w,"frame_height":f.h});
   std::fs::write(dir.join(format!("{name}.json")),serde_json::to_vec_pretty(&meta).unwrap()).map_err(|e|e.to_string())?; Ok(())})();
  match result {Ok(())=>{self.count+=1;self.last_save=f.seconds;},Err(e)=>self.status=format!("Save failed: {e}")}
 }
 // A full-frame selection is a preview region, not a portrait sample.
 fn save(&mut self) {
  let original=self.selected;
  let full=self.regions.get(original).map_or(false,|r|r.w>=0.99 && r.h>=0.99);
  if full && self.regions.iter().any(|r|r.portrait) {
   let indices:Vec<usize>=self.regions.iter().enumerate().filter(|(_,r)|r.portrait).map(|(i,_)|i).collect();
   for i in indices {self.selected=i; self.save_one();}
   self.selected=original;
  } else if full {
   self.status="Full-frame saving disabled. Configure a hero portrait region first.".into();
   if let Some(f)=&self.frame {self.last_save=f.seconds;}
  } else {self.save_one();}
 }
 fn load_references(&mut self){
  match recognition::load(std::path::Path::new(&self.reference_path)) {
   Ok((templates,warnings))=>{let heroes:std::collections::BTreeSet<_>=templates.iter().map(|t|t.hero.clone()).collect();self.reference_status=format!("{} images, {} heroes; {} warnings",templates.len(),heroes.len(),warnings.len());if let Some(w)=warnings.first(){self.reference_status.push_str(&format!("; {w}"));} self.templates=templates;},
   Err(e)=>{self.templates.clear();self.reference_status=format!("Reference load failed: {e}");}
  }
 }
 fn analyze(&mut self){
  let Some(f)=self.frame.as_ref() else{return};
  if self.templates.is_empty(){self.analysis_status="Load reference portraits first".into();return}
  let mut messages=Vec::new();
  for (i,r) in self.regions.iter().enumerate().filter(|(_,r)|r.portrait){
   let Some(p)=recognition::crop(&f.pixels,f.w,f.h,[r.x,r.y,r.w,r.h]) else{continue};
   let row=self.analysis.rows.entry(i).or_default();let old=row.stable.clone();
   row.observe(&p,&self.templates,self.max_distance,self.min_margin,self.stable_frames);
   if old!=row.stable {messages.push(serde_json::json!({"type":"identity_change","region_index":i,"region":r.name,"previous":old,"current":row.stable,"seconds":f.seconds}));}
   if row.reason=="blank / scoreboard hidden" {continue;}
   if !row.accepted {self.analysis.unknown+=1;
    if self.collect_unknown {
     let duplicate=self.analysis.last.get(&i).map_or(false,|last| {
      let d=last.iter().zip(&p).map(|(a,b)|u64::from(a.abs_diff(*b))).sum::<u64>() as f32/(p.len() as f32*255.);
      d<=self.duplicate_threshold
     });
     if duplicate {self.analysis.skipped+=1;} else {
      let dir=PathBuf::from(&self.out).join(&self.session).join("unknown");
      let name=format!("region_{i:03}_{:06}",self.analysis.saved);
      let result=(||->Result<(),String>{
       std::fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
       let x=(r.x*f.w as f32).round() as usize;let y=(r.y*f.h as f32).round() as usize;
       let w=((r.w*f.w as f32).round() as usize).max(1).min(f.w.saturating_sub(x));let h=((r.h*f.h as f32).round() as usize).max(1).min(f.h.saturating_sub(y));
       if w==0||h==0{return Err("empty crop".into())}
       let mut img=image::RgbImage::new(w as u32,h as u32);
       for yy in 0..h{for xx in 0..w{let k=((y+yy)*f.w+x+xx)*3;img.put_pixel(xx as u32,yy as u32,image::Rgb([f.pixels[k],f.pixels[k+1],f.pixels[k+2]]));}}
       img.save(dir.join(format!("{name}.png"))).map_err(|e|e.to_string())?;
       let meta=serde_json::json!({"seconds":f.seconds,"region_index":i,"region":r,"best":row.best,"second":row.second,"reason":row.reason,"suggested_label":row.best.as_ref().map(|v|&v.0),"confirmed_label":row.stable,"source":if self.live{"game_capture"}else{&self.source},"frame_width":f.w,"frame_height":f.h});
       std::fs::write(dir.join(format!("{name}.json")),serde_json::to_vec_pretty(&meta).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;Ok(())
      })();
      match result {Ok(())=>{self.analysis.last.insert(i,p);self.analysis.saved+=1;},Err(e)=>{self.analysis_status=format!("Unknown save failed: {e}");}}
     }
    }
   }
  }
  for (i,r) in self.regions.iter().enumerate().filter(|(_,r)| !r.portrait && r.name.to_ascii_lowercase().contains("friendly ultimate")) {
   let value=ultimate::read(&f.pixels,f.w,f.h,[r.x,r.y,r.w,r.h]);
   let state=self.analysis.ultimates.entry(i).or_default();let previous=state.stable.clone();
   let raw=value.clone();
   if self.analysis.raw_ultimates.get(&i)!=Some(&raw) {
    messages.push(serde_json::json!({"type":"ultimate_raw_transition","region_index":i,"region":r.name,"raw":format!("{raw:?}"),"previous_raw":format!("{:?}",self.analysis.raw_ultimates.get(&i)),"seconds":f.seconds}));
    self.analysis.raw_ultimates.insert(i,raw.clone());
   }
   state.observe(value,self.stable_frames);
   if previous!=state.stable && state.stable.is_some() {messages.push(serde_json::json!({"type":"ultimate_change","region_index":i,"region":r.name,"previous":previous.as_ref().map(|v|format!("{v:?}")),"current":state.stable.as_ref().map(|v|format!("{v:?}")),"seconds":f.seconds}));}
  }
  for msg in messages {let dir=PathBuf::from(&self.out).join(&self.session);let result=(||->std::io::Result<()>{use std::io::Write;std::fs::create_dir_all(&dir)?;let mut file=std::fs::OpenOptions::new().create(true).append(true).open(dir.join("events.jsonl"))?;writeln!(file,"{}",msg)})();match result{Ok(())=>self.analysis.events+=1,Err(e)=>self.analysis_status=format!("Event log failed: {e}")}}
  if self.analysis_status=="Recognition idle"{self.analysis_status="Analyzing portrait regions".into();}
 }
 fn save_event(&mut self) {
  let Some(f)=self.frame.as_ref() else{return};
  let dir=PathBuf::from(&self.out).join(&self.session).join("screenshots");
  let result=(||->Result<usize,String>{
   use std::io::Write;
   std::fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
   let id=format!("marker_{}_{}",stamp(),self.analysis.events);
   let full_name=format!("{id}_scoreboard.png");
   let full=image::RgbImage::from_raw(f.w as u32,f.h as u32,f.pixels.clone()).ok_or("invalid frame")?;
   full.save(dir.join(&full_name)).map_err(|e|e.to_string())?;
   let mut crops=Vec::new();
   for (i,r) in self.regions.iter().enumerate().filter(|(_,r)|r.portrait) {
    let x=(r.x*f.w as f32).round() as usize;
    let y=(r.y*f.h as f32).round() as usize;
    let w=((r.w*f.w as f32).round() as usize).min(f.w.saturating_sub(x));
    let h=((r.h*f.h as f32).round() as usize).min(f.h.saturating_sub(y));
    if w==0 || h==0 {continue}
    let mut pixels=Vec::with_capacity(w*h*3);
    for yy in y..y+h {let start=(yy*f.w+x)*3; pixels.extend_from_slice(&f.pixels[start..start+w*3]);}
    let img=image::RgbImage::from_raw(w as u32,h as u32,pixels).ok_or("invalid crop")?;
    let name=format!("{id}_region_{i:02}.png");
    img.save(dir.join(&name)).map_err(|e|e.to_string())?;
    let row=self.analysis.rows.get(&i);
    crops.push(serde_json::json!({"region_index":i,"region":r.name,"image":format!("screenshots/{name}"),"hero":row.and_then(|v|v.stable.as_ref()),"best":row.and_then(|v|v.best.as_ref()),"status":row.map(|v|v.reason.as_str())}));
   }
   let mut ultimate_crops=Vec::new();
   for (i,r) in self.regions.iter().enumerate().filter(|(_,r)| !r.portrait && r.name.to_ascii_lowercase().contains("friendly ultimate")) {
    let x=(r.x*f.w as f32).round() as usize; let y=(r.y*f.h as f32).round() as usize;
    let w=((r.w*f.w as f32).round() as usize).min(f.w.saturating_sub(x));
    let h=((r.h*f.h as f32).round() as usize).min(f.h.saturating_sub(y));
    if w==0||h==0 {continue}
    let mut pixels=Vec::with_capacity(w*h*3);
    for yy in y..y+h {let start=(yy*f.w+x)*3; pixels.extend_from_slice(&f.pixels[start..start+w*3]);}
    let img=image::RgbImage::from_raw(w as u32,h as u32,pixels).ok_or("invalid ultimate crop")?;
    let name=format!("{id}_ultimate_{i:02}.png");
    img.save(dir.join(&name)).map_err(|e|e.to_string())?;
    let slot=r.name.split_whitespace().last().and_then(|s|s.parse::<usize>().ok());
    let hero=slot.and_then(|n|self.regions.iter().enumerate().find(|(_,p)|p.portrait && p.name.split_whitespace().last().and_then(|s|s.parse::<usize>().ok())==Some(n))).and_then(|(j,_)|self.analysis.rows.get(&j)).and_then(|row|row.stable.as_ref());
    ultimate_crops.push(serde_json::json!({"region_index":i,"region":r.name,"image":format!("screenshots/{name}"),"slot":slot,"hero":hero}));
   }
   let event=serde_json::json!({"type":"manual_marker","unix_ms":stamp().to_string(),"seconds":f.seconds,"image":format!("screenshots/{full_name}"),"portraits":crops,"ultimates":ultimate_crops,"source":if self.live{"game_capture"}else{&self.source}});
   let mut file=std::fs::OpenOptions::new().create(true).append(true).open(dir.parent().unwrap().join("events.jsonl")).map_err(|e|e.to_string())?;
   writeln!(file,"{}",event).map_err(|e|e.to_string())?;
   Ok(crops.len())
  })();
  match result {Ok(n)=>{self.analysis.events+=1;self.status=format!("Scoreboard screenshot and {n} portrait crops saved");},Err(e)=>self.status=format!("Marker failed: {e}")}
 }
 fn profile(&mut self,save:bool){if save {let p=Profile{regions:self.regions.clone()}; match std::fs::write("visor-regions.json",serde_json::to_string_pretty(&p).unwrap()){Ok(())=>self.status="Saved visor-regions.json".into(),Err(e)=>self.status=e.to_string()}} else {match std::fs::read_to_string("visor-regions.json").map_err(|e|e.to_string()).and_then(|s|serde_json::from_str::<Profile>(&s).map_err(|e|e.to_string())){Ok(p) if !p.regions.is_empty()=>{self.regions=p.regions;self.selected=self.regions.iter().position(|r|r.portrait).unwrap_or(0);self.status="Loaded visor-regions.json".into()},Ok(_)=>self.status="Empty profile".into(),Err(e)=>self.status=e}}}
}
impl eframe::App for Analyzer {
 fn update(&mut self,ctx:&egui::Context,_:&mut eframe::Frame){
  if let Some(deadline)=self.freeze_at {
   if Instant::now() >= deadline {self.freeze_at=None; self.frozen=true; self.drag=None;}
   else {ctx.request_repaint_after(Duration::from_millis(50));}
  }
  if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key {key:egui::Key::Space, pressed:true, repeat:false, ..}))) && !ctx.wants_keyboard_input() {self.save_event();}
  let mut incoming=None; let mut ended=None;
  if let Some(rx)=&self.rx {while let Ok(msg)=rx.try_recv(){match msg{Ok(f)=>incoming=Some(f),Err(e)=>ended=Some(e)}}}
  if let Some(f)=incoming.filter(|_| !self.frozen) {let img=egui::ColorImage::from_rgb([f.w,f.h],&f.pixels); if let Some(t)=&mut self.texture{t.set(img,egui::TextureOptions::LINEAR)}else{self.texture=Some(ctx.load_texture("capture",img,egui::TextureOptions::LINEAR));} self.frame=Some(f); if self.recognition_on {self.analyze();} if self.auto && self.frame.as_ref().unwrap().seconds-self.last_save>=self.interval{self.save();}}
  if let Some(e)=ended{self.halt();self.status=e;}
  egui::SidePanel::left("controls").default_width(285.).show(ctx,|ui|{
   egui::ScrollArea::vertical().auto_shrink([false,false]).show(ui,|ui|{
   ui.heading("Video Analyzer 0.4.9"); ui.separator();
   ui.add_enabled_ui(!self.running,|ui|{ui.radio_value(&mut self.live,true,"Game Capture");ui.radio_value(&mut self.live,false,"Video file");
    if !self.live {ui.label("Video path");ui.text_edit_singleline(&mut self.source);}
    if !self.live {ui.label("FFmpeg executable");ui.text_edit_singleline(&mut self.ffmpeg);}
    ui.add(egui::Slider::new(&mut self.fps,1..=30).text("Analysis FPS"));
    egui::ComboBox::from_label("Frame size").selected_text(format!("{} × {}",self.width,self.height)).show_ui(ui,|ui|{for (w,h) in [(640,360),(1280,720),(1920,1080)] {if ui.selectable_label(self.width==w,format!("{w} × {h}")).clicked(){self.width=w;self.height=h;}}});
   });
   if self.running {if ui.button("Stop capture").clicked(){self.halt()}} else if ui.button("Start analysis").clicked(){self.start()}
   ui.add(egui::Slider::new(&mut self.freeze_delay,0..=30).text("Freeze delay (seconds)"));
   ui.add_enabled_ui(self.frame.is_some(), |ui| {
    if self.frozen {if ui.button("Resume preview").clicked(){self.frozen=false; self.drag=None;}}
    else if let Some(deadline)=self.freeze_at {
     let remaining=deadline.saturating_duration_since(Instant::now()).as_secs_f32().ceil() as u32;
     ui.label(format!("Freezing in {remaining}s — open scoreboard now"));
     if ui.button("Cancel countdown").clicked(){self.freeze_at=None;}
    } else if ui.button("Freeze frame").clicked(){
     if self.freeze_delay==0 {self.frozen=true; self.drag=None;}
     else {self.freeze_at=Some(Instant::now()+Duration::from_secs(self.freeze_delay as u64)); ctx.request_repaint();}
    }
   });
   if self.frozen {ui.label("Frame frozen — edit regions now.");}
   ui.separator();ui.label("Output folder");ui.text_edit_singleline(&mut self.out);ui.checkbox(&mut self.auto,"Automatically save selected region");ui.add(egui::Slider::new(&mut self.interval,0.5..=30.).text("Seconds/sample"));
   if ui.button("Save current region").clicked(){self.save()}
   ui.label(format!("Samples: {}",self.count));ui.separator();ui.label("Regions (normalized coordinates)");
   for (i,r) in self.regions.iter().enumerate(){if ui.selectable_label(self.selected==i,&r.name).clicked(){self.selected=i;}}
   if let Some(r)=self.regions.get_mut(self.selected){ui.horizontal(|ui|{ui.label("Name");ui.text_edit_singleline(&mut r.name);});
    ui.checkbox(&mut r.portrait,"Hero portrait region");
    ui.add(egui::Slider::new(&mut r.x,0.0..=0.99).text("X"));ui.add(egui::Slider::new(&mut r.y,0.0..=0.99).text("Y"));
    ui.add(egui::Slider::new(&mut r.w,0.01..=1.0-r.x).text("Width"));ui.add(egui::Slider::new(&mut r.h,0.01..=1.0-r.y).text("Height"));}
   // Preview the selected crop without changing the captured frame.
   if let (Some(r),Some(t))=(self.regions.get(self.selected),self.texture.as_ref()) {
    ui.label("Region preview");
    let size=t.size_vec2();
    let aspect=(r.w*size.x/(r.h*size.y)).max(0.01);
    let width=ui.available_width().min(250.);
    let height=(width/aspect).min(180.);
    let width=(height*aspect).min(width);
    let (rect,_)=ui.allocate_exact_size(egui::vec2(width,height),egui::Sense::hover());
    let uv=egui::Rect::from_min_max(egui::pos2(r.x,r.y),egui::pos2(r.x+r.w,r.y+r.h));
    ui.painter().image(t.id(),rect,uv,egui::Color32::WHITE);
   }
   if ui.button("Duplicate selected").clicked() {
    if let Some(mut r)=self.regions.get(self.selected).cloned() {
     r.name=format!("{} copy",r.name);
     r.x=(r.x+0.015).min(1.-r.w).max(0.);
     r.y=(r.y+0.015).min(1.-r.h).max(0.);
     self.regions.push(r);self.selected=self.regions.len()-1;
    }
   }
   if ui.button("Add region").clicked(){self.regions.push(Region{name:format!("Region {}",self.regions.len()+1),portrait:false,x:0.,y:0.,w:0.25,h:0.25});self.selected=self.regions.len()-1;}
   if self.regions.len()>1 && ui.button("Remove selected").clicked(){self.regions.remove(self.selected);self.selected=0;}
   ui.horizontal(|ui|{if ui.button("Save profile").clicked(){self.profile(true)}if ui.button("Load profile").clicked(){self.profile(false)}});
   ui.separator(); ui.heading("Portrait analysis");
   ui.add_enabled_ui(!self.running,|ui|{
    ui.label("Reference folder or Dataset Studio ZIP");ui.text_edit_singleline(&mut self.reference_path);
    if ui.button("Load references").clicked(){self.load_references();}
    ui.label(&self.reference_status);
    ui.checkbox(&mut self.recognition_on,"Enable recognition");
    ui.checkbox(&mut self.collect_unknown,"Collect unknown portraits");
    ui.add(egui::Slider::new(&mut self.max_distance,0.01..=0.5).text("Max distance"));
    ui.add(egui::Slider::new(&mut self.min_margin,0.0..=0.2).text("Min margin"));
    ui.add(egui::Slider::new(&mut self.stable_frames,1..=10).text("Confirm frames"));
    ui.add(egui::Slider::new(&mut self.duplicate_threshold,0.0..=0.1).text("Duplicate threshold"));
   });
   ui.label(format!("Unknown: {} | Saved: {}",self.analysis.unknown,self.analysis.saved));
   ui.label(format!("Duplicates skipped: {} | Events: {}",self.analysis.skipped,self.analysis.events));
   ui.label(&self.analysis_status);
   ui.separator();ui.heading("Ultimate charge (experimental)");
   for (i,state) in &self.analysis.ultimates {
    if let Some(r)=self.regions.get(*i) {
     let value=match state.stable {Some(ultimate::Charge::Percent(p))=>format!("{p}%"),Some(ultimate::Charge::Ready)=>"READY".into(),None=>state.reason.clone()};
     let slot=r.name.split_whitespace().last().and_then(|s|s.parse::<usize>().ok());
     let hero=slot.and_then(|n|self.regions.iter().enumerate().find(|(_,p)|p.portrait && p.name.split_whitespace().last().and_then(|s|s.parse::<usize>().ok())==Some(n))).and_then(|(j,_)|self.analysis.rows.get(&j)).and_then(|v|v.stable.as_deref()).unwrap_or("Unknown hero");
     ui.label(format!("{} ({hero}): {value}",r.name));
    }
   }
   self.review.ui(ui,ctx,&self.out);
   for (i,row) in &self.analysis.rows {if let Some(r)=self.regions.get(*i){ui.label(format!("{}: {}",r.name,row.stable.as_deref().unwrap_or(&row.reason)));if let Some((name,d))=&row.best{ui.small(format!("Best: {name} {d:.3}"));}if let Some((name,d))=&row.second{ui.small(format!("Next: {name} {d:.3}"));}}}

  });
  });
  egui::CentralPanel::default().show(ctx,|ui|{
   ui.label(&self.status); if let Some(f)=&self.frame{ui.label(format!("Time: {:.2}s | {} × {}",f.seconds,f.w,f.h));}
   if let Some(t)=&self.texture {
    let available=ui.available_size();let size=t.size_vec2();let scale=(available.x/size.x).min(available.y/size.y).max(0.01);
    let (rect,response)=ui.allocate_exact_size(size*scale,egui::Sense::click_and_drag());
    ui.painter().image(t.id(),rect,egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.)),egui::Color32::WHITE);
    // Start on the original press position, not after the drag threshold.
    if response.drag_started() || response.clicked() {
     let pos=ctx.input(|i|i.pointer.press_origin());
     if let Some(p)=pos {
      let mut found=None;
      if let Some(r)=self.regions.get(self.selected){if let Some(h)=hit(bounds(r,rect),p){if h!=Handle::Move{found=Some((self.selected,h));}}}
      if found.is_none(){for i in (0..self.regions.len()).rev(){if let Some(h)=hit(bounds(&self.regions[i],rect),p){found=Some((i,h));break}}}
      if let Some((i,h))=found {self.selected=i; let r=&self.regions[i];self.drag=Some(Drag{index:i,handle:h,original:[r.x,r.y,r.w,r.h],start:p});}
     }
    }
    if let Some(d)=self.drag {
     if let Some(p)=ctx.input(|i|i.pointer.interact_pos()) {
      if let Some(r)=self.regions.get_mut(d.index){let a=edit(d.original,d.handle,(p.x-d.start.x)/rect.width(),(p.y-d.start.y)/rect.height());[r.x,r.y,r.w,r.h]=a;}
     }
     if !ctx.input(|i|i.pointer.primary_down()){self.drag=None;}
    }
    for (i,r) in self.regions.iter().enumerate(){let b=bounds(r,rect);let color=if i==self.selected{egui::Color32::YELLOW}else{egui::Color32::LIGHT_BLUE};
     ui.painter().rect_stroke(b,0.,egui::Stroke::new(1.5_f32,color));
     if i==self.selected{for (p,_) in handles(b){ui.painter().rect_filled(egui::Rect::from_center_size(p,egui::vec2(7.,7.)),0.,color);}}
    }
   }
  });
  if self.running{ctx.request_repaint_after(Duration::from_millis(30));}
 }
}
impl Drop for Analyzer {fn drop(&mut self){self.stop.store(true,Ordering::Relaxed);}}
fn main()->eframe::Result<()> {let opts=eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([1100.,760.]),..Default::default()};eframe::run_native("Visor Video Analyzer",opts,Box::new(|_|Ok({let mut app=Analyzer::default(); app.selected=app.regions.iter().position(|r|r.portrait).unwrap_or(0); app.load_references(); Box::new(app)})))}
#[cfg(windows)]
mod game {
 use super::*;
 use windows_capture::{capture::{Context, GraphicsCaptureApiHandler}, frame::Frame as WinFrame,
 graphics_capture_api::InternalCaptureControl, settings::{Settings, ColorFormat, CursorCaptureSettings,
 DrawBorderSettings, SecondaryWindowSettings, MinimumUpdateIntervalSettings, DirtyRegionSettings}, window::Window};
 type Error=Box<dyn std::error::Error+Send+Sync>;
 struct Flags {tx:mpsc::SyncSender<Result<Frame,String>>,stop:Arc<AtomicBool>,interval:Duration,start:Instant}
 struct Capture {flags:Flags,last:Option<Instant>}
 impl GraphicsCaptureApiHandler for Capture {
  type Flags=Flags; type Error=Error;
  fn new(ctx:Context<Self::Flags>)->Result<Self,Self::Error>{Ok(Self{flags:ctx.flags,last:None})}
  fn on_frame_arrived(&mut self,frame:&mut WinFrame,control:InternalCaptureControl)->Result<(),Self::Error>{
   if self.flags.stop.load(Ordering::Relaxed){control.stop();return Ok(())}
   let now=Instant::now();if self.last.map_or(false,|t|now.duration_since(t)<self.flags.interval){return Ok(())}self.last=Some(now);
   let w=frame.width() as usize;let h=frame.height() as usize;
   let buffer=frame.buffer()?;let mut scratch=Vec::new();let bytes=buffer.as_nopadding_buffer(&mut scratch);
   let len=w.checked_mul(h).and_then(|n|n.checked_mul(4)).ok_or("frame too large")?;
   if bytes.len()<len{return Err("short frame buffer".into())}
   let mut pixels=Vec::with_capacity(w*h*3);for p in bytes[..len].chunks_exact(4){pixels.extend_from_slice(&[p[2],p[1],p[0]]);}
   let _=self.flags.tx.try_send(Ok(Frame{pixels,w,h,seconds:self.flags.start.elapsed().as_secs_f64()}));Ok(())
  }
 }
 fn find_game()->Result<Window,String>{
  let mut matches:Vec<_>=Window::enumerate().map_err(|e|e.to_string())?.into_iter().filter(|w|w.process_name().map(|s|s.eq_ignore_ascii_case("Overwatch.exe")).unwrap_or(false)).collect();
  matches.sort_by_key(|w|{let title=w.title().unwrap_or_default();let area=w.rect().map(|r|(r.right-r.left).max(0) as i64*(r.bottom-r.top).max(0) as i64).unwrap_or(0);(title.eq_ignore_ascii_case("Overwatch"),area)});
  matches.pop().ok_or_else(||"Overwatch.exe not found. Start the game and retry.".into())
 }
 pub fn run(tx:mpsc::SyncSender<Result<Frame,String>>,stop:Arc<AtomicBool>,fps:u32){
  let result=(||->Result<(),String>{
   let target=find_game()?;
   let settings=Settings::new(target,CursorCaptureSettings::Default,DrawBorderSettings::Default,SecondaryWindowSettings::Default,MinimumUpdateIntervalSettings::Default,DirtyRegionSettings::Default,ColorFormat::Bgra8,Flags{tx:tx.clone(),stop:stop.clone(),interval:Duration::from_secs_f64(1./fps.max(1) as f64),start:Instant::now()});
   let control=Capture::start_free_threaded(settings).map_err(|e|format!("Game capture failed: {e}"))?;
   while !stop.load(Ordering::Relaxed)&& !control.is_finished(){thread::sleep(Duration::from_millis(50));}
   if control.is_finished(){control.wait().map_err(|e|format!("Game capture ended: {e}"))?;}else{control.stop().map_err(|e|format!("Game capture stop failed: {e}"))?;} Ok(())
  })();
  if !stop.load(Ordering::Relaxed){let _=tx.try_send(Err(result.err().unwrap_or_else(||"Game capture ended".into())));}
 }
}
#[cfg(windows)]
fn game_capture(tx:mpsc::SyncSender<Result<Frame,String>>,stop:Arc<AtomicBool>,fps:u32){game::run(tx,stop,fps)}
