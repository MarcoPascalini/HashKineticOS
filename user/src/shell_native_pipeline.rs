//! Explicit native executable pipelines, using kernel pipe capabilities.
use hkos_rt::*;
enum Redirect { File(usize, String, u64), Merge(usize, usize) }
struct Stage { path: String, args: String, redirects: Vec<Redirect> }
fn parse(line: &str, cwd: &str) -> Result<Vec<Stage>, &'static str> {
    parse_path(line,cwd,None)
}
fn parse_path(line:&str,cwd:&str,search:Option<&str>)->Result<Vec<Stage>, &'static str>{
    let mut parts = Vec::new(); let mut start = 0; let mut quote = None;
    let mut escaped=false;
    for (i,c) in line.char_indices() {
        if escaped {escaped=false;continue;}
        if c=='\\' && quote!=Some('\'') {escaped=true;continue;}
        if c=='\'' || c=='"' { if quote==Some(c) {quote=None;} else if quote.is_none(){quote=Some(c);} continue; }
        if quote.is_none() && c=='|' {parts.push(line[start..i].trim()); start=i+1;}
    }
    if escaped {return Err("unfinished escape");}
    if quote.is_some(){return Err("unclosed quote");}
    parts.push(line[start..].trim());
    if parts.len()>16 {return Err("too many stages");}
    let mut stages=Vec::new();
    for part in parts {
        let mut command=String::new(); let mut redirects=Vec::new();
        let mut i=0; let mut q=None;
        while i<part.len() {
            let c=part[i..].chars().next().ok_or("invalid character")?;
            if c=='\\' && q!=Some('\'') {
                let n=part[i+1..].chars().next().ok_or("unfinished escape")?;
                if n!='\n' {command.push(c);command.push(n);}
                i+=1+n.len_utf8();continue;
            }
            if c=='\'' || c=='"' {if q==Some(c){q=None;}else if q.is_none(){q=Some(c);} }
            if q.is_none() {
                let tail=&part[i..];
                let boundary=i==0 || part[..i].chars().last().is_some_and(char::is_whitespace);
                let op=if boundary && tail.starts_with("2>&1") {Some((2,4,0,true))}
                    else if boundary && tail.starts_with("2>>") {Some((2,3,O_WRITE|O_CREATE|O_APPEND,false))}
                    else if boundary && tail.starts_with("2>") {Some((2,2,O_WRITE|O_CREATE|O_TRUNC,false))}
                    else if tail.starts_with(">>") {Some((1,2,O_WRITE|O_CREATE|O_APPEND,false))}
                    else if c=='>' {Some((1,1,O_WRITE|O_CREATE|O_TRUNC,false))}
                    else if c=='<' {Some((0,1,0,false))} else {None};
                if let Some((fd,n,flags,merge))=op {
                    i+=n;
                    if merge {if i<part.len() && !part[i..].chars().next().unwrap().is_whitespace() && !part[i..].starts_with('>') && !part[i..].starts_with('<'){return Err("invalid descriptor merge");} redirects.push(Redirect::Merge(fd,1));}
                    else {
                        let rest=part[i..].trim_start(); i=part.len()-rest.len();
                        let mut name=String::new(); let mut fq=None;
                        while i<part.len(){let ch=part[i..].chars().next().unwrap();
                            if ch=='\\' && fq!=Some('\'') {
                                let n=part[i+1..].chars().next().ok_or("unfinished redirection escape")?;
                                if fq==Some('"') && !matches!(n,'$'|'`'|'"'|'\\'|'\n') {name.push(ch);}
                                if n!='\n' {name.push(n);}
                                i+=1+n.len_utf8();continue;
                            }
                            if ch=='\'' || ch=='"' {if fq==Some(ch){fq=None;i+=ch.len_utf8();continue;}else if fq.is_none(){fq=Some(ch);i+=ch.len_utf8();continue;}}
                            if fq.is_none() && (ch.is_whitespace() || matches!(ch,'<'|'>'|'&'|';')){break;}
                            name.push(ch);i+=ch.len_utf8();
                        }
                        if fq.is_some() || name.is_empty(){return Err("invalid redirection target");}
                        redirects.push(Redirect::File(fd,super::resolve(cwd,&name),flags));
                    }
                    command.push(' '); if redirects.len()>32{return Err("too many redirections");} continue;
                }
                if matches!(c,'&'|';'){return Err("unsupported operator in nativepipe");}
            }
            command.push(c);i+=c.len_utf8();
        }
        let part=command.trim();
        let (prog,args)=if part.starts_with('"') || part.starts_with('\'') {let q=part.chars().next().unwrap();let s=&part[1..];let end=s.find(q).ok_or("unclosed path")?; (&s[..end],s[end+1..].trim())} else {let end=part.find(char::is_whitespace).unwrap_or(part.len()); (&part[..end],part[end..].trim())};
        if prog.is_empty() || args.len()>4000 {return Err("invalid stage");}
        // Stateless built-ins execute in separate native processes in pipelines.
        let (prog, args_owned)=match prog {
            "echo"|"true"|"false"|":"|"cat"|"pwd"|"cd" => {
                let mut a=format!("{} {}",prog,args);
                if prog=="pwd" {if !args.is_empty(){return Err("pwd: unsupported arguments");} a=format!("pwd {}",cwd);}
                if matches!(prog,"cat"|"cd") {a=format!("{} {} {}",prog,quote_word(cwd),args);}
                ("posixstage",Some(a))
            }, _=>(prog,None)
        };
        let args=args_owned.as_deref().unwrap_or(args);
        let path=if args_owned.is_some() {vec![String::from("/bin/posixstage")]} else {super::posix_candidates(prog,cwd,search)}.into_iter().find(|p|stat(p).is_ok()).ok_or("executable not found")?;
        stages.push(Stage{path,args:args.to_string(),redirects});
    }
    Ok(stages)
}
// Recognize only an unquoted, standalone trailing background operator.
// Descriptor merges and logical AND are not background operators.
pub fn background_suffix(line: &str) -> Option<&str> {
    let line = line.trim_end();
    let prefix = line.strip_suffix('&')?;
    if prefix.ends_with('&') || prefix.ends_with('>') || prefix.ends_with('<') { return None; }
    let mut quote = None; let mut escaped=false;
    for c in prefix.chars() {
        if escaped {escaped=false;continue;}
        if c=='\\' && quote!=Some('\'') {escaped=true;continue;}
        if matches!(c, '\'' | '"') {
            if quote == Some(c) { quote = None; }
            else if quote.is_none() { quote = Some(c); }
        }
    }
    if escaped {return None;}
    if quote.is_some() || prefix.trim().is_empty() { None } else { Some(prefix.trim_end()) }
}

pub fn suffix_test() -> i32 {
    let cases = [("groupchild short &", Some("groupchild short")),
        ("groupchild short&", Some("groupchild short")),
        ("echo 'a&'", None), ("echo \"a&\"", None),
        ("echo x \\&", None), ("echo x \\\\&", Some("echo x \\\\")), ("echo x &&", None), ("echo x 2>&", None), ("&", None)];
    for (input, expected) in cases.iter().copied() {
        if background_suffix(input) != expected { println!("FAIL suffix: {}", input); return 1; }
    }
    // Resolve real installed executable, but do not spawn or open files.
    let parsed=parse("groupchild short \\| literal > escaped\\ name", "/home/user");
    match parsed {
        Ok(stages) if stages.len()==1 && stages[0].args=="short \\| literal" && matches!(stages[0].redirects.as_slice(), [Redirect::File(1,path, _)] if path=="/home/user/escaped name") => {},
        _ => {println!("FAIL native escaped operator parsing");return 1;}
    }
    println!("PASS background suffix: {} cases", cases.len()); 0
}

struct Files(Vec<u64>);
impl Drop for Files {fn drop(&mut self){for h in self.0.drain(..){let _=close(h);}}}
struct Pipes(Vec<(u64,u64)>);
impl Drop for Pipes {fn drop(&mut self){for (r,w) in self.0.drain(..){let _=close(r);let _=close(w);}}}
struct Group(u64);
impl Drop for Group { fn drop(&mut self) { if self.0 != 0 { match release_pipeline_group(self.0) { Ok(n) if n > 0 => println!("nativepipe: cleanup requested for {} remaining group members", n), Err(e) => println!("nativepipe: group release: {}", errname(e)), _ => {} } } } }
struct Foreground;
impl Drop for Foreground { fn drop(&mut self) { let _ = release_native_foreground(); } }
struct Raw;
impl Drop for Raw {fn drop(&mut self){let _=raw_input(true);}}
pub struct Job { group: Group, children: Vec<u64>, codes: Vec<Option<i32>>, label: String, stopped: bool, reported: bool }
pub struct Jobs { entries: Vec<Job> }
impl Jobs {
    pub fn new() -> Self { Self { entries: Vec::new() } }
    pub fn refresh(&mut self) {
        for j in &mut self.entries { for (i,&pid) in j.children.iter().enumerate() {
            if j.codes[i].is_none() { match wait_poll(pid) { Ok(Some(c)) => j.codes[i]=Some(c as i32), Err(_) => j.codes[i]=Some(125), _=>{} } }
        }
            // Desktop controls can change the kernel policy independently of this shell.
            if j.codes.iter().any(Option::is_none) {
                if let Ok(snapshot) = pipeline_stop_snapshot(j.group.0) {
                    j.stopped = snapshot >> 62 != 0;
                }
            } else { j.stopped = false; }
            if j.codes.iter().all(Option::is_some) && !j.reported {
                println!("[{}] Done {}", j.group.0, j.label);
                j.reported = true;
            }
        }
    }
    pub fn list(&mut self) -> i32 {
        self.refresh();
        for j in &self.entries { println!("[{}] {} {}",j.group.0,if j.codes.iter().all(Option::is_some){"Done"}else if j.stopped{"Stop requested"}else{"Running"},j.label); }
        0
    }
    /// Snapshot of tracked stages and kernel-reported active group members.
    pub fn inspect(&mut self, arg: &str) -> i32 {
        self.refresh();
        let id = match arg.trim().trim_start_matches('%').parse::<u64>() {
            Ok(n) => n, Err(_) => { println!("usage: jobinfo %GROUP"); return 2; }
        };
        let Some(j) = self.entries.iter().find(|j| j.group.0 == id) else {
            println!("job not found"); return 1;
        };
        println!("Group {}: {}", id, j.label);
        println!("Last observed suspension request: {} (not scheduler acknowledgement)", j.stopped);
        match pipeline_group_active(id) {
            Ok(n) => println!("Kernel active members: {}", n),
            Err(e) => println!("Kernel membership unavailable: {}", errname(e)),
        }
        match pipeline_stop_snapshot(id) {
            Ok(v) => { let live = v & 0x7fff_ffff; let ack = (v >> 31) & 0x7fff_ffff; println!("Native stop checkpoints: {}/{} (requested: {})", ack, live, v >> 62 != 0); },
            Err(e) => println!("Stop snapshot unavailable: {}", errname(e)),
        }
        match pipeline_park_snapshot(id) {
            Ok(v) => println!("Native checkpoint waits parked off CPU: {}/{} (requested: {}; snapshot only)", (v >> 31) & 0x7fff_ffff, v & 0x7fff_ffff, v >> 62 != 0),
            Err(e) => println!("Park snapshot unavailable: {}", errname(e)),
        }
        for (i, (&pid, code)) in j.children.iter().zip(j.codes.iter()).enumerate() {
            match code {
                Some(c) => println!("Stage {} PID {}: exit {}", i+1, pid, c),
                None => println!("Stage {} PID {}: exit pending", i+1, pid),
            }
        }
        0
    }
    pub fn control(&mut self, arg: &str, sig: u32) -> i32 {
        self.refresh();
        let id=match arg.trim().trim_start_matches('%').parse::<u64>() {Ok(n)=>n,Err(_)=>{println!("usage: bg/hold/jobkill %GROUP");return 2;}};
        let Some(j)=self.entries.iter_mut().find(|j|j.group.0==id && j.codes.iter().any(Option::is_none)) else {println!("job not active");return 1;};
        match signal_pipeline_group(id,sig) {Ok(n) if n>0=>{if sig==19 || sig==18 || sig==9 {j.stopped=sig==19;}0},_=>{println!("job signal failed");1}}
    }
    pub fn wait_job(&mut self, arg: &str, statuses: &mut Vec<i32>, pipefail: bool, timeout: u64) -> i32 {
        let id=match arg.trim().trim_start_matches('%').parse::<u64>() {Ok(n)=>n,Err(_)=>{println!("usage: jobwait %GROUP");return 2;}};
        let generation=match claim_native_foreground(){Ok(g)=>g,Err(e)=>{println!("jobwait: {}",errname(e));return 1;}};
        let _foreground=Foreground;
        let start=sysinfo().uptime_ms;
        loop {
            if native_interrupt_generation().map_or(true, |g|g!=generation) {println!("jobwait: interrupted; job retained");return 130;}
            self.refresh();
            let Some(idx)=self.entries.iter().position(|j|j.group.0==id) else {println!("job not found");return 1;};
            if self.entries[idx].codes.iter().all(Option::is_some) {
                let j=self.entries.remove(idx);
                statuses.clear(); statuses.extend(j.codes.iter().map(|c|c.unwrap_or(125)));
                return if pipefail {statuses.iter().rev().copied().find(|&c|c!=0).unwrap_or(0)} else {statuses.last().copied().unwrap_or(0)};
            }
            if self.entries[idx].stopped {println!("jobwait: stopped; resume with bg");return 1;}
            if timeout!=0 && sysinfo().uptime_ms.saturating_sub(start)>=timeout {println!("jobwait: deadline reached; job retained");return 124;}
            sleep_ms(10);
        }
    }
    /// Remove only completed records; active groups are never discarded here.
    pub fn clear_completed(&mut self) -> i32 {
        self.refresh();
        let before = self.entries.len();
        self.entries.retain(|j| !j.codes.iter().all(Option::is_some));
        println!("jobs: cleared {} completed records", before - self.entries.len());
        0
    }
    pub fn foreground(&mut self,arg:&str,statuses:&mut Vec<i32>,pipefail:bool,timeout:u64)->i32 {
        self.refresh();
        let id=match arg.trim().trim_start_matches('%').parse::<u64>() {Ok(n)=>n,Err(_)=>{println!("usage: fg %GROUP");return 2;}};
        let Some(idx)=self.entries.iter().position(|j|j.group.0==id) else {println!("job not found");return 1;};
        let generation=match claim_native_foreground(){Ok(g)=>g,Err(e)=>{println!("fg: {}",errname(e));return 1;}};
        let _foreground=Foreground; let _=raw_input(false); let _raw=Raw;
        if self.entries[idx].codes.iter().any(Option::is_none) {
            if let Err(e)=bind_native_group(id) {println!("fg: console binding: {}",errname(e));return 1;}
        }
        if self.entries[idx].codes.iter().any(Option::is_none) {
            // Resume even if the cached state was stale after a desktop Hold.
            if signal_pipeline_group(id,18).is_err() {println!("fg: resume failed");return 1;}
        }
        let mut j=self.entries.remove(idx);
        let indices:Vec<usize>=j.codes.iter().enumerate().filter_map(|(i,c)|if c.is_none(){Some(i)}else{None}).collect();
        let pending:Vec<u64>=indices.iter().map(|&i|j.children[i]).collect();
        let mut result=Vec::new(); let mut partial=Vec::new();
        let outcome=collect_inner(&pending,&mut result,timeout,Some(generation),id,Some(&mut partial));
        for (i,c) in indices.into_iter().zip(partial){j.codes[i]=c;}
        if outcome==148 { j.stopped=true; self.entries.push(j); println!("[{}] Stop requested",id); return 148; }
        statuses.clear(); statuses.extend(j.codes.iter().map(|c|c.unwrap_or(125)));
        if outcome!=0 {outcome} else if pipefail {statuses.iter().rev().copied().find(|&c|c!=0).unwrap_or(0)} else {statuses.last().copied().unwrap_or(0)}
    }
}
pub fn run(line:&str,cwd:&str, statuses:&mut Vec<i32>, pipefail:bool, timeout_ms:u64, background:Option<&mut Jobs>, foreground_jobs:Option<&mut Jobs>)->i32 {
    run_with_input(line,cwd,statuses,pipefail,timeout_ms,background,foreground_jobs,false)
}
pub fn run_with_input(line:&str,cwd:&str, statuses:&mut Vec<i32>, pipefail:bool, timeout_ms:u64, background:Option<&mut Jobs>, foreground_jobs:Option<&mut Jobs>, interactive:bool)->i32 {
    run_path(line,cwd,statuses,pipefail,timeout_ms,background,foreground_jobs,interactive,None)
}
pub fn run_path(line:&str,cwd:&str,statuses:&mut Vec<i32>,pipefail:bool,timeout_ms:u64,background:Option<&mut Jobs>,foreground_jobs:Option<&mut Jobs>,interactive:bool,search:Option<&str>)->i32 {
    let is_bg=background.is_some();
    if background.as_ref().is_some_and(|j|j.entries.len()>=32){println!("nativebg: job limit reached; collect completed jobs with jobwait or jobclear");return 1;}
    if !is_bg { statuses.clear(); }
    let stages=match parse_path(line,cwd,search){Ok(s)=>s,Err(e)=>{println!("nativepipe: {}",e);return if e=="executable not found" {127}else{2};}};
    let mut pipes=Pipes(Vec::new());
    for _ in 1..stages.len(){match pipe_create(){Ok(p)=>pipes.0.push(p),Err(e)=>{println!("nativepipe: pipe: {}",errname(e));return 1;}}}
    let interrupt=if is_bg {None} else {match claim_native_foreground(){Ok(g)=>Some(g),Err(e)=>{println!("nativepipe: foreground: {}",errname(e));return 1;}}};
    let _foreground=if is_bg {None}else{Some(Foreground)};
    let _raw=if is_bg {None}else{let _=raw_input(false);Some(Raw)};
    let mut eof=Files(Vec::new());
    if is_bg && !interactive { match pipe_create(){Ok((r,w))=>{eof.0.push(r);if close(w).is_err(){return 1;}},Err(e)=>{println!("nativebg: {}",errname(e));return 1;}} }
    let mut children=Vec::new();
    let mut group_guard=Group(0);
    let mut group=0;
    for (i,s) in stages.iter().enumerate(){
        if interrupt.is_some_and(|g| native_interrupt_generation().ok().is_some_and(|n| n!=g)) {
            drop(pipes);
            if group!=0 { let _=signal_pipeline_group(group,9); }
            for &pid in &children { let _=kill(pid); }
            let _=collect(&children,statuses,5000,None,group);
            println!("nativepipe: interrupted during startup"); return 130;
        }
        let input=if i==0{if is_bg && !interactive{eof.0[0]}else{0}}else{pipes.0[i-1].0};
        let output=if i+1==stages.len(){1}else{pipes.0[i].1};
        let mut ids=[input,output,2]; let mut files=Files(Vec::new());
        let mut launching=false;
        let result=(|| {
            for r in &s.redirects {match r {
                Redirect::File(fd,path,flags)=>{let h=open(path,*flags)?;files.0.push(h);ids[*fd]=h;},
                Redirect::Merge(dst,src)=>ids[*dst]=ids[*src],
            }}
            launching=true;
            spawn_pipeline_member(&s.path,&s.args,ids,group)
        })();
        drop(files);
        match result {
            Ok(pid)=>{if group==0 {group=pid;group_guard.0=pid;} children.push(pid);},
            Err(e)=>{drop(pipes);if group!=0 {let _=signal_pipeline_group(group,9);}for &pid in &children{let _=kill(pid);}let _=collect(&children, statuses, 5000, None, group);println!("nativepipe: {}: {}",s.path,errname(e));return if launching {126}else{1};}
        }
    }
    drop(pipes);
    if let Some(jobs)=background {
        let codes=vec![None;children.len()];
        jobs.entries.push(Job{group:group_guard,children,codes,label:line.to_string(),stopped:false, reported:false});
        println!("[{}] Running",group);return 0;
    }
    let mut partial=Vec::new();
    let can_suspend=foreground_jobs.as_ref().is_some_and(|j|j.entries.len()<32);
    let outcome=collect_inner(&children,statuses,timeout_ms,interrupt,group,if can_suspend {Some(&mut partial)}else{None});
    if outcome==148 {
        if let Some(jobs)=foreground_jobs {
            jobs.entries.push(Job{group:group_guard,children,codes:partial,label:line.to_string(),stopped:true,reported:false});
            statuses.clear(); println!("[{}] Stop requested",group); return 148;
        }
    }
    if outcome!=0 {outcome} else if pipefail {statuses.iter().rev().copied().find(|&c|c!=0).unwrap_or(0)} else {statuses.last().copied().unwrap_or(0)}
}
// Poll every child, not only the first stage. Bound cleanup after termination.
fn collect(children:&[u64], statuses:&mut Vec<i32>, timeout_ms:u64, interrupt:Option<u64>, group:u64)->i32 {
    collect_inner(children,statuses,timeout_ms,interrupt,group,None)
}
fn collect_inner(children:&[u64], statuses:&mut Vec<i32>, timeout_ms:u64, interrupt:Option<u64>, group:u64, mut partial:Option<&mut Vec<Option<i32>>>)->i32 {
    statuses.clear(); statuses.resize(children.len(),125);
    let mut pending=vec![true;children.len()];
    let start=sysinfo().uptime_ms;
    let mut cancelled=None; let mut failed=false; let mut reason=0; let mut forced=false;
    loop {
        for (i,&pid) in children.iter().enumerate() {
            if !pending[i] {continue;}
            match wait_poll(pid) {
                Ok(Some(code))=>{statuses[i]=code as i32;pending[i]=false;},
                Ok(None)=>{},
                Err(e)=>{println!("nativepipe: wait {}: {}",pid,errname(e));failed=true;pending[i]=false;},
            }
        }
        if failed && cancelled.is_none() {
            let _=signal_pipeline_group(group,9);
            for (i,&pid) in children.iter().enumerate(){if pending[i]{let _=kill(pid);}}
            cancelled=Some(sysinfo().uptime_ms); reason=125; forced=true;
        }
        let now=sysinfo().uptime_ms;
        if cancelled.is_none() && interrupt.is_some_and(|g| native_interrupt_generation().ok().is_some_and(|n| n!=g)) {
            println!("nativepipe: interrupted; sending group SIGINT");
            let _=signal_pipeline_group(group,2);
            for (i,&pid) in children.iter().enumerate(){if pending[i]{let _=signal(pid,SIGINT);}}
            cancelled=Some(now); reason=130;
        }
        if !pending.iter().any(|&v|v) {break;}
        if cancelled.is_none() && interrupt.is_some() && take_native_suspend().ok()==Some(1) {
            if let Some(out)=partial.as_deref_mut() {
                if signal_pipeline_group(group,19).is_ok_and(|n|n>0) {
                    out.clear(); out.extend(pending.iter().enumerate().map(|(i,&p)|if p{None}else{Some(statuses[i])}));
                    return 148;
                }
                println!("nativepipe: suspension request failed");
            } else { println!("nativepipe: suspension unavailable (job table full or non-job wait)"); }
        }
        if cancelled.is_none() && timeout_ms!=0 && now.saturating_sub(start)>=timeout_ms {
            println!("nativepipe: timeout; terminating pipeline group");
            let _=signal_pipeline_group(group,9);
            for (i,&pid) in children.iter().enumerate(){if pending[i]{let _=kill(pid);}}
            cancelled=Some(now); reason=124; forced=true;
        }
        if let Some(t)=cancelled {
            if !forced && now.saturating_sub(t)>=500 {
                let _=signal_pipeline_group(group,9);
                for (i,&pid) in children.iter().enumerate(){if pending[i]{let _=kill(pid);}}
                forced=true;
            }
            if now.saturating_sub(t)>=5000 {println!("nativepipe: cleanup incomplete; inspect ps");break;}}
        sleep_ms(10);
    }
    if let Some(out)=partial { out.clear(); out.extend(statuses.iter().copied().map(Some)); }
    if cancelled.is_some() || failed {
        // Repeat group termination to catch descendants registered during the first sweep.
        // Bounded best effort: this is not an atomic group shutdown barrier.
        for _ in 0..5 {
            if group != 0 { let _=signal_pipeline_group(group,9); }
            sleep_ms(10);
        }
        if cancelled.is_some(){reason}else{125}
    }else{0}
}

/// Exercise endpoint closure and handle reuse without creating files.
pub fn lifecycle_test() -> i32 {
    for _ in 0..128 {
        let (r,w)=match pipe_create(){Ok(p)=>p,Err(e)=>{println!("FAIL pipe allocation: {}",errname(e));return 1;}};
        let closed=close(r);
        let result=if closed.is_ok(){write(w,b"x")}else{Err(-5)};
        let cleanup=close(w);
        if result != Err(-32) || cleanup.is_err(){println!("FAIL broken pipe: {:?}",result);return 1;}
        let (r,w)=match pipe_create(){Ok(p)=>p,Err(_)=>return 1};
        let closed=close(w);
        let mut b=[0u8;1];
        let result=if closed.is_ok(){read(r,&mut b)}else{Err(-5)};
        let cleanup=close(r);
        if result != Ok(0) || cleanup.is_err(){println!("FAIL EOF: {:?}",result);return 1;}
    }
    println!("PASS 128 broken-pipe and EOF cycles");
    0
}

/// Exercise registry lookup after the leader has exited and been reaped.
pub fn group_test() -> i32 {
    let mut group = Group(0);
    let leader = match spawn_pipeline_member("/bin/groupchild", "exit", [0,1,2], 0) {
        Ok(pid) => { group.0 = pid; pid }, Err(e) => { println!("grouptest: spawn: {}", errname(e)); return 1; }
    };
    let start = sysinfo().uptime_ms;
    loop {
        match wait_poll(leader) {
            Ok(Some(0)) => break,
            Ok(None) if sysinfo().uptime_ms.saturating_sub(start) < 5000 => sleep_ms(10),
            _ => { let _ = signal_pipeline_group(group.0,9); let _ = kill(leader); println!("grouptest: leader wait failed"); return 1; }
        }
    }
    let child = match spawn_pipeline_member("/bin/groupchild", "descendant", [0,1,2], group.0) {
        Ok(pid) => pid, Err(e) => { println!("grouptest: join after leader exit: {}", errname(e)); return 1; }
    };
    let start = sysinfo().uptime_ms;
    loop {
        if pipeline_group_active(group.0).is_ok_and(|n| n >= 2) { break; }
        if sysinfo().uptime_ms.saturating_sub(start) >= 3000 {
            let _ = signal_pipeline_group(group.0,9);
            let _ = collect(&[child], &mut Vec::new(), 5000, None, group.0);
            println!("grouptest: descendant not observed"); return 1;
        }
        sleep_ms(10);
    }
    let delivered = signal_pipeline_group(group.0,9).unwrap_or(0);
    let mut statuses = Vec::new();
    let result = collect(&[child], &mut statuses, 5000, None, group.0);
    if delivered == 0 || result != 0 { println!("grouptest: cancellation failed"); return 1; }
    let start = sysinfo().uptime_ms;
    loop {
        match pipeline_group_active(group.0) {
            Ok(0) => break,
            Ok(_) if sysinfo().uptime_ms.saturating_sub(start) < 5000 => {
                let _ = signal_pipeline_group(group.0,9); sleep_ms(10);
            },
            _ => { println!("grouptest: group threads remain or query failed"); return 1; }
        }
    }
    println!("grouptest: leader reaped, descendant observed, zero active members; signals delivered: {}", delivered);
    0
}

/// Verify a stopped native child cannot return to user mode until resumed.
pub fn stop_test() -> i32 {
    let mut group = Group(0);
    let pid = match spawn_pipeline_member("/bin/groupchild", "short", [0,1,2], 0) {
        Ok(pid) => { group.0 = pid; pid }, Err(e) => { println!("stoptest: spawn: {}", errname(e)); return 1; }
    };
    if signal_pipeline_group(group.0,19) != Ok(1) { println!("stoptest: stop failed"); return 1; }
    let late = match spawn_pipeline_member("/bin/groupchild", "exit", [0,1,2], group.0) {
        Ok(pid) => pid, Err(e) => { println!("stoptest: late join: {}", errname(e)); return 1; }
    };
    sleep_ms(700);
    if wait_poll(late) != Ok(None) { println!("stoptest: late member exited while stopped"); return 1; }
    if wait_poll(pid) != Ok(None) { println!("stoptest: child exited while stopped"); return 1; }
    match pipeline_stop_snapshot(group.0) {
        Ok(v) if v & 0x7fff_ffff == 2 && (v >> 31) & 0x7fff_ffff == 2 && v >> 62 == 1 => {},
        _ => { println!("stoptest: checkpoint acknowledgement missing"); return 1; }
    }
    if signal_pipeline_group(group.0,18) != Ok(2) { println!("stoptest: resume failed"); return 1; }
    let start = sysinfo().uptime_ms;
    loop {
        match wait_poll(pid) {
            Ok(Some(0)) => break,
            Ok(None) if sysinfo().uptime_ms.saturating_sub(start) < 3000 => sleep_ms(10),
            _ => { println!("stoptest: resume wait failed"); return 1; }
        }
    }
    loop {
        match wait_poll(late) {
            Ok(Some(0)) => { println!("PASS stoptest: original and late member held and resumed"); return 0; },
            Ok(None) if sysinfo().uptime_ms.saturating_sub(start) < 3000 => sleep_ms(10),
            _ => { println!("stoptest: late member resume wait failed"); return 1; }
        }
    }
}

/// Exercise retained completion, foreground collection and explicit reclamation.
pub fn job_test() -> i32 {
    let mut jobs = Jobs::new();
    let mut statuses = Vec::new();
    if run("/bin/groupchild exit", "/", &mut statuses, false, 5000, Some(&mut jobs), None) != 0 { return 1; }
    let id = jobs.entries[0].group.0;
    let arg = format!("%{}", id);
    let start = sysinfo().uptime_ms;
    loop {
        jobs.refresh();
        if jobs.entries[0].codes.iter().all(Option::is_some) { break; }
        if sysinfo().uptime_ms.saturating_sub(start) >= 5000 { return 1; }
        sleep_ms(10);
    }
    if jobs.list() != 0 || jobs.entries.len() != 1 { return 1; }
    if jobs.foreground(&arg, &mut statuses, false, 5000) != 0 || statuses.as_slice() != &[0] || !jobs.entries.is_empty() { return 1; }
    if run("/bin/groupchild exit", "/", &mut statuses, false, 5000, Some(&mut jobs), None) != 0 { return 1; }
    let start = sysinfo().uptime_ms;
    loop {
        jobs.refresh();
        if jobs.entries[0].codes.iter().all(Option::is_some) { break; }
        if sysinfo().uptime_ms.saturating_sub(start) >= 5000 { return 1; }
        sleep_ms(10);
    }
    if jobs.clear_completed() != 0 || !jobs.entries.is_empty() { return 1; }
    println!("PASS jobtest: retained results, foreground collection, reclamation");
    0
}

/// Exercise actual console syscalls in separate native process groups.
pub fn console_test() -> i32 {
    fn await_child(pid: u64) -> bool {
        let start = sysinfo().uptime_ms;
        loop {
            match wait_poll(pid) {
                Ok(Some(0)) => return true,
                Ok(None) if sysinfo().uptime_ms.saturating_sub(start) < 3000 => sleep_ms(10),
                other => { println!("consoletest: child {} result {:?}", pid, other); return false; }
            }
        }
    }
    {
        let mut group = Group(0);
        let pid = match spawn_pipeline_member("/bin/groupchild", "console-denied", [0,1,2], 0) {
            Ok(pid) => { group.0 = pid; pid }, Err(e) => { println!("consoletest: spawn {}", errname(e)); return 1; }
        };
        if !await_child(pid) { return 1; }
    }
    let _generation = match claim_native_foreground() { Ok(g) => g, Err(e) => { println!("consoletest: lease {}", errname(e)); return 1; } };
    let _foreground = Foreground;
    let _raw = Raw;
    let mut group = Group(0);
    let pid = match spawn_pipeline_member("/bin/groupchild", "console-allowed", [0,1,2], 0) {
        Ok(pid) => { group.0 = pid; pid }, Err(e) => { println!("consoletest: spawn {}", errname(e)); return 1; }
    };
    if !await_child(pid) { return 1; }
    println!("PASS consoletest: background read/mode denied; foreground mode allowed");
    0
}

/// Exercise repeated stop generations across three tasks in one native process.
pub fn thread_stop_test() -> i32 {
    let mut group = Group(0);
    let pid = match spawn_pipeline_member("/bin/groupchild", "threads", [0,1,2], 0) {
        Ok(pid) => { group.0 = pid; pid }, Err(_) => return 1,
    };
    let snapshot = |requested: bool, ack: u64, parked: bool| -> bool {
        let start = sysinfo().uptime_ms;
        loop {
            if let Ok(v) = if parked { pipeline_park_snapshot(pid) } else { pipeline_stop_snapshot(pid) } {
                if v & 0x7fff_ffff == 3 && (v >> 31) & 0x7fff_ffff == ack && (v >> 62 == 1) == requested { return true; }
            }
            if sysinfo().uptime_ms.saturating_sub(start) >= 1000 { return false; }
            sleep_ms(10);
        }
    };
    if !snapshot(false, 0, false) { println!("threadstoptest: three live tasks not observed"); return 1; }
    for _ in 0..2 {
        if signal_pipeline_group(pid,19) != Ok(1) || !snapshot(true,3,false) || !snapshot(true,3,true) || wait_poll(pid) != Ok(None) {
            println!("threadstoptest: stop acknowledgement failed"); return 1;
        }
        if signal_pipeline_group(pid,18) != Ok(1) || !snapshot(false,0,false) {
            println!("threadstoptest: resume snapshot failed"); return 1;
        }
    }
    let start = sysinfo().uptime_ms;
    loop {
        match wait_poll(pid) {
            Ok(Some(0)) => { println!("PASS threadstoptest: three tasks parked, two stop generations"); return 0; },
            Ok(None) if sysinfo().uptime_ms.saturating_sub(start) < 6000 => sleep_ms(10),
            _ => { println!("threadstoptest: completion failed"); return 1; }
        }
    }
}

/// Regression: terminate a parked group, reap its leader, and reject late admission.
pub fn parked_kill_test() -> i32 {
    let mut group = Group(0);
    let pid = match spawn_pipeline_member("/bin/groupchild", "threads", [0,1,2], 0) {
        Ok(p) => { group.0 = p; p }, Err(_) => return 1,
    };
    let start = sysinfo().uptime_ms;
    loop {
        if pipeline_park_snapshot(pid).is_ok_and(|v| v & 0x7fff_ffff == 3) { break; }
        if sysinfo().uptime_ms.saturating_sub(start) >= 1000 { println!("FAIL parkedkilltest: admission"); return 1; }
        sleep_ms(10);
    }
    if signal_pipeline_group(pid,19) != Ok(1) { return 1; }
    let start = sysinfo().uptime_ms;
    loop {
        if pipeline_park_snapshot(pid).is_ok_and(|v| v >> 62 == 1 && v & 0x7fff_ffff == 3 && (v >> 31) & 0x7fff_ffff == 3) { break; }
        if sysinfo().uptime_ms.saturating_sub(start) >= 2000 { println!("FAIL parkedkilltest: parking"); return 1; }
        sleep_ms(10);
    }
    if wait_poll(pid) != Ok(None) || !signal_pipeline_group(pid,9).is_ok_and(|n| n > 0) { return 1; }
    if let Ok(late) = spawn_pipeline_member("/bin/groupchild", "exit", [0,1,2], pid) {
        let _ = kill(late);
        println!("FAIL parkedkilltest: closed group admitted child"); return 1;
    }
    let start = sysinfo().uptime_ms;
    let mut reaped = false;
    loop {
        if !reaped { match wait_poll(pid) { Ok(Some(code)) if code != 0 => reaped = true, Ok(None) => {}, _ => return 1 } }
        if reaped && pipeline_group_active(pid) == Ok(0) { println!("PASS parkedkilltest: parked group terminated and admission closed"); return 0; }
        if sysinfo().uptime_ms.saturating_sub(start) >= 5000 { println!("FAIL parkedkilltest: cleanup timeout"); return 1; }
        sleep_ms(10);
    }
}

/// Verify that a different process owner cannot control or join our group.
pub fn group_auth_test() -> i32 {
    let mut target = Group(0);
    let mut probe = Group(0);
    let pid = match spawn_pipeline_member("/bin/groupchild", "sleep", [0,1,2], 0) {
        Ok(p) => { target.0 = p; p }, Err(_) => return 1,
    };
    let args = format!("foreign-group {}", pid);
    let child = match spawn_pipeline_member("/bin/groupchild", &args, [0,1,2], 0) {
        Ok(p) => { probe.0 = p; p }, Err(_) => return 1,
    };
    let start = sysinfo().uptime_ms;
    loop {
        match wait_poll(child) {
            Ok(Some(0)) => break,
            Ok(None) if sysinfo().uptime_ms.saturating_sub(start) < 3000 => sleep_ms(10),
            other => { println!("FAIL groupauthtest: probe {:?}", other); return 1; }
        }
    }
    if wait_poll(pid) != Ok(None) || pipeline_group_active(pid) != Ok(1) {
        println!("FAIL groupauthtest: target changed"); return 1;
    }
    if !pipeline_stop_snapshot(pid).is_ok_and(|v| v >> 62 == 0) {
        println!("FAIL groupauthtest: target suspension state"); return 1;
    }
    if signal_pipeline_group(pid,9) != Ok(1) { return 1; }
    let start = sysinfo().uptime_ms;
    loop {
        match wait_poll(pid) {
            Ok(Some(code)) if code != 0 => break,
            Ok(None) if sysinfo().uptime_ms.saturating_sub(start) < 3000 => sleep_ms(10),
            _ => return 1,
        }
    }
    println!("PASS groupauthtest: foreign owner denied, original owner retained control");
    0
}

/// Exercise superseded stop generations and verify the final parked state.
pub fn group_churn_test() -> i32 {
    let mut group = Group(0);
    let pid = match spawn_pipeline_member("/bin/groupchild", "stress-threads", [0,1,2], 0) {
        Ok(p) => { group.0 = p; p }, Err(_) => return 1,
    };
    let check = |requested: bool, parked: u64| -> bool {
        let start = sysinfo().uptime_ms;
        loop {
            if pipeline_park_snapshot(pid).is_ok_and(|v| v & 0x7fff_ffff == 3 && (v >> 31) & 0x7fff_ffff == parked && (v >> 62 == 1) == requested) { return true; }
            if sysinfo().uptime_ms.saturating_sub(start) >= 2000 { return false; }
            sleep_ms(10);
        }
    };
    if !check(false, 0) { println!("FAIL groupchurntest: admission"); return 1; }
    for _ in 0..64 {
        if signal_pipeline_group(pid,19) != Ok(1) || signal_pipeline_group(pid,18) != Ok(1) {
            println!("FAIL groupchurntest: policy transition"); return 1;
        }
    }
    if !check(false,0) || signal_pipeline_group(pid,19) != Ok(1) || !check(true,3) || wait_poll(pid) != Ok(None) {
        println!("FAIL groupchurntest: final stop"); return 1;
    }
    if signal_pipeline_group(pid,18) != Ok(1) || !check(false,0) || !signal_pipeline_group(pid,9).is_ok_and(|n| n > 0) {
        println!("FAIL groupchurntest: final resume/kill"); return 1;
    }
    let start = sysinfo().uptime_ms;
    let mut reaped = false;
    loop {
        if !reaped { match wait_poll(pid) { Ok(Some(code)) if code != 0 => reaped = true, Ok(None) => {}, _ => return 1 } }
        if reaped && pipeline_group_active(pid) == Ok(0) { println!("PASS groupchurntest: 64 stop/resume pairs and final cleanup"); return 0; }
        if sysinfo().uptime_ms.saturating_sub(start) >= 5000 { println!("FAIL groupchurntest: cleanup timeout"); return 1; }
        sleep_ms(10);
    }
}

/// Run the existing native job-control regressions and report aggregate status.
pub fn job_suite() -> i32 {
    let tests: [(&str, fn() -> i32); 9] = [
        ("jobsuffixtest", suffix_test), ("pipelifetest", lifecycle_test),
        ("grouptest", group_test), ("stoptest", stop_test),
        ("threadstoptest", thread_stop_test), ("parkedkilltest", parked_kill_test),
        ("groupauthtest", group_auth_test), ("groupchurntest", group_churn_test),
        ("jobtest", job_test),
    ];
    let mut passed = 0;
    for (name, test) in tests.iter() {
        println!("RUN {}", name);
        let start = sysinfo().uptime_ms;
        let code = test();
        let elapsed = sysinfo().uptime_ms.saturating_sub(start);
        if code == 0 { passed += 1; }
        println!("{} {} (status {}, {} ms)", if code == 0 { "PASS" } else { "FAIL" }, name, code, elapsed);
        if code != 0 {
            println!("jobsuite: {}/{} passed; stopped after failure", passed, tests.len());
            return 1;
        }
    }
    println!("jobsuite: {}/{} passed", passed, tests.len());
    0
}

fn quote_word(s:&str)->String {
    let mut out=String::from("'");
    for c in s.chars(){if c=='\''{out.push_str("'\\''");}else{out.push(c);}}
    out.push('\'');out
}

pub fn posix_pipeline_test(cwd:&str)->i32 {
    let mut statuses=Vec::new();
    for (line, expected, code) in [("echo hello | cat", &[0,0][..],0),("false | cat", &[1,0][..],0),("false | cat", &[1,0][..],1),("cd / | cat", &[0,0][..],0)] {
        let actual=run(line,cwd,&mut statuses,code==1,5000,None,None);
        if actual!=code || statuses.as_slice()!=expected {println!("FAIL {}: status {}",line,actual);return 1;}
    }
    println!("PASS posixpipetest: 4 pipeline status cases");
    for (line,expected) in [("/bin/__hkos_missing_018l__",127),("/",126),("|",2)] {
        let code=run(line,cwd,&mut statuses,false,5000,None,None);
        if code!=expected {println!("FAIL resolution {}: expected {}, got {}",line,expected,code);return 1;}
    }
    println!("PASS executable resolution status cases");
    // Binary pattern verification across buffer and pipe capacity boundaries.
    for size in [0usize, 1, 4095, 4096, 4097, 65537, 1048576] {
        let line=format!("pipeproduce {} | cat | cat | pipeverify {}",size,size);
        let code=run(&line,cwd,&mut statuses,true,30000,None,None);
        if code!=0 || statuses.as_slice()!=&[0,0,0,0] {
            println!("FAIL streaming {} bytes: status {} stages {:?}",size,code,statuses);return 1;
        }
        println!("PASS streaming {} bytes",size);
    }
    // The consumer exits without reading; the producer and relay must fail,
    // rather than hang or silently report successful delivery.
    let code=run("pipeproduce 4194304 | cat | true",cwd,&mut statuses,true,30000,None,None);
    if statuses.len()!=3 || statuses[0]!=3 || statuses[1]!=1 || statuses[2]!=0 || code!=1 {
        println!("FAIL early consumer exit: status {} stages {:?}",code,statuses);return 1;
    }
    println!("PASS early consumer exit; posixpipetest complete");0
}
