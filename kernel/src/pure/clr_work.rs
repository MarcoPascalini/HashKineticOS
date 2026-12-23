//! Cooperative dispatch for parameterless static delegates. Jobs share one
//! interpreter, its static storage, instruction budget and recursion limit.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeValue {
    Handle(u32),
    Method(u32, u32),
    Type(u32),
    Pointer(u32),
    Delegate(u32, bool),
    Job(usize),
    Awaiter(usize),
    Machine(usize),
    Builder(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeOp {
    TypeFromHandle,
    GetMethod,
    DeclaringType,
    Invoke,
    Name,
    FullName,
    Namespace,
    CurrentId,
    DelegateCtor(bool),
    ThreadCtor,
    Start,
    Join,
    Run,
    Wait,
    Delay,
    IsCompleted,
    Sleep,
    BuilderCreate,
    BuilderTask,
    BuilderStart(u32),
    Suspend(u32),
    Complete,
    GetAwaiter,
    OnCompleted,
    GetResult,
    AwaiterCompleted,
    AssemblyObject,
    AssemblyLocation,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Created,
    After(usize),
    Ready,
    Running,
    Deadline(u64),
    Done,
}
pub(super) struct Job {
    target: u32,
    machine: Option<usize>,
    thread: bool,
    state: State,
}

impl CilInterpreter<'_> {
    fn refresh(&mut self) {
        let now = self.clock.map(|clock| clock());
        for i in 0..self.jobs.len() {
            match self.jobs[i].state {
                State::Deadline(end) if now.is_some_and(|t| t >= end) => {
                    self.jobs[i].state = State::Done
                }
                State::After(parent) if self.jobs[parent].state == State::Done => {
                    self.jobs[i].state = State::Ready
                }
                _ => {}
            }
        }
    }

    fn resume_machine(
        &mut self,
        id: usize,
        depth: usize,
        steps: &mut usize,
    ) -> Result<(), CilError> {
        let job = &mut self.jobs[id];
        let machine = job.machine.ok_or(CilError::TypeMismatch)?;
        job.state = State::Running;
        let target = job.target;
        self.exec_frame(
            target,
            &[CilValue::Runtime(RuntimeValue::Machine(machine))],
            depth + 1,
            steps,
        )?;
        if !matches!(self.jobs[id].state, State::After(_) | State::Done) {
            return Err(CilError::TypeMismatch);
        }
        Ok(())
    }

    fn wait_job(&mut self, id: usize, depth: usize, steps: &mut usize) -> Result<(), CilError> {
        if depth >= self.max_depth {
            return Err(CilError::RecursionLimitExceeded);
        }
        loop {
            self.refresh();
            match self.jobs.get(id).ok_or(CilError::TypeMismatch)?.state {
                State::Done => return Ok(()),
                State::After(parent) => self.wait_job(parent, depth + 1, steps)?,
                _ => self.dispatch(id, depth, steps)?,
            }
        }
    }

    fn dispatch(&mut self, id: usize, depth: usize, steps: &mut usize) -> Result<(), CilError> {
        if depth >= self.max_depth {
            return Err(CilError::RecursionLimitExceeded);
        }
        let job = self.jobs.get_mut(id).ok_or(CilError::TypeMismatch)?;
        match job.state {
            State::Done => return Ok(()),
            State::Deadline(end) => {
                let clock = self.clock.ok_or(CilError::TypeMismatch)?;
                while clock() < end {
                    self.refresh();
                    if *steps >= self.max_steps {
                        return Err(CilError::StepLimitExceeded);
                    }
                    *steps += 1;
                    if let Some(i) = self.jobs.iter().position(|j| j.state == State::Ready) {
                        self.dispatch(i, depth + 1, steps)?;
                    } else {
                        if clock() >= end {
                            break;
                        }
                        self.sleep.ok_or(CilError::TypeMismatch)?(
                            end.saturating_sub(clock()).min(50),
                        );
                    }
                }
                self.jobs[id].state = State::Done;
                return Ok(());
            }
            State::Ready => job.state = State::Running,
            _ => return Err(CilError::TypeMismatch),
        }
        if job.machine.is_some() {
            return self.resume_machine(id, depth, steps);
        }
        let target = job.target;
        let old = self.pal.current_tid;
        let tid = self
            .pal
            .pal_create_thread(if job.thread { "Thread" } else { "Task" });
        self.pal.current_tid = tid;
        if let Some(info) = self.pal.threads.get_mut(&tid) {
            info.state = PalThreadState::Running
        }
        let result = self.exec_frame(target, &[], depth + 1, steps);
        self.pal.current_tid = old;
        self.pal
            .pal_complete_thread(tid, if result.is_ok() { 0 } else { 1 })
            .map_err(|_| CilError::TypeMismatch)?;
        self.jobs[id].state = State::Done;
        result.map(|_| ())
    }

    pub(super) fn poll_worker(&mut self, depth: usize, steps: &mut usize) -> Result<(), CilError> {
        self.refresh();
        if let Some(i) = self.jobs.iter().position(|j| j.state == State::Ready) {
            self.dispatch(i, depth, steps)?
        }
        Ok(())
    }
    pub(super) fn finish_threads(&mut self, steps: &mut usize) -> Result<(), CilError> {
        while let Some(i) = self
            .jobs
            .iter()
            .position(|j| j.thread && j.state == State::Ready)
        {
            self.dispatch(i, 0, steps)?
        }
        Ok(())
    }
    pub(super) fn invoke_runtime(
        &mut self,
        action: RuntimeOp,
        op: u8,
        stack: &mut Vec<CilValue>,
        depth: usize,
        steps: &mut usize,
    ) -> Result<(), CilError> {
        use CilValue::Runtime;
        use RuntimeOp::*;
        use RuntimeValue as V;
        let bad = CilError::TypeMismatch;
        if (op == 0x73) != matches!(action, ThreadCtor | DelegateCtor(_))
            || (op == 0x6f && matches!(action, TypeFromHandle | Run | Delay | CurrentId | Sleep))
        {
            return Err(bad);
        }
        match action {
            BuilderCreate => {
                if self.jobs.len() >= 1024 {
                    return Err(CilError::ResourceLimit);
                }
                stack.push(Runtime(V::Builder(self.jobs.len())));
                self.jobs.push(Job {
                    target: 0,
                    machine: None,
                    state: State::Created,
                    thread: false,
                });
            }
            BuilderStart(target) => {
                let Some(Runtime(V::Machine(machine))) = stack.pop() else {
                    return Err(bad);
                };
                let Some(Runtime(V::Builder(id))) = stack.pop() else {
                    return Err(bad);
                };
                let job = self.jobs.get_mut(id).ok_or(bad)?;
                if job.state != State::Created || machine >= self.machines.len() {
                    return Err(bad);
                }
                job.target = target;
                job.machine = Some(machine);
                self.resume_machine(id, depth, steps)?;
            }
            Suspend(target) => {
                let Some(Runtime(V::Machine(machine))) = stack.pop() else {
                    return Err(bad);
                };
                let Some(Runtime(V::Awaiter(parent))) = stack.pop() else {
                    return Err(bad);
                };
                let Some(Runtime(V::Builder(id))) = stack.pop() else {
                    return Err(bad);
                };
                if parent >= self.jobs.len() || id == parent {
                    return Err(bad);
                }
                let job = self.jobs.get_mut(id).ok_or(bad)?;
                if job.machine != Some(machine)
                    || job.state != State::Running
                    || job.target != target
                {
                    return Err(bad);
                }
                job.state = State::After(parent);
            }
            BuilderTask | Complete => {
                let Some(Runtime(V::Builder(id))) = stack.pop() else {
                    return Err(bad);
                };
                let job = self.jobs.get_mut(id).ok_or(bad)?;
                if job.machine.is_none() {
                    return Err(bad);
                }
                if action == Complete {
                    if job.state != State::Running {
                        return Err(bad);
                    }
                    job.state = State::Done;
                } else {
                    stack.push(Runtime(V::Job(id)))
                }
            }
            GetAwaiter => {
                let Some(Runtime(V::Job(i))) = stack.pop() else {
                    return Err(bad);
                };
                if self.jobs.get(i).ok_or(bad)?.thread {
                    return Err(bad);
                }
                stack.push(Runtime(V::Awaiter(i)));
            }
            OnCompleted => {
                let Some(Runtime(V::Delegate(target, false))) = stack.pop() else {
                    return Err(bad);
                };
                let Some(Runtime(V::Awaiter(i))) = stack.pop() else {
                    return Err(bad);
                };
                if i >= self.jobs.len() || self.jobs.len() >= 1024 {
                    return Err(bad);
                }
                self.jobs.push(Job {
                    machine: None,
                    target,
                    thread: false,
                    state: State::After(i),
                });
            }
            GetResult | AwaiterCompleted => {
                let Some(Runtime(V::Awaiter(i))) = stack.pop() else {
                    return Err(bad);
                };
                if action == GetResult {
                    self.wait_job(i, depth, steps)?
                } else {
                    self.refresh();
                    stack.push(CilValue::Int32(
                        (self.jobs.get(i).ok_or(bad)?.state == State::Done) as i32,
                    ));
                }
            }
            GetMethod => {
                let Some(CilValue::String(name)) = stack.pop() else {
                    return Err(bad);
                };
                let Some(Runtime(V::Type(owner))) = stack.pop() else {
                    return Err(bad);
                };
                stack.push(match self.assembly.public_methods.get(&(owner, name)) {
                    None => CilValue::Null,
                    Some(Some(method)) => Runtime(V::Method(owner, *method)),
                    Some(None) => return Err(bad),
                });
            }
            DeclaringType => {
                let Some(Runtime(V::Method(owner, _))) = stack.pop() else {
                    return Err(bad);
                };
                stack.push(Runtime(V::Type(owner)));
            }
            Invoke => {
                if !matches!(stack.pop(), Some(CilValue::Null))
                    || !matches!(stack.pop(), Some(CilValue::Null))
                {
                    return Err(bad);
                }
                let Some(Runtime(V::Method(_, token))) = stack.pop() else {
                    return Err(bad);
                };
                let result = self.exec_frame(token, &[], depth + 1, steps)?;
                stack.push(result.unwrap_or(CilValue::Null));
            }
            Name if matches!(stack.last(), Some(Runtime(V::Method(_, _)))) => {
                let Some(Runtime(V::Method(_, token))) = stack.pop() else {
                    return Err(bad);
                };
                let method = self.assembly.methods.get(&token).ok_or(bad)?;
                stack.push(CilValue::String(method.name.clone()));
            }
            TypeFromHandle => {
                let Some(Runtime(V::Handle(t))) = stack.pop() else {
                    return Err(bad);
                };
                stack.push(Runtime(V::Type(t)))
            }
            Name | FullName | Namespace => {
                let Some(Runtime(V::Type(t))) = stack.pop() else {
                    return Err(bad);
                };
                let (ns, name) = self.assembly.type_names.get(&t).ok_or(bad)?;
                stack.push(match action {
                    Namespace if ns.is_empty() => CilValue::Null,
                    Namespace => CilValue::String(ns.clone()),
                    FullName if !ns.is_empty() => {
                        CilValue::String(alloc::format!("{}.{}", ns, name))
                    }
                    _ => CilValue::String(name.clone()),
                });
            }
            CurrentId => stack.push(CilValue::Int32(self.pal.current_tid as i32)),
            AssemblyObject => stack.push(CilValue::Object(alloc::rc::Rc::new(
                core::cell::RefCell::new(ManagedObject {
                    type_token: 0,
                    fields: alloc::collections::BTreeMap::new(),
                }),
            ))),
            AssemblyLocation => {
                let _ = stack.pop().ok_or(CilError::StackUnderflow)?;
                stack.push(CilValue::String(String::from("file:///C:/KeePass/KeePass.exe")));
            }
            DelegateCtor(thread) => {
                let Some(Runtime(V::Pointer(t))) = stack.pop() else {
                    return Err(bad);
                };
                if !matches!(stack.pop(), Some(CilValue::Null)) {
                    return Err(bad);
                }
                stack.push(Runtime(V::Delegate(t, thread)));
            }
            Run | ThreadCtor | Delay | Sleep => {
                if self.jobs.len() >= 1024 {
                    return Err(bad);
                }
                let thread = action == ThreadCtor;
                let (target, state) = if matches!(action, Delay | Sleep) {
                    let Some(CilValue::Int32(ms @ 0..=60000)) = stack.pop() else {
                        return Err(bad);
                    };
                    (
                        0,
                        State::Deadline(self.clock.ok_or(bad)?().saturating_add(ms as u64)),
                    )
                } else {
                    let Some(Runtime(V::Delegate(t, kind))) = stack.pop() else {
                        return Err(bad);
                    };
                    if kind != thread {
                        return Err(bad);
                    }
                    (t, if thread { State::Created } else { State::Ready })
                };
                let id = self.jobs.len();
                self.jobs.push(Job {
                    machine: None,
                    target,
                    thread,
                    state,
                });
                if action == Sleep {
                    self.poll_worker(depth, steps)?;
                    self.dispatch(id, depth, steps)?;
                } else {
                    stack.push(Runtime(V::Job(id)))
                }
            }
            Start | Join | Wait | IsCompleted => {
                let Some(Runtime(V::Job(i))) = stack.pop() else {
                    return Err(bad);
                };
                let job = self.jobs.get_mut(i).ok_or(bad)?;
                if job.thread != matches!(action, Start | Join) {
                    return Err(bad);
                }
                match action {
                    Start if job.state == State::Created => job.state = State::Ready,
                    Start => return Err(bad),
                    IsCompleted => {
                        if let State::Deadline(end) = job.state {
                            if self.clock.ok_or(bad)?() >= end {
                                job.state = State::Done
                            }
                        }
                        stack.push(CilValue::Int32((job.state == State::Done) as i32));
                    }
                    _ => self.wait_job(i, depth, steps)?,
                }
            }
        }
        Ok(())
    }
}
