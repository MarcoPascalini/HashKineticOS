// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
#![no_std]
#![no_main]
//! /bin/sh: the HKOS command shell.
use hkos_rt::*;
entry!(main);
#[path = "../shell_compat.rs"]
mod shell_compat;
#[path = "../shell_expand.rs"]
mod shell_expand;
#[path = "../shell_pipeline.rs"]
mod shell_pipeline;
#[path = "../shell_glob.rs"]
mod shell_glob;
#[path = "../shell_dos.rs"]
mod shell_dos;
#[path = "../shell_batch.rs"]
mod shell_batch;
#[path = "../shell_script.rs"]
mod shell_script;
#[path = "../shell_coreutils.rs"]
mod shell_coreutils;
#[path = "../shell_admin.rs"]
mod shell_admin;
#[path = "../shell_ps.rs"]
mod shell_ps;
#[path = "../shell_objects.rs"]
mod shell_objects;
#[path = "../shell_providers.rs"]
mod shell_providers;
#[path = "../shell_managed.rs"]
mod shell_managed;

#[path = "../shell_selftest.rs"]
mod shell_selftest;

#[path = "../shell_native_pipeline.rs"]
mod shell_native_pipeline;
#[path = "../shell_posix.rs"]
mod shell_posix;

const HELP: &str = "Offline apps: /bin/offline help (calendar, calculator, text and Base64 tools)\nBuilt-in commands:
  posixlist PROGRAM ; PROGRAM   native command list (&&, ||, &; comments; $?; simple built-ins)
  posixlisttest                command-list parser regression
  posixpipetest                pipeline status, binary streaming and broken pipe tests
  POSIX continuation: Enter after incomplete quote or &&/||/|; Ctrl+C cancels
  nativebg PROGRAM | PROGRAM   start background native job
  nativebgi PROGRAM            retain console stdin for fg (background reads denied)
  Ctrl+Z                 request foreground native job suspension
  nativepipe PROGRAM &        start native pipeline in background
  jobsuffixtest               test background operator parsing
  consoletest                 test native console authorization
  jobtest                     test job lifecycle
  jobclear                    discard completed job records
  jobinfo %GROUP              inspect stages and kernel membership
  jobs / fg %GROUP / bg %GROUP / hold %GROUP
  jobkill %GROUP       terminate tracked job
  jobwait %GROUP       wait for tracked job; Ctrl+C cancels wait only
  jobsuite             run native job regression suite
  groupchurntest       stress repeated native stop/resume
  groupauthtest        test foreign group owner isolation
  parkedkilltest       test termination of parked native jobs
  threadstoptest       test repeated multithreaded suspension
  stoptest             test native group stop and resume
  grouptest            test group leader exit and cancellation
  pipelifetest         test broken pipe and EOF lifecycle
  nativepipestatus     show last native stage exit codes
  pipetimeout [ms]     native wait deadline; 0 disables
  pipefail [on|off]    native pipeline failure policy
  nativepipe PROGRAM | PROGRAM   native pipeline; < > >> 2> 2>> 2>&1
  Ctrl+C / Stop        interrupt foreground native pipeline
  fdtest               test native descriptor duplication
  pipetest             test native kernel pipe and EOF
  shellselftest        run read-only shell regression checks
  pipestatus           last bounded pipeline result (0 success, 1 execution, 2 syntax)
  echo text | sort     bounded text filters; < input, > output, >> append
  managedhelp          PE/CLI inspection and runtime discovery
  providerhelp         native provider and command discovery
  objecthelp           native typed object pipelines
  psscript FILE.ps1 [ARGS] bounded PowerShell scalar subset
  adminhelp            native administration views and limitations
  corehelp             additional native Linux utilities
  shscript FILE.sh [ARGS] bounded POSIX script subset
  batch FILE.bat [ARGS]  bounded CMD script subset
  doshelp              DOS command subsets and safety limits
  shellhelp            additional Linux, DOS and PowerShell-style utilities
  shellvars            list session-local variables (bounded expansion; no child inheritance)
  shellmode [universal|linux|dos|powershell]  select profile; Linux enables direct POSIX lists
  help                 this list
  df / drives          drive letters (C:, D:, ...) for every partition; paths like D:\\dir work too
  ls [-alr1] [dir/pattern]; dir [/b] [/a]; Get-ChildItem [-Name] [-Force]
  ls [dir]             list a directory          cat <file>       show a file
  echo <text> [> file] print or write text        append <file> <text>
  mkdir <dir>          create a directory        rm <path>        move to Recycle Bin (/trash)
  cd <dir> / pwd       change / show directory   ps               list processes
  kill <pid>           terminate a process       mem / sysinfo    memory and system statistics
  mixrun <PE> <ELF> [reverse]  mixed ABI test; paths without spaces
  compat <file>        inspect executable format (not a compatibility guarantee)
  native <program>     bypass shell aliases and launch installed program
  mixsuite [directory]        run eight mixed ABI pairs in both orders (exchange separately)
  uptime               time since boot           run <prog> [&]   run /bin/<prog>
  https <url> [-o f]   fetch over HTTPS (certificate checked), show sha256
  netdiag              step-by-step network check (adapter, DHCP, gateway, DNS, clock, TCP, HTTPS)
  nethelp              all network commands: ipconfig, ifconfig, ip, ping, tracert, nslookup, dig, netstat,
                       curl, wget, netsh and PowerShell Get-Net*/Test-NetConnection/Resolve-DnsName/Invoke-WebRequest
  http <host> [path]   HTTP GET over TCP
  tcpsend <h> <p> <t>  send text over TCP and print the reply
  random [n]           n random bytes from the kernel CSPRNG
  audit                security audit log
  devices              PCI devices, disks and network adapters
  security             security status
  sync                 save /home and /trash to disk now
  fsck                 check HKFS2 without modifying it
  stat <path>          ownership, mode, size and lazy-loading state
  chmod <octal> <path> change file permissions   quota            storage quota usage
  find <word>          search user file contents
  snapshot             create an on-disk snapshot  snapshots         list snapshot IDs
  snapshot restore <id> restore /home and /trash from a snapshot
  shutdown / reboot    power off / restart       exit             leave the shell
Windows and Linux style names (built into this shell, not real Windows or Linux programs):
  dir=ls  type=cat  cls/clear  copy/cp <a> <b>  move/mv/ren <a> <b>  del/erase=rm  md=mkdir  rd/rmdir
  cmp/fc <a> <b> compare binary files; systeminfo, Get-Item, Get-Volume are aliases
  touch <file>  head/tail <file> [n]  wc <file>  grep <word> <file>  tree [dir]  history [filter]  which/where <cmd>
  tasklist=ps  taskkill <pid>  free=mem  ver  session variables: $NAME, ${NAME}, %NAME% (profile dependent)
  Get-Location=pwd  Set-Location=cd  Get-ChildItem=ls  Get-Content=cat  Get-Process=ps  Clear-Host=clear
  These are terminal shortcuts, not a PowerShell interpreter; PowerShell syntax and options are not implemented.
Keys: Tab completes commands and paths, Up/Down history, Ctrl+C cancel, Ctrl+L clear screen, Ctrl+U/Esc clear line,
  Ctrl+W delete word, Shift+PageUp/PageDown scroll. Commands are not case-sensitive.
Programs in /bin: hello, threads, ipc, forktest, gctest, memtest, fuzz, crash";

fn resolve(cwd: &str, p: &str) -> String {
    let p = p.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(p).replace('\\', "/");
    if p.as_bytes().get(1) == Some(&b':') { return p; }
    if p.starts_with('/') { return p; }
    format!("{}/{}", cwd.trim_end_matches('/'), p)
}

// Quoted operands, preserving DOS backslashes. No shell expansion is implied.
fn operands(s: &str) -> Option<Vec<String>> {
    let mut out = Vec::new(); let mut word = String::new(); let mut quote = None; let mut started = false;
    for c in s.chars() {
        if let Some(q) = quote { if c == q { quote = None; } else { word.push(c); } }
        else if c == '"' || c == '\'' { quote = Some(c); started = true; }
        else if c.is_whitespace() { if started { out.push(core::mem::take(&mut word)); started = false; } }
        else { word.push(c); started = true; }
    }
    if quote.is_some() { return None; }
    if started { out.push(word); } Some(out)
}

// Built-ins use a local descriptor map; shell console descriptors never change.
struct PosixIo { fd:[u64;3], owned:Vec<u64> }
impl Drop for PosixIo {fn drop(&mut self){for h in self.owned.drain(..){let _=close(h);}}}
impl PosixIo {
    fn new(cwd:&str, actions:&[shell_posix::Redirect])->Result<Self,i64>{
        use shell_posix::Redirect;
        let mut io=Self{fd:[0,1,2],owned:Vec::new()};
        for action in actions {match action {
            Redirect::Duplicate(dst,src)=>io.fd[*dst as usize]=io.fd[*src as usize],
            Redirect::Input(path)=>{let h=open(&resolve(cwd,path),0)?;io.owned.push(h);io.fd[0]=h;},
            Redirect::File(dst,path,append)=>{let h=open(&resolve(cwd,path),O_WRITE|O_CREATE|if *append{O_APPEND}else{O_TRUNC})?;io.owned.push(h);io.fd[*dst as usize]=h;},
        }} Ok(io)
    }
    fn output(&self,fd:usize,text:&str)->i32{if write_all_handle(self.fd[fd],format!("{}\n",text).as_bytes()).is_ok(){0}else{1}}
}

fn posix_stream(input:u64, output:u64)->i32 {
    let mut buf=[0u8;4096]; loop {match read(input,&mut buf){Ok(0)=>return 0,Ok(n) if n<=buf.len()=>{if write_all_handle(output,&buf[..n]).is_err(){return 1;}},_=>return 1}}
}

fn parse_chmod_mode(spec: &str, cur: u16) -> Option<u16> {
    if let Ok(m) = u16::from_str_radix(spec, 8) { return Some(m); }
    let op_idx = spec.find(['+', '-', '='])?;
    let (who, rest) = spec.split_at(op_idx);
    let op = rest.as_bytes()[0];
    let perms = &rest[1..];
    if perms.is_empty() { return None; }
    let mut bits = 0u16;
    for ch in perms.bytes() {
        match ch { b'r' => bits |= 4, b'w' => bits |= 2, b'x' => bits |= 1, _ => return None }
    }
    let mut mask = 0u16;
    if who.is_empty() || who.contains('a') { mask = (bits << 6) | (bits << 3) | bits; }
    else {
        for ch in who.bytes() {
            match ch { b'u' => mask |= bits << 6, b'g' => mask |= bits << 3, b'o' => mask |= bits, _ => return None }
        }
    }
    Some(match op {
        b'+' => cur | mask,
        b'-' => cur & !mask,
        b'=' => {
            let clear = if who.is_empty() || who.contains('a') { 0o777 } else {
                let mut c = 0u16;
                if who.contains('u') { c |= 0o700; }
                if who.contains('g') { c |= 0o070; }
                if who.contains('o') { c |= 0o007; }
                c
            };
            (cur & !clear) | mask
        }
        _ => return None,
    })
}

fn main(args: &str) -> i32 {
    if let Some(script_path) = args.split_whitespace().next().filter(|s| !s.is_empty() && !s.starts_with('-')) {
        if let Ok(fd) = open(script_path, 0) {
            let mut data = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                match read(fd, &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => { data.extend_from_slice(&buf[..n]); if data.len() > 262_144 { break; } }
                }
            }
            let _ = close(fd);
            let mut last = 0i32;
            for raw_line in String::from_utf8_lossy(&data).lines() {
                let l = raw_line.trim();
                if l.is_empty() || l.starts_with('#') { continue; }
                let cmd_line = l.strip_prefix("exec ").unwrap_or(l).trim();
                let (prog, rest) = cmd_line.split_once(char::is_whitespace).map(|(a, b)| (a, b.trim())).unwrap_or((cmd_line, ""));
                if prog == "echo" { println!("{}", rest); last = 0; }
                else if let Ok(pid) = spawn(prog, rest) { last = wait(pid).unwrap_or(-1) as i32; }
                else { println!("{}: not found", prog); last = 127; }
            }
            return last;
        }
    }
    let mut cwd = String::from("/home/user");
    let mut hist: Vec<String> = Vec::new();
    let mut pipeline_status: Option<i32> = None;
    let mut native_statuses = Vec::new();
    let mut jobs = shell_native_pipeline::Jobs::new();
    let mut pipefail = false;
    let mut pipe_timeout = 30000u64;
    let mut dos = shell_dos::Dos::new();
    let mut compat = shell_compat::Session::new();
    println!("Kinetic Terminal - HKOS shell. Type 'help' for commands; Tab completes.");
    loop {
        jobs.refresh();
        let line = edit_line(&cwd, &mut hist, compat.is_linux());
        let line = line.trim();
        if line.is_empty() { continue; }
        if hist.last().map(|h| h.as_str()) != Some(line) { hist.push(line.to_string()); if hist.len() > 200 { hist.remove(0); } }
        if line == "pipetimeout" { println!("native pipeline timeout: {} ms",pipe_timeout); continue; }
        if let Some(arg)=line.strip_prefix("pipetimeout ") { match arg.trim().parse::<u64>() { Ok(v) if v<=3600000=>{pipe_timeout=v;println!("native pipeline timeout: {} ms",v);}, _=>println!("usage: pipetimeout 0..3600000") } continue; }
        if let Some(arg)=line.strip_prefix("jobkill "){pipeline_status=Some(jobs.control(arg,9));continue;}
        if let Some(arg)=line.strip_prefix("jobwait "){pipeline_status=Some(jobs.wait_job(arg,&mut native_statuses,pipefail,pipe_timeout));continue;}
        if let Some(arg)=line.strip_prefix("jobinfo "){pipeline_status=Some(jobs.inspect(arg));continue;}
        if line == "jobclear" { pipeline_status=Some(jobs.clear_completed()); continue; }
        if line == "consoletest" { pipeline_status=Some(shell_native_pipeline::console_test()); continue; }
        if line == "jobtest" { pipeline_status=Some(shell_native_pipeline::job_test()); continue; }
        if line == "jobsuffixtest" { pipeline_status=Some(shell_native_pipeline::suffix_test()); continue; }
        if line == "jobs" { pipeline_status=Some(jobs.list()); continue; }
        if let Some(arg)=line.strip_prefix("fg "){pipeline_status=Some(jobs.foreground(arg,&mut native_statuses,pipefail,pipe_timeout));continue;}
        if let Some(arg)=line.strip_prefix("bg "){pipeline_status=Some(jobs.control(arg,18));continue;}
        if let Some(arg)=line.strip_prefix("hold "){pipeline_status=Some(jobs.control(arg,19));continue;}
        if line == "posixpipetest" { pipeline_status=Some(shell_native_pipeline::posix_pipeline_test(&cwd)); continue; }
        if line == "posixlisttest" { pipeline_status=Some(shell_posix::selftest()); continue; }
        if line == "posixlist" { println!("usage: posixlist PROGRAM ; PROGRAM"); pipeline_status=Some(2); continue; }
        if let Some(raw)=line.strip_prefix("posixlist ").or_else(|| if compat.is_linux() && shell_posix::implicit_list(line) {Some(line)} else {None}) {
            let cleaned=shell_posix::strip_comments(raw);
            let search=compat.variables().iter().find(|(k,_)|k=="PATH").map(|(_,v)|v.as_str()).unwrap_or("/home/user/.local/usr/bin:/home/user/.local/bin:/bin:/usr/local/bin:/usr/bin:/usr/sbin:/sbin:/usr/local/sbin");
            match shell_posix::parse(&cleaned) {
                Err((offset,msg))=>{println!("posixlist: byte {}: {}",offset,msg);pipeline_status=Some(2);},
                Ok(list)=>{
                    let mut status=pipeline_status.unwrap_or(0);
                    for item in list {
                        if (item.gate==shell_posix::Gate::Success && status!=0) || (item.gate==shell_posix::Gate::Failure && status==0) {continue;}
                        let expanded=match compat.expand_posix(item.text,status){Ok(v)=>v,Err(e)=>{println!("posixlist: {}",e);status=2;continue;}};
                        if !item.background {
                            if let Some((words,redirect))=shell_posix::redirected_words(&expanded) {
                                if let Some(cmd)=words.first() {
                                    let args=&words[1..];
                                    // Only status-aware, non-mutating legacy utilities without redirects.
                                    if redirect.is_empty() && cmd=="command" && args.len()==2 && args[0]=="-v" {
                                        let name=&args[1];
                                        if matches!(name.as_str(),"echo"|"pwd"|"cd"|"cat"|"true"|"false"|":"|"command") || shell_coreutils::COMMANDS.contains(&name.as_str()) {println!("{}",name);status=0;}
                                        else if let Some(path)=posix_candidates(name,&cwd,Some(search)).into_iter().find(|p|stat(p).is_ok_and(|v|v.contains("kind=file"))) {println!("{}",path);status=0;}else{status=1;}
                                        continue;
                                    }
                                    if redirect.is_empty() && shell_coreutils::COMMANDS.contains(&cmd.as_str()) {
                                        if let Some(code)=shell_coreutils::dispatch_words(cmd,args,&cwd) {status=code;continue;}
                                    }
                                    if matches!(cmd.as_str(),"true"|"false"|":"|"echo"|"pwd"|"cd"|"cat") {
                                    let io=match PosixIo::new(&cwd,&redirect){Ok(v)=>v,Err(e)=>{println!("posixlist: redirection: {}",errname(e));status=1;continue;}};
                                    let result=match cmd.as_str() {
                                        "true"|":"=>Some(0), "false"=>Some(1),
                                        "echo"=>Some(io.output(1,&args.join(" "))),
                                        "cat"=>{let mut code=0; if args.is_empty(){code=posix_stream(io.fd[0],io.fd[1]);} else {for arg in args {if arg=="-" {if posix_stream(io.fd[0],io.fd[1])!=0 {code=1;break;}} else {match open(&resolve(&cwd,arg),0){Ok(h)=>{let r=posix_stream(h,io.fd[1]);let _=close(h);if r!=0{code=1;break;}},Err(e)=>{io.output(2,&format!("cat: {}: {}",arg,errname(e)));code=1;}}}}} Some(code)},
                                        "pwd"=>{if args.is_empty(){Some(io.output(1,&cwd))}else{io.output(2,"pwd: unsupported arguments");Some(2)}},
                                        "cd"=>{if args.len()>1 {io.output(2,"cd: too many arguments");Some(2)} else {
                                            let t=if args.is_empty(){String::from("/home/user")}else{resolve(&cwd,&args[0])};
                                            match readdir(&t){Ok(_)=>{cwd=normalize(&t);Some(0)},Err(e)=>{io.output(2,&format!("cd: {}: {}",t,errname(e)));Some(1)}}
                                        }},
                                        _=>None,
                                    };
                                    if let Some(code)=result {status=code;continue;}
                                    }
                                }
                            }
                        }
                        status=if item.background {shell_native_pipeline::run_path(&expanded,&cwd,&mut native_statuses,pipefail,pipe_timeout,Some(&mut jobs),None,false,Some(search))} else {shell_native_pipeline::run_path(&expanded,&cwd,&mut native_statuses,pipefail,pipe_timeout,None,Some(&mut jobs),false,Some(search))};
                    }
                    pipeline_status=Some(status);
                }
            }
            continue;
        }
        if line == "jobsuite" { pipeline_status=Some(shell_native_pipeline::job_suite()); continue; }
        if line == "groupchurntest" { pipeline_status=Some(shell_native_pipeline::group_churn_test()); continue; }
        if line == "groupauthtest" { pipeline_status=Some(shell_native_pipeline::group_auth_test()); continue; }
        if line == "parkedkilltest" { pipeline_status=Some(shell_native_pipeline::parked_kill_test()); continue; }
        if line == "threadstoptest" { pipeline_status=Some(shell_native_pipeline::thread_stop_test()); continue; }
        if line == "stoptest" { pipeline_status=Some(shell_native_pipeline::stop_test()); continue; }
        if line == "grouptest" { pipeline_status=Some(shell_native_pipeline::group_test()); continue; }
        if line == "pipelifetest" { pipeline_status=Some(shell_native_pipeline::lifecycle_test()); continue; }
        if line == "nativepipestatus" { if native_statuses.is_empty() { println!("no completed native stages"); } else { for (i,c) in native_statuses.iter().enumerate() { println!("stage {}: {}",i+1,c); } } continue; }
        if line == "pipefail on" || line == "pipefail off" { pipefail=line.ends_with("on"); println!("native pipefail: {}",pipefail); continue; }
        if line == "pipefail" { println!("native pipefail: {}",pipefail); continue; }
        if line == "pipestatus" { match pipeline_status { Some(v) => println!("{}", v), None => println!("no pipeline executed") }; continue; }
        let (raw_cmd, raw_rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        if raw_cmd.eq_ignore_ascii_case("fdtest") {
            pipeline_status = Some(if raw_rest.trim().is_empty() { native_fd_test() } else { println!("usage: fdtest"); 2 });
            continue;
        }
        if raw_cmd.eq_ignore_ascii_case("pipetest") {
            pipeline_status = Some(if raw_rest.trim().is_empty() { native_pipe_test() } else { println!("usage: pipetest"); 2 });
            continue;
        }
        if raw_cmd.eq_ignore_ascii_case("shellselftest") {
            pipeline_status = Some(if raw_rest.trim().is_empty() { shell_selftest::run(&cwd) } else { println!("usage: shellselftest"); 2 });
            continue;
        }
        if raw_cmd.eq_ignore_ascii_case("psscript") {
            match shell_ps::run(raw_rest.trim(), &cwd) { Ok(code) => { pipeline_status=Some(code); println!("PowerShell script exit: {}",code); }, Err(e) => { pipeline_status=Some(2); println!("psscript: {}",e); } }
            continue;
        }
        if raw_cmd.eq_ignore_ascii_case("shscript") {
            match shell_script::run(raw_rest.trim(), &cwd) { Ok(code) => { pipeline_status=Some(code); println!("script exit: {}",code); }, Err(e) => { pipeline_status=Some(2); println!("shscript: {}",e); } }
            continue;
        }
        if raw_cmd.eq_ignore_ascii_case("batch") {
            match shell_batch::run(raw_rest.trim(), &cwd) { Ok(code) => { pipeline_status=Some(code); println!("batch exit: {}",code); }, Err(e) => { pipeline_status=Some(2); println!("batch: {}",e); } }
            continue;
        }
        if let Some(status) = shell_objects::execute(line, &cwd) { pipeline_status=Some(status); continue; }
        let expanded = match compat.expand_status(line, pipeline_status) { Ok(v) => v, Err(e) => { println!("shell: {}", e); continue; } };
        let line = expanded.trim();
        if line.is_empty() { continue; }
        if let Some(rest)=line.strip_prefix("nativebgi "){pipeline_status=Some(shell_native_pipeline::run_with_input(rest.trim(),&cwd,&mut native_statuses,pipefail,pipe_timeout,Some(&mut jobs),None,true));continue;}
        if let Some(rest)=line.strip_prefix("nativebg "){pipeline_status=Some(shell_native_pipeline::run(rest.trim(),&cwd,&mut native_statuses,pipefail,pipe_timeout,Some(&mut jobs),None));continue;}
        if let Some(rest) = line.strip_prefix("nativepipe ") {
            let rest=rest.trim();
            pipeline_status=Some(if let Some(command)=shell_native_pipeline::background_suffix(rest) { shell_native_pipeline::run(command,&cwd,&mut native_statuses,pipefail,pipe_timeout,Some(&mut jobs),None) } else { shell_native_pipeline::run(rest,&cwd,&mut native_statuses,pipefail,pipe_timeout,None,Some(&mut jobs)) }); continue;
        }
        if line == "nativepipe" { println!("usage: nativepipe PROGRAM | PROGRAM"); pipeline_status=Some(2); continue; }
        if let Some(status) = shell_pipeline::execute(line, &cwd) { pipeline_status = Some(status); continue; }
        let (cmd0, rest) = match line.find(char::is_whitespace) { Some(i) => (&line[..i], line[i + 1..].trim()), None => (line, "") };
        let lower = cmd0.to_ascii_lowercase();
        if matches!(lower.as_str(), "ls" | "dir" | "get-childitem") { shell_glob::listing(&lower, rest, &cwd); continue; }
        if let Some(status) = shell_coreutils::dispatch(&lower, rest, &cwd) { pipeline_status=Some(status); continue; }
        if let Some(status) = shell_admin::dispatch(&lower, rest) { pipeline_status=Some(status); continue; }
        if let Some(status) = shell_managed::dispatch(&lower, rest, &cwd) { pipeline_status=Some(status); continue; }
        if let Some(status) = shell_providers::dispatch(&lower, rest, &cwd, &compat) { pipeline_status=Some(status); continue; }
        if dos.dispatch(&lower, rest, &mut cwd) { continue; }
        if compat.dispatch(&lower, rest, &cwd) { continue; }
        let cmd = match lower.as_str() {
            "dir" => "ls", "type" => "cat", "del" | "erase" => "rm", "md" => "mkdir", "cls" => "clear", "tasklist" => "ps",
            "taskkill" => "kill", "free" => "mem", "copy" => "cp", "move" | "ren" | "rename" => "mv",
            "rd" => "rmdir", "where" => "which", "chdir" => "cd",
            "systeminfo" => "computerinfo", "get-item" => "stat", "get-volume" => "drives",
            "get-location" => "pwd", "set-location" => "cd", "get-childitem" => "ls", "get-content" => "cat", "get-process" => "ps", "clear-host" => "clear", c => c,
        };
        let rest = if cmd == "kill" { rest.trim_start_matches("/PID").trim_start_matches("/pid").trim().trim_start_matches("/F").trim() } else { rest };
        match cmd {
            "clear" => print!("\x0c"),
            c if hkos_rt::nettools::COMMANDS.contains(&c) && c != "netdiag-help" => { hkos_rt::nettools::run(c, rest); }
            "hkbrowser" => { hkbrowser_preview(rest); },
            "nethelp" => println!("{}", hkos_rt::nettools::HELP),
            "history" => { let query = rest.to_ascii_lowercase(); for (i, h) in hist.iter().enumerate() { if query.is_empty() || h.to_ascii_lowercase().contains(&query) { println!("{:>4}  {}", i + 1, h); } } },
            "whoami" => println!("uid={}", getuid()),
            "hostname" => println!("HKOS (local system label)"),
            "uname" => if rest.is_empty() || rest == "-s" { println!("HKOS"); } else if rest == "-m" { println!("x86_64"); } else { println!("uname: use native uname for full options"); },
            "ver" => println!("HashKineticOS 0.1.0 (Kinetic Terminal)"),
            "which" => { let c = rest.trim(); let lower = c.to_ascii_lowercase(); if COMMANDS.contains(&lower.as_str()) || shell_compat::COMMANDS.contains(&lower.as_str()) || shell_managed::COMMANDS.contains(&lower.as_str()) || shell_providers::COMMANDS.contains(&lower.as_str()) || shell_objects::COMMANDS.contains(&lower.as_str()) || shell_admin::COMMANDS.contains(&lower.as_str()) || shell_coreutils::COMMANDS.contains(&lower.as_str()) || shell_dos::COMMANDS.contains(&lower.as_str()) || hkos_rt::nettools::COMMANDS.contains(&lower.as_str()) { println!("{}: shell built-in", c); } else if let Some(p) = program_candidates(c, &cwd).into_iter().find(|p| stat(p).is_ok_and(|s| s.contains("kind=file"))) { println!("{}", p); } else { println!("{}: not found", c); } }
            "cmp" | "fc" => {
                let Some(a) = operands(rest) else { println!("unclosed quote"); continue; };
                if a.len() != 2 { println!("usage: {} <file> <file>", cmd); continue; }
                match compare_files(&resolve(&cwd, &a[0]), &resolve(&cwd, &a[1])) {
                    Ok(None) => println!("files are identical"),
                    Ok(Some(n)) => println!("files differ at byte {}", n),
                    Err(e) => println!("compare: {}", errname(e)),
                }
            }
            "touch" => { if rest.is_empty() { println!("usage: touch <file>"); continue; } let f = resolve(&cwd, rest); match open(&f, O_WRITE | O_CREATE) { Ok(h) => { let _ = close(h); }, Err(e) => println!("touch: {}", errname(e)) } }
            "cp" | "mv" => { let Some(mut a) = operands(rest) else { println!("unclosed quote"); continue; }; let recursive = cmd == "cp" && a.first().is_some_and(|v| v == "-r" || v == "-R"); if recursive { a.remove(0); } if a.len() != 2 { println!("usage: {} <from> <to>", cmd0); } else {
                let (f, mut t) = (resolve(&cwd, &a[0]), resolve(&cwd, &a[1]));
                if readdir(&t).is_ok() { t = format!("{}/{}", t.trim_end_matches('/'), f.rsplit('/').next().unwrap_or("")); }
                if f == t || normalize(&f) == normalize(&t) || f.eq_ignore_ascii_case(&t) && f.as_bytes().get(1) == Some(&b':') {
                    println!("{}: source and destination are the same file", cmd0); continue;
                }
                if cmd == "mv" { match rename_file_new(&f, &t) { Ok(_) => println!("moved to {}", t), Err(e) => println!("mv: {}", errname(e)) }; continue; }
                let mut budget = 100000; let result = if recursive { copy_tree(&normalize(&f), &normalize(&t), 0, &mut budget) } else { copy_file_new(&f, &t) };
                match result {
                    Ok(_) => println!("copied to {}", t),
                    Err(e) => println!("{}: {} (a new destination may be partial)", cmd0, errname(e)) } } }
            "rmdir" if rest.is_empty() => println!("usage: rmdir <path>"),
            "rmdir" => match unlink_typed(&resolve(&cwd, rest), true) { Ok(_) => println!("moved to Recycle Bin"), Err(e) => println!("rmdir: {}", errname(e)) },
            "head" | "tail" => { let mut a = rest.split_whitespace(); let f = a.next().unwrap_or(""); let n: usize = a.next().and_then(|v| v.trim_start_matches('-').parse().ok()).unwrap_or(10);
                match read_file(&resolve(&cwd, f)) { Ok(d) => { let t = String::from_utf8_lossy(&d); let l: Vec<&str> = t.lines().collect(); let s = if cmd == "head" { &l[..n.min(l.len())] } else { &l[l.len().saturating_sub(n)..] }; for x in s { println!("{}", x); } } Err(e) => println!("{}: {}", cmd, errname(e)) } }
            "wc" => match read_file(&resolve(&cwd, rest)) { Ok(d) => { let t = String::from_utf8_lossy(&d); println!("{} lines  {} words  {} bytes", t.lines().count(), t.split_whitespace().count(), d.len()); } Err(e) => println!("wc: {}", errname(e)) },
            "grep" | "findstr" => { let (w, f) = rest.split_once(' ').unwrap_or((rest, "")); match read_file(&resolve(&cwd, f.trim())) { Ok(d) => { let t = String::from_utf8_lossy(&d); let mut any = false; for (i, l) in t.lines().enumerate() { if l.contains(w) { println!("{:>4}: {}", i + 1, l); any = true; } } if !any { println!("no matches"); } } Err(e) => println!("grep: {}", errname(e)) } }
            "tree" => { let t = if rest.is_empty() { cwd.clone() } else { resolve(&cwd, rest) }; println!("{}", t); tree(&t, "", 0); }
            "help" => println!("{}", HELP),
            "exit" => return 0,
            "pwd" => println!("{}", cwd),
            c if c.len() == 2 && c.as_bytes()[0].is_ascii_alphabetic() && c.as_bytes()[1] == b':' => { let t = format!("{}/", c.to_ascii_uppercase()); match readdir(&t) { Ok(_) => cwd = t, Err(-19) => println!("{} is detected but not mounted. Run df; use Installer to configure storage.", c.to_ascii_uppercase()), Err(e) => println!("drive: {}", errname(e)) } }
            "cd" => { let t = if rest.is_empty() { "/home/user".to_string() } else { resolve(&cwd, rest) };
                match readdir(&t) { Ok(_) => cwd = normalize(&t), Err(-19) => println!("cd: {}: drive detected but not mounted; run df", t), Err(e) => println!("cd: {}: {}", t, errname(e)) } }
            "ls" => { let t = if rest.is_empty() { cwd.clone() } else { resolve(&cwd, rest) };
                match readdir(&t) { Ok(s) => for l in s.lines() { let mut it = l.split('\t'); let n = it.next().unwrap_or(""); let sz = it.next().unwrap_or("");
                    if n.ends_with('/') { println!("  {:<28} <dir>", n); } else { println!("  {:<28} {} bytes", n, sz); } }, Err(e) => println!("ls: {}", errname(e)) } }
            "cat" => match read_file(&resolve(&cwd, rest)) { Ok(d) => { if let Err(e) = write_all_handle(1, &d) { println!("cat: {}", errname(e)); } if d.last() != Some(&b'\n') { println!(); } } Err(e) => println!("cat: {}", errname(e)) },
            "echo" => match rest.find('>') {
                Some(i) => { let text = rest[..i].trim(); let (append, file) = if rest[i..].starts_with(">>") { (true, rest[i + 2..].trim()) } else { (false, rest[i + 1..].trim()) };
                    if let Err(e) = write_file(&resolve(&cwd, file), format!("{}\n", text).as_bytes(), append) { println!("echo: {}", errname(e)); } }
                None => println!("{}", rest),
            },
            "append" => { let (f, t) = rest.split_once(' ').unwrap_or((rest, "")); if let Err(e) = write_file(&resolve(&cwd, f), format!("{}\n", t).as_bytes(), true) { println!("append: {}", errname(e)); } }
            "du" => { let p = normalize(&resolve(&cwd, if rest.is_empty() { "." } else { rest })); let mut budget = 100000; match usage(&p, 0, &mut budget) { Ok((bytes, files)) => println!("{} bytes in {} files: {}", bytes, files, p), Err(e) => println!("du: {} (incomplete)", errname(e)) } },
            "mkdir" => if rest.is_empty() { println!("usage: mkdir <dir>"); } else if let Err(e) = mkdir(&resolve(&cwd, rest)) { println!("mkdir: {}", errname(e)) },
            "rm" if rest.is_empty() => println!("usage: rm <path>"),
            "rm" => match unlink_typed(&resolve(&cwd, rest), false) { Ok(_) => println!("moved to Recycle Bin"), Err(e) => println!("rm: {}", errname(e)) },
            "ps" => print!("{}", ps()),
            "kill" => match rest.parse::<u64>() { Ok(p) => if let Err(e) = kill(p) { println!("kill: {}", errname(e)) }, Err(_) => println!("usage: kill <pid>") },
            "computerinfo" => { print!("{}", security_info()); let s = sysinfo(); println!("HKOS x86_64\nCPUs: {}\nRAM: {} MiB total, {} MiB free\nProcesses: {}", s.cpus, s.total_pages / 256, s.free_pages / 256, s.processes); print!("{}\n{}", device_info(), net_info()); match drives() { Ok(d) => print!("{}", d), Err(e) => println!("drives: {}", errname(e)) } },
            "mem" | "sysinfo" => { let s = sysinfo();
                println!("memory: {} MiB total, {} MiB free ({} pages free)", s.total_pages * 4 / 1024, s.free_pages * 4 / 1024, s.free_pages);
                println!("cpus online: {}   processes: {}   kernel heap objects: {}   context switches: {}", s.cpus, s.processes, s.kernel_objects, s.switches);
                println!("uptime: {}.{:03} s", s.uptime_ms / 1000, s.uptime_ms % 1000); }
            "sync" => match sync() { Ok(g) => println!("saved to disk ({} changes)", g), Err(e) => println!("sync: {} (no HKOS data disk?)", errname(e)) },
            "fsck" => print!("{}", fsck()),
            "stat" | "properties" => match stat(&resolve(&cwd, if rest.is_empty() { "." } else { rest })) { Ok(s) => print!("{}", s), Err(e) => println!("stat: {}", errname(e)) },
            "chmod" => { let mut a = rest.split_whitespace(); match (a.next(), a.next()) {
                (Some(m), Some(p)) => {
                    let full = resolve(&cwd, p);
                    let cur = stat(&full).ok().and_then(|s| s.split_whitespace().find_map(|x| x.strip_prefix("mode=")).and_then(|v| u16::from_str_radix(v, 8).ok())).unwrap_or(0o644) & 0o7777;
                    if let Some(mode) = parse_chmod_mode(m, cur) {
                        if let Err(e) = chmod(&full, mode) { println!("chmod: {}", errname(e)); }
                    } else { println!("usage: chmod <octal|+x|-x> <path>"); }
                }
                _ => println!("usage: chmod <octal|+x|-x> <path>") } }
            "quota" => print!("{}", quota()),
            "snapshots" => match snapshot_list() { Ok(s) => print!("{}", s), Err(e) => println!("snapshots: {}", errname(e)) },
            "snapshot" => if let Some(id) = rest.strip_prefix("restore ").and_then(|s| s.trim().parse::<u64>().ok()) {
                match snapshot_restore(id) { Ok(_) => println!("restored snapshot {}", id), Err(e) => println!("snapshot: {}", errname(e)) }
            } else if rest.is_empty() { match snapshot_create() { Ok(id) => println!("created snapshot {}", id), Err(e) => println!("snapshot: {}", errname(e)) } }
            else { println!("usage: snapshot [restore <id>]"); },
            "find" => match index_search(rest) { Ok(s) => if s.is_empty() { println!("no matches"); } else { print!("{}", s); }, Err(e) => println!("find: {}", errname(e)) },
            "http" => { let a: Vec<&str> = rest.split_whitespace().collect();
                match a.first().map(|h| h.split_once(':').map(|(h, p)| (h, p.parse::<u16>().unwrap_or(80))).unwrap_or((h, 80))) { None => println!("usage: http <host[:port]> [path]"), Some((h, port)) => match dns_resolve(h) {
                    Err(e) => println!("http: {}: {}", h, errname(e)),
                    Ok(ip) => match TcpStream::connect(ip, port, 5000) {
                        Err(e) => println!("http: connect: {}", errname(e)),
                        Ok(s) => { let req = format!("GET {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: HashKineticOS\r\nConnection: close\r\n\r\n", a.get(1).unwrap_or(&"/"), h);
                            if let Err(e) = s.write_all(req.as_bytes()) { println!("http: send: {}", errname(e)); }
                            let mut total = 0usize; let mut hash = 0xcbf29ce484222325u64; let mut head = Vec::new(); let mut buf = [0u8; 2048];
                            loop { match s.read(&mut buf, 5000) { Ok(0) => break, Ok(n) => { total += n; for &b in &buf[..n] { hash = (hash ^ b as u64).wrapping_mul(0x100000001b3); } if head.len() < 600 { head.extend_from_slice(&buf[..n.min(600 - head.len())]); } } Err(e) => { println!("http: recv: {}", errname(e)); break; } } }
                            let text = String::from_utf8_lossy(&head); for l in text.lines().take(8) { println!("{}", l); }
                            println!("[{} bytes received]", total); println!("[HTTP FNV64 {:016x}]", hash); } } } } }
            "https" => { let a: Vec<&str> = rest.split_whitespace().collect();
                let (url, out) = match a.as_slice() { [u] => (Some(*u), None), [u, "-o", f] => (Some(*u), Some(resolve(&cwd, f))), _ => (None, None) };
                match url { None => println!("usage: https <host[/path]|https://url> [-o file]"),
                    Some(u) => { let t0 = clock_ms(); match hkos_rt::tls::get(u, 4 * 1024 * 1024, 10_000) {
                        Err(e) => println!("https: {}", e),
                        Ok(r) => { use sha2::Digest; let d = sha2::Sha256::digest(&r.body); let hex: String = d.iter().map(|b| format!("{:02x}", b)).collect();
                            println!("certificate verified  {} {}", r.tls_version, r.cipher);
                            for l in r.head.lines().take(6) { println!("{}", l); }
                            println!("[{} body bytes in {} ms, sha256 {}{}]", r.body.len(), clock_ms() - t0, hex, if r.exact_length { ", length verified" } else { ", length not declared by server" });
                            if let Some(f) = out { match open(&f, O_WRITE | O_CREATE | O_TRUNC) { Err(e) => println!("https: {}: {}", f, errname(e)),
                                Ok(h) => { let written = write_all_handle(h, &r.body); let closed = close(h); let ok = written.is_ok() && closed.is_ok(); println!("{} {}", if ok { "saved to" } else { "write failed:" }, f); } } } } } } } }
            "netdiag" => netdiag(),
            "tcpsend" => { let a: Vec<&str> = rest.splitn(3, ' ').collect();
                match (a.first().and_then(|h| dns_resolve(h).ok()), a.get(1).and_then(|p| p.parse::<u16>().ok()), a.get(2)) {
                    (Some(ip), Some(port), Some(msg)) => match TcpStream::connect(ip, port, 5000) {
                        Err(e) => println!("tcpsend: {}", errname(e)),
                        Ok(s) => { let _ = s.write_all(msg.as_bytes()); let mut buf = [0u8; 1024];
                            match s.read(&mut buf, 5000) { Ok(n) => println!("reply: {}", String::from_utf8_lossy(&buf[..n])), Err(e) => println!("tcpsend: {}", errname(e)) } } },
                    _ => println!("usage: tcpsend <host> <port> <text>") } }
            "random" => { let n: usize = rest.trim().parse().unwrap_or(16).min(256); let mut b = vec![0u8; n];
                match getrandom(&mut b) { Ok(()) => { for x in &b { print!("{:02x}", x); } println!(); } Err(e) => println!("random: {}", errname(e)) } }
            "drives" | "df" => match drives() { Ok(t) => print!("{}", t), Err(e) => println!("drives: {}", errname(e)) },
            "audit" => print!("{}", audit_log()),
            "lspci" | "devices" => print!("{}", device_info()),
            "security" => print!("{}", security_info()),
            "topology" => print!("{}", kernel_topology()),
            "kmodules" => print!("{}", kernel_modules()),
            "kevents" => print!("{}", kernel_events(0)),
            "uptime" => { let s = sysinfo(); println!("up {}.{:03} s", s.uptime_ms / 1000, s.uptime_ms % 1000); }
            "shutdown" | "reboot" => { let e = power(if cmd_is_reboot(line) { 1 } else { 0 });
                println!("{}: {}", line.trim(), if e == -1 { "only the administrator can do this from a program; use Start > Shut Down or Restart" } else if e == -5 { "files could not be saved first, so nothing was turned off" } else { errname(e) }); }
            "mixrun" => { mixrun(rest, &cwd); },
            "mixsuite" => mixsuite(rest, &cwd),
            "run" | "native" => {pipeline_status=Some(run(rest, &cwd));},
            "compat" => inspect_executable(&resolve(&cwd, rest.trim_matches('"'))),
            _ => {pipeline_status=Some(run(line, &cwd));},
        }
    }
}

// Bounded-memory binary comparison; close both handles on every exit path.
fn compare_files(a: &str, b: &str) -> Result<Option<u64>, i64> {
    let x = open(a, 0)?;
    let y = match open(b, 0) { Ok(h) => h, Err(e) => { let _ = close(x); return Err(e); } };
    let result = (|| {
        let mut aa = vec![0u8; 4096]; let mut bb = vec![0u8; 4096]; let mut offset = 0u64;
        loop {
            let mut na = 0; let mut nb = 0;
            while na < aa.len() { let n = read(x, &mut aa[na..])?; if n == 0 { break; } na += n; }
            while nb < bb.len() { let n = read(y, &mut bb[nb..])?; if n == 0 { break; } nb += n; }
            if let Some(i) = aa[..na.min(nb)].iter().zip(&bb[..na.min(nb)]).position(|(a,b)| a != b) { return Ok(Some(offset + i as u64)); }
            if na != nb { return Ok(Some(offset + na.min(nb) as u64)); }
            if na == 0 { return Ok(None); }
            offset += na as u64;
        }
    })();
    let cx = close(x); let cy = close(y);
    result.and_then(|v| cx.and(cy).map(|_| v))
}

fn normalize(p: &str) -> String {
    let drive = p.as_bytes().get(1) == Some(&b':') && p.as_bytes()[0].is_ascii_alphabetic();
    let prefix = if drive { &p[..2] } else { "" };
    let p = if drive { &p[2..] } else { p };
    let mut parts: Vec<&str> = Vec::new();
    for c in p.split('/') { match c { "" | "." => {}, ".." => { parts.pop(); }, c => parts.push(c) } }
    if parts.is_empty() { format!("{}/", prefix) } else { let mut s = prefix.to_string(); for c in parts { s.push('/'); s.push_str(c); } s }
}

/// Explicit paths stay relative to the shell's directory; bare names search the shipped and
/// package locations. Preserve case: Linux filenames are case-sensitive.
fn posix_candidates(prog:&str,cwd:&str,search:Option<&str>)->Vec<String>{
    let Some(search)=search else {return program_candidates(prog,cwd);};
    if prog.is_empty(){return Vec::new();}
    if prog.contains('/') {return vec![if prog.starts_with('/') {prog.to_string()} else {format!("{}/{}",cwd.trim_end_matches('/'),prog)}];}
    search.split(':').take(128).map(|root| {
        let base=if root.is_empty(){cwd.to_string()}else if root.starts_with('/') {root.to_string()}else{format!("{}/{}",cwd.trim_end_matches('/'),root)};
        format!("{}/{}",base.trim_end_matches('/'),prog)
    }).collect()
}

fn program_candidates(prog: &str, cwd: &str) -> Vec<String> {
    if prog.is_empty() { return Vec::new(); }
    let explicit = prog.contains('/') || prog.contains('\\') || prog.as_bytes().get(1) == Some(&b':');
    let mut paths = Vec::new();
    let roots: &[&str] = if explicit { &[] } else { &["/home/user/.local/usr/bin", "/home/user/.local/bin", "/bin", "/usr/local/bin", "/usr/bin", "/usr/sbin", "/sbin", "/usr/local/sbin"] };
    if explicit { paths.push(resolve(cwd, prog)); }
    else { for root in roots { paths.push(format!("{}/{}", root, prog)); } }
    if !prog.to_ascii_lowercase().ends_with(".exe") {
        let with_extension: Vec<String> = paths.iter().map(|p| format!("{}.exe", p)).collect();
        paths.extend(with_extension);
    }
    paths
}

fn run(line: &str, cwd: &str) -> i32 {
    let (line, background) = match line.strip_suffix('&') { Some(l) => (l.trim(), true), None => (line, false) };
    let (prog, args) = if let Some(quoted) = line.strip_prefix('"') {
        let Some(end) = quoted.find('"') else { println!("run: missing closing quote"); return 2; };
        (&quoted[..end], quoted[end + 1..].trim_start())
    } else { match line.find(char::is_whitespace) { Some(i) => (&line[..i], line[i..].trim_start()), None => (line, "") } };
    if prog.is_empty() { return 2; }
    let _ = raw_input(false);
    let mut r = Err(-2);
    for path in program_candidates(prog, cwd) {
        r = spawn(&path, args);
        if !matches!(r, Err(-2)) { break; }
    }
    struct Raw; impl Drop for Raw { fn drop(&mut self) { let _ = raw_input(true); } } let _g = Raw;
    match r {
        Ok(pid) => {
            if background { println!("[{}] started in background", pid); return 0; }
            match wait(pid) { Ok(c) => {if c!=0 {println!("{} exited with code {}", prog, c);} c as i32}, Err(e) => {println!("wait: {}", errname(e));1} }
        }
        Err(-2) => {println!("{}: command not found (type 'help')", prog);127},
        Err(e) => {println!("{}: {}", prog, errname(e));126},
    }
}

// A mixed-ABI smoke test: require both children to be visible as running with
// distinct ABI labels in one process listing, then collect both exit statuses.
fn mixrun(rest: &str, cwd: &str) -> bool {
    let paths: Vec<&str> = rest.split_whitespace().collect();
    if paths.len() < 2 || paths.len() > 3 || (paths.len() == 3 && paths[2] != "reverse") {
        println!("usage: mixrun <windows-exe-path> <linux-elf-path> [reverse]"); return false;
    }
    let reverse = paths.len() == 3;
    let first = if reverse { 1 } else { 0 };
    let second = 1 - first;
    let x = match spawn(&resolve(cwd, paths[first]), "") { Ok(pid) => pid, Err(e) => { println!("MIXRUN FAIL first spawn: {}", errname(e)); return false; } };
    let y = match spawn(&resolve(cwd, paths[second]), "") { Ok(pid) => pid, Err(e) => { let _ = kill(x); println!("MIXRUN FAIL second spawn: {}", errname(e)); return false; } };
    let (a, b) = if reverse { (y, x) } else { (x, y) };
    println!("MIXRUN reverse={}", reverse);
    // Observe both children repeatedly; a single live snapshot is insufficient.
    let start = sysinfo().uptime_ms;
    let mut overlap_samples = 0u32;
    let mut completed = false;
    let mut progress = [0u64; 2];
    let mut baseline = None;
    let mut wrong_abi = false;
    for _ in 0..600 {
        let listing = ps();
        let status = |pid: u64, abi: &str| -> Option<(bool, bool, u64)> {
            listing.lines().find_map(|line| {
                let mut fields = line.split_whitespace();
                if fields.next()?.parse::<u64>().ok()? != pid { return None; }
                let ticks = fields.nth(3)?.parse::<u64>().ok()?;
                Some((fields.nth(1)? == abi, line.ends_with(" (exited)"), ticks))
            })
        };
        let x = status(a, "Windows"); let y = status(b, "Linux");
        if matches!(x, Some((false, _, _))) || matches!(y, Some((false, _, _))) { wrong_abi = true; break; }
        if let (Some((true, false, tx)), Some((true, false, ty))) = (x, y) {
            overlap_samples += 1;
            if baseline.is_none() { baseline = Some([tx, ty]); }
            progress[0] = progress[0].max(tx); progress[1] = progress[1].max(ty);
        }
        if matches!(x, Some((true, true, _))) && matches!(y, Some((true, true, _))) { completed = true; break; }
        if sysinfo().uptime_ms.saturating_sub(start) >= 30_000 { break; }
        sleep_ms(50);
    }
    println!("MIXRUN overlap_samples={} windows_pid={} linux_pid={}", overlap_samples, a, b);
    if !completed {
        let _ = kill(a); let _ = kill(b);
        println!("MIXRUN FAIL incomplete or wrong ABI={} (termination requested; use host timeout if needed)", wrong_abi);
        return false;
    }
    let delta = baseline.map_or([0, 0], |b| [progress[0].saturating_sub(b[0]), progress[1].saturating_sub(b[1])]);
    println!("MIXRUN overlap_cpu_ticks windows={} linux={}", delta[0], delta[1]);
    let wa = wait(a); let wb = wait(b);
    let advanced = delta[0] > 0 && delta[1] > 0;
    println!("MIXRUN both_advanced_during_overlap={}", advanced);
    if overlap_samples >= 2 && advanced && wa == Ok(0) && wb == Ok(0) { println!("MIXRUN PASS"); true }
    else { println!("MIXRUN FAIL samples={} windows={:?} linux={:?}", overlap_samples, wa, wb); false }
}

fn mixsuite(rest: &str, cwd: &str) {
    let dir = if rest.trim().is_empty() { "/home/user" } else { rest.trim() };
    if dir.split_whitespace().count() != 1 { println!("usage: mixsuite [fixture-directory-without-spaces]"); return; }
    let dir = resolve(cwd, dir);
    let pairs = [("mixwin.exe", "mixlinux"), ("mixwinthreads.exe", "mixlinuxthreads"),
        ("mixwindynamic.exe", "mixlinuxdynamic"), ("mixwinregisters.exe", "mixlinuxregisters"),
        ("mixwinsync.exe", "mixlinuxsync"), ("mixwintls.exe", "mixlinuxrobust"),
        ("mixwininit.exe", "mixlinuxdynamic"), ("mixwinruntime.exe", "mixlinuxdynamic")];
    let mut passed = 0;
    for (w, l) in pairs {
        for suffix in ["", " reverse"] {
            let args = format!("{}/{} {}/{}{}", dir.trim_end_matches('/'), w, dir.trim_end_matches('/'), l, suffix);
            println!("MIXSUITE CASE {}", args);
            if mixrun(&args, cwd) { passed += 1; } else { println!("MIXSUITE CASE FAILED; continuing"); }
        }
    }
    println!("MIXSUITE {} passed={}/16", if passed == 16 { "PASS" } else { "FAIL" }, passed);
}

fn cmd_is_reboot(l: &str) -> bool { l.trim_start().starts_with("reboot") }

const COMMANDS: &[&str] = &["hkbrowser", "command", "posixlist", "posixlisttest", "posixpipetest", "jobsuite", "groupchurntest", "groupauthtest", "parkedkilltest", "threadstoptest", "consoletest", "jobinfo", "jobclear", "jobtest", "jobsuffixtest", "nativebgi", "nativebg", "jobkill", "jobwait", "jobs", "fg", "bg", "hold", "stoptest", "grouptest", "pipelifetest", "pipetimeout", "nativepipestatus", "pipefail", "nativepipe", "fdtest", "pipetest", "shellselftest", "psscript", "shscript", "batch", "pipestatus", "help", "exit", "pwd", "cd", "ls", "dir", "cat", "type", "echo", "append", "mkdir", "md", "rm", "del", "erase", "rmdir", "rd",
    "cp", "copy", "mv", "move", "ren", "touch", "head", "tail", "wc", "grep", "findstr", "tree", "history", "which", "where", "clear", "cls", "ver", "whoami", "hostname", "uname",
    "computerinfo", "systeminfo", "get-item", "get-volume", "cmp", "fc", "properties", "du", "ps", "tasklist", "kill", "taskkill", "mem", "free", "sysinfo", "sync", "fsck", "stat", "chmod", "quota", "snapshot", "snapshots", "find",
    "ifconfig", "ipconfig", "ip", "nslookup", "ping", "ping6", "http", "https", "netdiag", "tcpsend", "random", "drives", "df", "audit", "devices", "lspci", "security", "topology", "kmodules", "kevents", "uptime", "shutdown", "reboot", "run", "native", "compat", "mixrun", "mixsuite",
    "get-location", "set-location", "get-childitem", "get-content", "get-process", "clear-host"];

// Copy into an entirely new tree. No overwrite, no recursive deletion on failure.
fn copy_tree(src: &str, dst: &str, depth: usize, budget: &mut usize) -> Result<(), i64> {
    if depth > 32 || *budget == 0 { return Err(-7); }
    *budget -= 1; yield_now();
    if src.eq_ignore_ascii_case(dst) || dst.to_ascii_lowercase().starts_with(&format!("{}/",src.trim_end_matches('/').to_ascii_lowercase())) { return Err(-22); }
    let info = stat(src)?;
    if info.contains(" kind=file ") { return copy_file_new(src,dst); }
    // Snapshot listing before creating the destination.
    let entries = readdir(src)?;
    mkdir(dst)?;
    for line in entries.lines() {
        let (name, _) = line.split_once('\t').ok_or(-5i64)?;
        let name = name.trim_end_matches('/');
        if name.is_empty() || name == "." || name == ".." || name.contains('/') { return Err(-5); }
        copy_tree(&format!("{}/{}",src.trim_end_matches('/'),name),&format!("{}/{}",dst.trim_end_matches('/'),name),depth+1,budget)?;
    }
    Ok(())
}

// Logical file sizes, not allocated blocks. Bounded traversal, no partial success.
fn usage(path: &str, depth: usize, budget: &mut usize) -> Result<(u64,u64), i64> {
    if depth > 32 || *budget == 0 { return Err(-7); }
    *budget -= 1; yield_now();
    let info = stat(path)?;
    if info.contains(" kind=file ") {
        let n = info.split_whitespace().find_map(|v| v.strip_prefix("size=")).and_then(|v| v.parse::<u64>().ok()).ok_or(-5i64)?;
        return Ok((n,1));
    }
    let mut bytes = 0u64; let mut files = 0u64;
    for line in readdir(path)?.lines() {
        let (name, _) = line.split_once('\t').ok_or(-5i64)?;
        let name = name.trim_end_matches('/');
        if name.is_empty() || name == "." || name == ".." || name.contains('/') { return Err(-5); }
        let (b,f) = usage(&format!("{}/{}",path.trim_end_matches('/'),name),depth+1,budget)?;
        bytes = bytes.checked_add(b).ok_or(-75i64)?; files = files.checked_add(f).ok_or(-75i64)?;
    }
    Ok((bytes,files))
}

fn tree(dir: &str, pre: &str, depth: usize) {
    if depth > 6 { return; }
    let Ok(d) = readdir(dir) else { return; };
    let names: Vec<&str> = d.lines().filter_map(|l| l.split('\t').next()).collect();
    for (i, n) in names.iter().enumerate() {
        let last = i + 1 == names.len();
        println!("{}{} {}", pre, if last { "`--" } else { "|--" }, n);
        if let Some(sub) = n.strip_suffix('/') { tree(&format!("{}/{}", dir.trim_end_matches('/'), sub), &format!("{}{}", pre, if last { "    " } else { "|   " }), depth + 1); }
    }
}

fn redraw_line(prompt: &str, line: &str, cursor: usize) {
    print!("\r\x1b[2K{}{}", prompt, line);
    let back = line.len().saturating_sub(cursor);
    if back > 0 { print!("\x1b[{}D", back); }
}

/// Interactive line editor (raw console input): Tab completion, history, Ctrl shortcuts.
fn edit_line(cwd: &str, hist: &mut Vec<String>, linux: bool) -> String {
    let _ = raw_input(true);
    let mut prompt = if linux {format!("{}$ ",cwd)} else {format!("{}> ",cwd)};
    let mut prefix = String::new();
    print!("{}", prompt);
    let mut line = String::new(); let mut h = hist.len(); let mut esc = 0u8; let mut seq = String::new(); let mut cursor = 0usize; let mut b = [0u8; 64];
    loop {
        let n = match read(0, &mut b) { Ok(n) if n > 0 => n, _ => return String::new() };
        for &c in &b[..n] {
            if esc == 1 { esc = if c == b'[' { seq.clear(); 2 } else if c == b'O' { 3 } else { 0 }; if esc != 0 { continue; } }
            if esc == 3 { esc = 0; continue; }
            if esc == 2 {
                if (b'0'..=b'9').contains(&c) || c == b';' { if seq.len() < 16 { seq.push(c as char); } else { esc = 0; } continue; }
                esc = 0;
                match (seq.as_str(), c) {
                    ("", b'A') if h > 0 && prefix.is_empty() => { h -= 1; line = hist[h].chars().filter(|c| c.is_ascii()).collect(); cursor = line.len(); }
                    ("", b'B') if h < hist.len() && prefix.is_empty() => { h += 1; line = hist.get(h).map(|v| v.chars().filter(|c| c.is_ascii()).collect()).unwrap_or_default(); cursor = line.len(); }
                    ("", b'D') => cursor = cursor.saturating_sub(1),
                    ("", b'C') => cursor = (cursor + 1).min(line.len()),
                    ("1;5", b'D') => { while cursor > 0 && line.as_bytes()[cursor-1].is_ascii_whitespace() { cursor -= 1; } while cursor > 0 && !line.as_bytes()[cursor-1].is_ascii_whitespace() { cursor -= 1; } }
                    ("1;5", b'C') => { while cursor < line.len() && !line.as_bytes()[cursor].is_ascii_whitespace() { cursor += 1; } while cursor < line.len() && line.as_bytes()[cursor].is_ascii_whitespace() { cursor += 1; } }
                    ("", b'H') | ("1", b'~') => cursor = 0,
                    ("", b'F') | ("4", b'~') => cursor = line.len(),
                    ("3", b'~') if cursor < line.len() => { line.remove(cursor); }
                    _ => {}
                }
                redraw_line(&prompt, &line, cursor); continue;
            }
            match c {
                0x1b => esc = 1,
                b'\n' | b'\r' => {
                    println!();
                    let mut full=prefix.clone(); full.push_str(&line);
                    if full.len()>16384 {println!("posixlist: input limit exceeded");return String::new();}
                    if full.trim_start().strip_prefix("posixlist ").or_else(|| if linux && shell_posix::implicit_list(&full) {Some(full.as_str())} else {None}).is_some_and(shell_posix::needs_more) {
                        prefix=full;prefix.push('\n');line.clear();cursor=0;prompt=String::from("> ");print!("{}",prompt);continue;
                    }
                    return full;
                }
                0x08 | 0x7f => { if cursor > 0 { cursor -= 1; line.remove(cursor); redraw_line(&prompt, &line, cursor); } }
                0x03 => { println!("^C"); return String::new(); }
                0x0c => { print!("\x0c"); redraw_line(&prompt, &line, cursor); }
                0x01 => { cursor = 0; redraw_line(&prompt, &line, cursor); }
                0x05 => { cursor = line.len(); redraw_line(&prompt, &line, cursor); }
                0x15 => { line.clear(); cursor = 0; redraw_line(&prompt, &line, cursor); }
                0x17 => { let keep = line[..cursor].trim_end().rfind(' ').map(|i| i + 1).unwrap_or(0); line.replace_range(keep..cursor, ""); cursor = keep; redraw_line(&prompt, &line, cursor); }
                b'\t' if cursor == line.len() => { let add = if prefix.is_empty() {complete(cwd, &line)} else {String::new()}; if !add.is_empty() && line.len()+add.len() <= 16384 && add.is_ascii() { line.push_str(&add); cursor = line.len(); redraw_line(&prompt, &line, cursor); } }
                c if (0x20..0x7f).contains(&c) && line.len() < 16384 => { line.insert(cursor, c as char); cursor += 1; redraw_line(&prompt, &line, cursor); }
                _ => {}
            }
        }
    }
}

/// Text to append for Tab: the longest common extension of the matching command (first word) or path; lists choices when ambiguous.
fn complete(cwd: &str, line: &str) -> String {
    let word = line.rsplit(' ').next().unwrap_or("");
    let first = !line.contains(' ');
    let (cands, part): (Vec<String>, &str) = if first && !word.contains('/') {
        let mut v: Vec<String> = COMMANDS.iter().chain(shell_compat::COMMANDS.iter()).chain(shell_managed::COMMANDS.iter()).chain(shell_providers::COMMANDS.iter()).chain(shell_objects::COMMANDS.iter()).chain(shell_admin::COMMANDS.iter()).chain(shell_coreutils::COMMANDS.iter()).chain(shell_dos::COMMANDS.iter()).chain(hkos_rt::nettools::COMMANDS.iter()).filter(|c| **c != "netdiag-help").filter(|c| c.starts_with(&word.to_ascii_lowercase())).map(|c| format!("{} ", c)).collect();
        if let Ok(d) = readdir("/bin") { for l in d.lines() { if let Some(n) = l.split('\t').next() { if n.starts_with(word) && !v.iter().any(|x| x.trim() == n) { v.push(format!("{} ", n)); } } } }
        (v, word)
    } else {
        let w = word.replace('\\', "/");
        let (dir, pre) = match w.rfind('/') { Some(i) => (&w[..i + 1], &w[i + 1..]), None => ("", w.as_str()) };
        let full = if dir.is_empty() { cwd.to_string() } else { resolve(cwd, dir) };
        let entries = readdir(&full).unwrap_or_default();
        let v: Vec<String> = entries.lines().filter_map(|l| l.split('\t').next()).filter(|n| n.starts_with(pre)).map(|n| if n.ends_with('/') { n.to_string() } else { format!("{} ", n) }).collect();
        let pre_len = pre.len();
        let v: Vec<String> = v.into_iter().map(|n| format!("{}{}", &word[..word.len() - pre_len], n)).collect();
        (v, word)
    };
    if cands.is_empty() { return String::new(); }
    let mut common = cands[0].clone();
    for c in &cands[1..] { while !c.starts_with(&common) { common.pop(); } }
    if common.len() > part.len() { return common[part.len()..].to_string(); }
    if cands.len() > 1 { println!(); for c in &cands { print!("{}  ", c.trim_end()); } println!(); print!("{}> {}", cwd, line); }
    String::new()
}

fn ip_after(info: &str, key: &str) -> Option<[u8; 4]> {
    let w = info.split_whitespace().skip_while(|w| *w != key).nth(1)?;
    let p: Vec<u8> = w.split('.').filter_map(|x| x.parse().ok()).collect();
    if p.len() == 4 { Some([p[0], p[1], p[2], p[3]]) } else { None }
}
/// Step-by-step network check: each line is PASS/FAIL with the reason, so the first failing layer is obvious.
fn netdiag() {
    let info = net_info();
    let mut fails = 0;
    let mut check = |name: &str, r: Result<String, String>| match r { Ok(m) => println!("PASS  {:<10} {}", name, m), Err(m) => { fails += 1; println!("FAIL  {:<10} {}", name, m) } };
    check("adapter", if info.contains("link up") { Ok(info.lines().next().unwrap_or("").trim().to_string()) } else { Err(info.lines().next().unwrap_or("no adapter").trim().to_string()) });
    let ip = ip_after(&info, "inet");
    check("address", ip.map(|i| format!("{}.{}.{}.{} (DHCP)", i[0], i[1], i[2], i[3])).ok_or_else(|| "no IPv4 address from DHCP".to_string()));
    match ip_after(&info, "gateway") { Some(g) => check("gateway", ping(g, 2000).map(|us| format!("{}.{}.{}.{} replied in {}.{:03} ms", g[0], g[1], g[2], g[3], us / 1000, us % 1000)).map_err(|e| format!("no reply ({})", errname(e)))), None => check("gateway", Err("unknown".into())) }
    // IPv6 is optional on many networks: report it, but only fail when a router was found and does not answer.
    let g6 = info.split_whitespace().skip_while(|w| *w != "gateway6").nth(1).and_then(parse_ip6);
    match (info.contains("(SLAAC"), g6) {
        (true, Some(g)) => check("ipv6", ping6(g, 2000).map(|us| format!("SLAAC address; router replied in {}.{:03} ms", us / 1000, us % 1000)).map_err(|e| format!("router did not answer ping6 ({})", errname(e)))),
        _ => println!("INFO  {:<10} {}", "ipv6", if info.contains("link-local") { "link-local only (no IPv6 router on this network)" } else { "not started" }),
    }
    let dns = dns_resolve("example.com");
    check("dns", dns.map(|i| format!("example.com -> {}.{}.{}.{}", i[0], i[1], i[2], i[3])).map_err(|e| format!("lookup failed ({})", errname(e))));
    check("clock", match time_unix() { Ok(t) if t >= hkos_rt::tls::MIN_SANE_TIME => Ok(format!("unix time {}", t)), Ok(t) => Err(format!("clock looks unset ({})", t)), Err(e) => Err(errname(e).to_string()) });
    let mut rb = [0u8; 32];
    check("random", getrandom(&mut rb).map(|_| "secure random available for TLS keys".to_string()).map_err(|_| "secure random refused (entropy degraded: no working hardware RNG), so TLS cannot start".to_string()));
    if let Ok(i) = dns { check("tcp", TcpStream::connect(i, 443, 5000).map(|_| "example.com:443 accepted".to_string()).map_err(|e| format!("connect failed ({})", errname(e)))); }
    check("https", hkos_rt::tls::get("example.com/", 1024 * 1024, 10_000).map(|r| format!("HTTP {} over {} with verified certificate", r.status, r.tls_version)));
    println!("{}", if fails == 0 { "All network checks passed." } else { "Some network checks failed; the first FAIL line is the layer to look at." });
}

/// IPv6 text form (full or with one "::"), no zone or embedded IPv4.
fn parse_ip6(s: &str) -> Option<[u8; 16]> {
    if !s.contains(':') || s.matches("::").count() > 1 { return None; }
    let groups = |p: &str| -> Option<Vec<u16>> { if p.is_empty() { return Some(Vec::new()); } p.split(':').map(|g| if g.is_empty() || g.len() > 4 { None } else { u16::from_str_radix(g, 16).ok() }).collect() };
    let (head, tail) = match s.split_once("::") { Some((h, t)) => (groups(h)?, Some(groups(t)?)), None => (groups(s)?, None) };
    let mut w = [0u16; 8];
    match tail { None => { if head.len() != 8 { return None; } w.copy_from_slice(&head); } Some(t) => { if head.len() + t.len() > 7 { return None; } w[..head.len()].copy_from_slice(&head); w[8 - t.len()..].copy_from_slice(&t); } }
    let mut a = [0u8; 16]; for i in 0..8 { a[2 * i..2 * i + 2].copy_from_slice(&w[i].to_be_bytes()); } Some(a)
}

// Header inspection only; never execute an image to identify it.
fn inspect_executable(path: &str) {
    let h = match open(path, 0) { Ok(h) => h, Err(e) => { println!("compat: {}", errname(e)); return; } };
    let mut b = [0u8; 4096]; let mut n = 0;
    while n < b.len() { match read(h, &mut b[n..]) { Ok(0) => break, Ok(k) => n += k, Err(e) => { let _ = close(h); println!("compat: {}", errname(e)); return; } } }
    let _ = close(h); let b = &b[..n];
    let u16at = |o: usize| b.get(o..o+2).map(|v| u16::from_le_bytes([v[0],v[1]]));
    let u32at = |o: usize| b.get(o..o+4).map(|v| u32::from_le_bytes([v[0],v[1],v[2],v[3]]));
    if b.starts_with(b"\x7fELF") {
        if b.len() < 20 { println!("Truncated ELF header"); return; }
        let machine = match b[5] { 1 => u16at(18), 2 => Some(u16::from_be_bytes([b[18], b[19]])), _ => None };
        println!("ELF class={:?} machine={:?} byte_order={}; runtime qualification required", b.get(4), machine, b[5]);
    } else if b.starts_with(b"MZ") {
        if let Some(o) = u32at(60).map(|v| v as usize).filter(|&v| v <= 3800) {
            if b.get(o..o+4) == Some(b"PE\0\0") {
                let magic = u16at(o+24); println!("PE machine={:?} optional_magic={:?}", u16at(o+4), magic);
                let dirs = match magic { Some(0x20b) => 112, Some(0x10b) => 96, _ => return };
                let opt = o+24; let size = u16at(o+20).unwrap_or(0) as usize;
                if size < dirs || opt + size > b.len() { println!("Incomplete PE optional header"); return; }
                let count = u32at(opt+dirs-4).unwrap_or(0) as usize;
                for (i,name) in [(9,"static TLS"),(13,"delay imports"),(14,"CLR/.NET")] {
                    if i < count && dirs+(i+1)*8 <= size && u32at(opt+dirs+i*8).unwrap_or(0) != 0 { println!("requires {}",name); }
                }
                println!("Header identification only; runtime qualification required"); return;
            }
        }
        println!("MZ: DOS or extended executable; unsupported or header outside inspection window");
    } else if b.starts_with(b"#!") { println!("Interpreter script; requires installed interpreter"); }
    else { println!("Unknown format (DOS COM has no reliable magic)"); }
}

fn native_pipe_test() -> i32 {
    let (r,w) = match pipe_create() { Ok(v)=>v, Err(e)=>{println!("pipe create: {}",errname(e));return 1;} };
    let sent = write(w,b"HKOS");
    let closed = close(w);
    let mut b=[0u8;4];
    let ok = matches!(sent,Ok(4)) && closed.is_ok() && matches!(read(r,&mut b),Ok(4)) && &b==b"HKOS" && matches!(read(r,&mut b),Ok(0));
    let cleanup=close(r).is_ok();
    if ok && cleanup {println!("PASS native pipe data and EOF");0} else {println!("FAIL native pipe");1}
}

fn native_fd_test() -> i32 {
    let (r,w) = match pipe_create() { Ok(v)=>v, Err(e)=>{println!("fdtest: {}",errname(e));return 1;} };
    let same = dup2(w,w) == Ok(w);
    // Replace the read endpoint only after checking invalid target rejection.
    let invalid = dup2(w,256).is_err();
    let replaced = dup2(w,r) == Ok(r);
    let mut b = [0u8;1];
    let denied = replaced && read(r,&mut b).is_err();
    let a = close(r).is_ok(); let c = close(w).is_ok();
    if same && invalid && replaced && denied && a && c { println!("PASS descriptor duplication and rights"); 0 } else { println!("FAIL descriptor duplication"); 1 }
}

// HKBrowser preview: bounded HTTPS source viewer, never execute remote content.
fn hkbrowser_preview(url: &str) {
    let url = url.trim();
    if !url.starts_with("https://") || url.len() > 2048 || url.bytes().any(|b| b <= 32 || b >= 127) {
        println!("HKBrowser preview: hkbrowser https://example.com/"); return;
    }
    let start = sysinfo().uptime_ms;
    let mut current = String::from(url);
    let mut visited = Vec::new();
    let result = loop {
    if visited.len() >= 6 || visited.contains(&current) { println!("HKBrowser: redirect limit or loop"); return; }
    visited.push(current.clone());
    let mut last = sysinfo().uptime_ms;
    let mut previous = 0usize;
    let response = hkos_rt::tls::get_progress(&current, 2 * 1024 * 1024, 30000, Family::Any, |bytes, total| {
        let now = sysinfo().uptime_ms;
        let dt = now.saturating_sub(last);
        if dt < 250 { return; }
        let speed = (bytes.saturating_sub(previous) as u64).saturating_mul(1000) / dt.max(1);
        if let Some(n) = total.filter(|n| *n > 0) {
            print!("\r\x1b[2K{}% | {} KiB | {} KiB/s", (bytes.saturating_mul(100)/n).min(100), bytes/1024, speed/1024);
        } else { print!("\r\x1b[2K{} KiB | {} KiB/s", bytes/1024, speed/1024); }
        last = now; previous = bytes;
    });
    print!("\r\x1b[2K");
    if let Ok(ref r) = response {
        if matches!(r.status, 301 | 302 | 303 | 307 | 308) {
            let location = r.head.lines().filter_map(|line| line.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("location")).map(|(_, v)| v.trim());
            let Some(target) = location.and_then(|v| browser_redirect(&current, v)) else { println!("HKBrowser: unsupported or unsafe redirect"); return; };
            current = target;
            continue;
        }
    }
    break response;
    };
    match result {
        Ok(r) => {
            println!("HKBrowser | HTTP {} | {} bytes | {} ms", r.status, r.body.len(), sysinfo().uptime_ms.saturating_sub(start));
            // Never send remote terminal escapes, control codes or binary data to the console.
            let textual = r.head.lines().any(|l| {
                let lower = l.to_ascii_lowercase();
                lower.starts_with("content-type:") && (lower.contains("text/") || lower.contains("application/json"))
            });
            if !textual { println!("Non-text response: preview unavailable."); return; }
            let mut out = String::new();
            for &b in r.body.iter().take(16384) {
                match b { b'\n' => out.push('\n'), b'\r' => {}, b'\t' => out.push(' '), 32..=126 => out.push(b as char), _ => out.push('?') }
            }
            println!("{}", out);
            if r.body.len() > 16384 { println!("[Preview limited to 16 KiB]"); }
        }
        Err(_) => println!("HKBrowser: HTTPS request failed (check network, clock and certificate trust)."),
    }
}

// Only HTTPS absolute and origin-relative redirects; never downgrade TLS.
fn browser_redirect(base: &str, location: &str) -> Option<String> {
    let location = location.split('#').next()?;
    if location.is_empty() || location.len() > 2048 || location.bytes().any(|b| b <= 32 || b >= 127 || b == b'\\') { return None; }
    let target = if location.starts_with("https://") { String::from(location) }
    else if location.starts_with('/') && !location.starts_with("//") {
        let origin = base.strip_prefix("https://")?.split('/').next()?;
        format!("https://{}{}", origin, location)
    } else { return None; };
    if target.len() > 2048 || hkos_rt::tls::parse_url(&target).is_err() { return None; }
    Some(target)
}
