//! Run with rustc --edition 2021 --test tools/clr_host.rs
extern crate alloc;
#[path = "../kernel/src/pure/clr_runtime.rs"]
mod clr_runtime;
use clr_runtime::*;
use std::sync::atomic::{AtomicU64, Ordering};

fn program(main: Vec<u8>, worker: Vec<u8>) -> CilAssembly {
    let mut a = CilAssembly::new();
    for (token, code) in [(1, main), (2, worker)] {
        a.add_method(
            token,
            CilMethod {
                name: format!("method{token}"),
                arg_count: 0,
                local_count: 2,
                code,
            },
        );
    }
    a.callbacks.insert(2, ());
    a.static_ints.insert(1, 0);
    for (id, op) in [
        (3, RuntimeOp::DelegateCtor(true)),
        (4, RuntimeOp::ThreadCtor),
        (5, RuntimeOp::Start),
        (6, RuntimeOp::Join),
        (7, RuntimeOp::Delay),
        (8, RuntimeOp::Wait),
        (9, RuntimeOp::IsCompleted),
        (10, RuntimeOp::CurrentId),
    ] {
        a.register_intrinsic(id, IntrinsicMethod::Runtime(op));
    }
    a
}
fn thread() -> Vec<u8> {
    // null, ldftn worker, new ThreadStart, new Thread
    vec![
        0x14, 0xfe, 6, 2, 0, 0, 0, 0x73, 3, 0, 0, 0, 0x73, 4, 0, 0, 0,
    ]
}
#[test]
fn rejects_start_twice_and_join_before_start() {
    for suffix in [
        &[0x25, 0x6f, 5, 0, 0, 0, 0x6f, 5, 0, 0, 0, 0x2a][..],
        &[0x6f, 6, 0, 0, 0, 0x2a],
    ] {
        let mut code = thread();
        code.extend_from_slice(suffix);
        let a = program(code, vec![0x2a]);
        let mut pal = CoreClrPal::new();
        assert_eq!(
            CilInterpreter::new(&mut pal, &a).execute_method(1, &[]),
            Err(CilError::TypeMismatch)
        );
    }
}
#[test]
fn worker_failure_restores_caller() {
    let mut code = thread();
    code.extend_from_slice(&[0x25, 0x6f, 5, 0, 0, 0, 0x6f, 6, 0, 0, 0, 0x2a]);
    let a = program(code, vec![0x17, 0x16, 0x5b, 0x2a]);
    let mut pal = CoreClrPal::new();
    let tid = pal.pal_current_thread_id();
    assert_eq!(
        CilInterpreter::new(&mut pal, &a).execute_method(1, &[]),
        Err(CilError::DivisionByZero)
    );
    assert_eq!(pal.pal_current_thread_id(), tid);
}
#[test]
fn deadlines_do_not_block_creation_or_restart_on_wait() {
    static CLOCK: AtomicU64 = AtomicU64::new(0);
    let code = vec![
        0x1f, 75, 0x28, 7, 0, 0, 0, 0x0a, 0x06, 0x6f, 9, 0, 0, 0, 0x0b, 0x06, 0x6f, 8, 0, 0, 0,
        0x06, 0x6f, 8, 0, 0, 0, 0x07, 0x2a,
    ];
    let a = program(code, vec![]);
    let mut pal = CoreClrPal::new();
    let mut vm = CilInterpreter::new(&mut pal, &a);
    vm.clock = Some(|| CLOCK.load(Ordering::Relaxed));
    vm.sleep = Some(|ms| {
        CLOCK.fetch_add(ms, Ordering::Relaxed);
    });
    assert_eq!(vm.execute_method(1, &[]), Ok(Some(CilValue::Int32(0))));
    assert_eq!(CLOCK.load(Ordering::Relaxed), 75);
}
#[test]
fn queued_thread_runs_before_join() {
    let mut code = thread();
    code.extend_from_slice(&[0x6f, 5, 0, 0, 0]);
    code.extend_from_slice(&[0; 40]);
    code.extend_from_slice(&[0x7e, 1, 0, 0, 0, 0x2a]);
    let a = program(code, vec![0x17, 0x80, 1, 0, 0, 0, 0x2a]);
    let mut pal = CoreClrPal::new();
    assert_eq!(
        CilInterpreter::new(&mut pal, &a).execute_method(1, &[]),
        Ok(Some(CilValue::Int32(1)))
    );
}

#[test]
fn lookup_distinguishes_missing_and_ambiguous_names() {
    let code = vec![2, 3, 0x6f, 11, 0, 0, 0, 0x2a];
    let mut a = program(code, vec![]);
    a.register_intrinsic(11, IntrinsicMethod::Runtime(RuntimeOp::GetMethod));
    a.public_methods.insert((23, "Shared".into()), None);
    a.public_methods.insert((24, "Shared".into()), Some(2));
    let mut pal = CoreClrPal::new();
    let mut vm = CilInterpreter::new(&mut pal, &a);
    let mut lookup = |owner, name: &str| {
        vm.execute_method(
            1,
            &[
                CilValue::Runtime(RuntimeValue::Type(owner)),
                CilValue::String(name.into()),
            ],
        )
    };
    assert_eq!(lookup(23, "Unknown"), Ok(Some(CilValue::Null)));
    assert_eq!(lookup(23, "Shared"), Err(CilError::TypeMismatch));
    assert_eq!(
        lookup(24, "Shared"),
        Ok(Some(CilValue::Runtime(RuntimeValue::Method(24, 2))))
    );
}
#[test]
fn ordinary_leave_is_not_a_branch() {
    let a = program(vec![0xde, 0, 0x2a], vec![]);
    let mut pal = CoreClrPal::new();
    assert_eq!(
        CilInterpreter::new(&mut pal, &a).execute_method(1, &[]),
        Err(CilError::InvalidOpcode(0xde))
    );
}
