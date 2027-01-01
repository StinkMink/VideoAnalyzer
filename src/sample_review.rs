use std::path::{Path,PathBuf};
use eframe::egui;
#[derive(Default)]
pub struct Review { files:Vec<PathBuf>, index:usize, label:String, texture:Option<egui::TextureHandle>, loaded:Option<PathBuf>, status:String }
impl Review {
 pub fn ui(&mut self,ui:&mut egui::Ui,ctx:&egui::Context,root:&str) {
  ui.collapsing("Sample review",|ui|{
   if ui.button("Refresh samples").clicked(){
    self.files.clear();self.index=0;self.loaded=None;self.texture=None;
    fn scan(p:&Path,out:&mut Vec<PathBuf>,depth:u8){if depth==0{return} if let Ok(entries)=std::fs::read_dir(p){for e in entries.flatten(){let p=e.path();if p.is_dir(){scan(&p,out,depth-1)}else if matches!(p.extension().and_then(|s|s.to_str()),Some("png"|"jpg"|"jpeg")) && p.with_extension("json").is_file(){out.push(p)}}}}
    scan(Path::new(root),&mut self.files,4);self.files.sort();self.status=format!("{} samples",self.files.len());
   }
   ui.label(&self.status);
   if self.files.is_empty(){return}
   self.index=self.index.min(self.files.len()-1);
   let p=self.files[self.index].clone();
   if self.loaded.as_ref()!=Some(&p){
    self.texture=None;self.label.clear();
    if let Ok(img)=image::open(&p){let rgb=img.to_rgb8();let size=[rgb.width() as usize,rgb.height() as usize];self.texture=Some(ctx.load_texture("review",egui::ColorImage::from_rgb(size,rgb.as_raw()),egui::TextureOptions::LINEAR));}
    if let Ok(data)=std::fs::read_to_string(p.with_extension("json")){if let Ok(v)=serde_json::from_str::<serde_json::Value>(&data){if let Some(s)=v.get("label").or_else(||v.get("suggested_label")).and_then(|v|v.as_str()){self.label=s.into();}}}
    self.loaded=Some(p.clone());
   }
   ui.label(format!("{} / {}",self.index+1,self.files.len()));
   if let Some(t)=&self.texture {let size=t.size_vec2();let scale=(220./size.x).min(160./size.y).min(3.);ui.image((t.id(),size*scale));}
   ui.text_edit_singleline(&mut self.label);
   if ui.button("Save label").clicked() && !self.label.trim().is_empty(){
    let result=(||->Result<(),String>{let meta=p.with_extension("json");let data=std::fs::read_to_string(&meta).map_err(|e|e.to_string())?;let mut v:serde_json::Value=serde_json::from_str(&data).map_err(|e|e.to_string())?;v["label"]=serde_json::json!(self.label.trim());v["reviewed"]=serde_json::json!(true);std::fs::write(meta,serde_json::to_vec_pretty(&v).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;Ok(())})();
    self.status=match result{Ok(())=>"Label saved".into(),Err(e)=>e};
   }
   ui.horizontal(|ui|{if ui.button("Previous").clicked(){self.index=self.index.saturating_sub(1);}if ui.button("Next").clicked(){self.index=(self.index+1).min(self.files.len()-1);}});
  });
 }
}
