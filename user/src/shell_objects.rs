//! Bounded native object pipelines; values remain typed until rendering.
use hkos_rt::*;
#[derive(Clone,PartialEq,Eq,PartialOrd,Ord)]
enum Value { Number(u64), Text(String), Bool(bool) }
impl Value { fn text(&self)->String { match self { Self::Number(n)=>format!("{}",n),Self::Text(s)=>s.clone(),Self::Bool(b)=>format!("{}",b) } } }
type Row=Vec<(String,Value)>;
fn get<'a>(r:&'a Row,k:&str)->Option<&'a Value>{r.iter().find(|(n,_)|n.eq_ignore_ascii_case(k)).map(|(_,v)|v)}
fn field(n:&str,v:Value)->(String,Value){(n.to_string(),v)}
pub const COMMANDS:&[&str]=&["objecthelp","get-hkosinfo","where-object","select-object","sort-object","measure-object","format-table","format-list","convertto-json"];
fn split(line:&str)->Result<Vec<&str>, &'static str>{let mut q=None;let mut start=0;let mut out=Vec::new();for(i,c)in line.char_indices(){if c=='\''||c=='"'{if q==Some(c){q=None}else if q.is_none(){q=Some(c)}}else if c=='|'&&q.is_none(){out.push(line[start..i].trim());start=i+1;}}if q.is_some(){return Err("unclosed quote")}out.push(line[start..].trim());if out.len()>16||out.iter().any(|s|s.is_empty()){return Err("invalid pipeline length")}Ok(out)}
fn json(s:&str)->String{let mut o=String::from("\"");for c in s.chars(){match c{'"'=>o.push_str("\\\""),'\\'=>o.push_str("\\\\"),c if c<' '=>o.push_str(&format!("\\u{:04x}",c as u32)),c=>o.push(c)}}o.push('"');o}
fn run(parts:Vec<&str>,cwd:&str)->Result<(), &'static str>{
 let a=super::operands(parts[0]).ok_or("invalid source")?;let mut rows:Vec<Row>=Vec::new();
 match a[0].to_ascii_lowercase().as_str(){
 "get-hkosinfo" if a.len()==1=>{let s=sysinfo();rows.push(vec![field("CPUs",Value::Number(s.cpus as u64)),field("Processes",Value::Number(s.processes as u64)),field("FreePages",Value::Number(s.free_pages as u64)),field("TotalPages",Value::Number(s.total_pages as u64)),field("UptimeMs",Value::Number(s.uptime_ms as u64))]);},
 "get-childitem" if a.len()<=2=>{let path=if a.len()==2{super::resolve(cwd,&a[1])}else{cwd.to_string()};let data=readdir(&path).map_err(|_|"directory read failed")?;for l in data.lines(){let(n,s)=l.split_once('\t').ok_or("invalid directory record")?;if rows.len()>=4096{return Err("row limit exceeded")}let dir=n.ends_with('/');let size=if dir{0}else{s.trim().parse::<u64>().map_err(|_|"invalid file size")?};rows.push(vec![field("Name",Value::Text(n.trim_end_matches('/').to_string())),field("Length",Value::Number(size)),field("PSIsContainer",Value::Bool(dir))]);}},
 _=>return Err("unsupported object source")}
 let mut render="format-table";
 for (i,p) in parts.iter().enumerate().skip(1){let a=super::operands(p).ok_or("invalid arguments")?;let cmd=a[0].to_ascii_lowercase();match cmd.as_str(){
 "where-object" if a.len()==4=>{let k=&a[1];let op=a[2].to_ascii_lowercase();if !matches!(op.as_str(),"-eq"|"-ne"|"-gt"|"-ge"|"-lt"|"-le"){return Err("unsupported comparison")}for r in &rows{let v=get(r,k).ok_or("unknown property")?;if matches!(v,Value::Number(_))&&a[3].parse::<u64>().is_err(){return Err("numeric value required")}if matches!(v,Value::Bool(_))&&!matches!(a[3].to_ascii_lowercase().as_str(),"true"|"false"|"$true"|"$false"){return Err("boolean required")}}
 rows.retain(|r|{let v=get(r,k).unwrap();let rhs=match v{Value::Number(_)=>Value::Number(a[3].parse().unwrap()),Value::Bool(_)=>Value::Bool(a[3].trim_start_matches('$').eq_ignore_ascii_case("true")),Value::Text(_)=>Value::Text(a[3].to_ascii_lowercase())};let lhs=match v{Value::Text(s)=>Value::Text(s.to_ascii_lowercase()),_=>v.clone()};match op.as_str(){"-eq"=>lhs==rhs,"-ne"=>lhs!=rhs,"-gt"=>lhs>rhs,"-ge"=>lhs>=rhs,"-lt"=>lhs<rhs,_=>lhs<=rhs}});},
 "select-object" if a.len()==2=>{let keys:Vec<&str>=a[1].split(',').collect();if keys.len()>16||keys.iter().any(|k|k.is_empty()){return Err("invalid properties")}for r in &mut rows{let mut next=Vec::new();for k in &keys{next.push(field(k,get(r,k).ok_or("unknown property")?.clone()));}*r=next;}},
 "sort-object" if a.len()==2||(a.len()==3&&a[2].eq_ignore_ascii_case("-descending"))=>{if rows.iter().any(|r|get(r,&a[1]).is_none()){return Err("unknown property")}rows.sort_by(|x,y|get(x,&a[1]).cmp(&get(y,&a[1])));if a.len()==3{rows.reverse();}},
 "measure-object" if a.len()==1=>{rows=vec![vec![field("Count",Value::Number(rows.len() as u64))]];},
 "format-table"|"format-list"|"convertto-json" if a.len()==1&&i+1==parts.len()=>{render=match cmd.as_str(){"format-list"=>"format-list","convertto-json"=>"convertto-json",_=>"format-table"};},
 _=>return Err("unsupported object stage or arguments")}}
 if render=="convertto-json"{print!("[");for(i,r)in rows.iter().enumerate(){if i>0{print!(",")}print!("{{");for(j,(k,v))in r.iter().enumerate(){if j>0{print!(",")}let value=match v{Value::Text(s)=>json(s),_=>v.text()};print!("{}:{}",json(k),value);}print!("}}");}println!("]");}else if render=="format-list"{for r in &rows{for(k,v)in r{println!("{}: {}",k,v.text());}println!("");}}else{if let Some(r)=rows.first(){for(k,_)in r{print!("{}\t",k);}println!("");}for r in &rows{for(_,v)in r{print!("{}\t",v.text());}println!("");}}Ok(())
}
pub fn execute(line:&str,cwd:&str)->Option<i32>{let cmd=line.split(|c:char|c.is_whitespace()||c=='|').next()?.to_ascii_lowercase();if cmd=="objecthelp"{println!("Get-HkosInfo | Format-List\nGet-ChildItem [path] | Where-Object Length -gt 0 | Sort-Object Length -Descending | Select-Object Name,Length | ConvertTo-Json\nMeasure-Object counts rows. Format-Table is default. No script blocks or redirection.");return Some(0)}if cmd!="get-hkosinfo"&&!(cmd=="get-childitem"&&line.contains('|')){return None}let result=split(line).and_then(|p|run(p,cwd));Some(match result{Ok(())=>0,Err(e)=>{println!("object pipeline: {}",e);2}})}
