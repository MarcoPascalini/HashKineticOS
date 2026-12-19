// Host tests for the real Wayland packet decoder, input and compositor. Only transport and hardware are mocked.
// rustc --edition 2021 --test tools/menu_host.rs -o build/menu_host.exe
#![allow(dead_code)]
extern crate alloc;
extern crate self as hkos_kernel;
#[path = "../kernel/src/pure/win32_gui.rs"]
mod gui;
#[path = "../kernel/src/wayland_srv.rs"]
mod srv;
#[path = "../kernel/src/pure/wayland.rs"]
pub mod wayland;
use std::sync::Arc;
use sync::SpinLock;
mod sync {
    pub struct SpinLock<T>(std::sync::Mutex<T>);
    impl<T> SpinLock<T> {
        pub const fn new(x: T) -> Self {
            Self(std::sync::Mutex::new(x))
        }
        pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
            self.0.lock().unwrap()
        }
    }
}
mod fs {
    pub enum Kind {
        File(super::SpinLock<Data>),
        Other,
    }
    pub struct Data {
        pub bytes: Vec<u8>,
    }
    pub struct Node {
        pub kind: Kind,
    }
}
mod process {
    pub struct Handle {
        pub obj: Object,
    }
    pub enum Object {
        File(File),
        Other,
    }
    pub struct File {
        pub node: super::fs::Node,
    }
    pub struct Process;
    pub fn current() -> Option<Process> {
        None
    }
}
mod time {
    pub fn uptime_ms() -> u64 {
        100
    }
}
mod linux {
    use super::*;
    pub struct PipeEnd(pub SpinLock<Vec<u8>>);
    pub fn pipe_read(p: &PipeEnd, _: usize) -> Result<Vec<u8>, ()> {
        Ok(std::mem::take(&mut *p.0.lock()))
    }
    pub fn pipe_poll(p: &PipeEnd) -> (bool, bool, bool) {
        (!p.0.lock().is_empty(), true, false)
    }
    pub fn pipe_write(_: &process::Process, p: &PipeEnd, b: &[u8]) -> Result<usize, ()> {
        p.0.lock().extend_from_slice(b);
        Ok(b.len())
    }
}
fn events(bytes: &[u8]) -> Vec<(u32, u32, Vec<u32>)> {
    let mut out = vec![];
    let mut iter = bytes
        .chunks_exact(4)
        .map(|v| u32::from_le_bytes(v.try_into().unwrap()));
    while let Some(id) = iter.next() {
        let h = iter.next().unwrap();
        out.push((
            id,
            h & 65535,
            iter.by_ref().take((h >> 16) as usize / 4 - 2).collect(),
        ))
    }
    out
}
#[test]
fn popup_wire_input_and_pixels() {
    let rx = Arc::new(linux::PipeEnd(SpinLock::new(vec![])));
    let tx = Arc::new(linux::PipeEnd(SpinLock::new(vec![])));
    let mut bytes = vec![0u8; 256];
    bytes.extend_from_slice(&[255; 16]);
    let file = process::File {
        node: fs::Node {
            kind: fs::Kind::File(SpinLock::new(fs::Data { bytes })),
        },
    };
    let conn = srv::WaylandConn::new(
        rx.clone(),
        tx.clone(),
        Arc::new(SpinLock::new(std::collections::VecDeque::from([vec![
            process::Handle {
                obj: process::Object::File(file),
            },
        ]]))),
    );
    let send = |id: u32, op: u32, args: &[u32]| {
        let mut b = rx.0.lock();
        b.extend_from_slice(&id.to_le_bytes());
        b.extend_from_slice(&(((8 + 4 * args.len()) as u32) << 16 | op).to_le_bytes());
        for a in args {
            b.extend_from_slice(&a.to_le_bytes())
        }
    };
    send(1, 1, &[2]);
    for (n, iface, id) in [
        (1, "wl_compositor", 3),
        (2, "wl_shm", 4),
        (3, "xdg_wm_base", 5),
        (4, "wl_seat", 6),
    ] {
        let mut b = iface.as_bytes().to_vec();
        b.push(0);
        let mut args = vec![n, b.len() as u32];
        while b.len() % 4 != 0 {
            b.push(0)
        }
        args.extend(
            b.chunks_exact(4)
                .map(|v| u32::from_le_bytes(v.try_into().unwrap())),
        );
        args.extend([1, id]);
        send(2, 0, &args)
    }
    send(6, 0, &[7]);
    send(4, 0, &[8, 272]);
    send(8, 0, &[9, 0, 8, 8, 32, 1]);
    send(8, 0, &[10, 256, 2, 2, 8, 1]);
    send(3, 0, &[11]);
    send(5, 2, &[12, 11]);
    send(12, 1, &[13]);
    send(11, 1, &[9, 0, 0]);
    send(11, 6, &[]);
    send(3, 0, &[14]);
    send(5, 2, &[15, 14]);
    send(5, 1, &[16]);
    send(16, 1, &[2, 2]);
    send(16, 2, &[1, 2, 2, 2]);
    send(15, 2, &[17, 12, 16]);
    send(14, 1, &[10, 0, 0]);
    send(14, 6, &[]);
    conn.pump(&process::Process);
    let ev = events(&tx.0.lock());
    assert!(ev.contains(&(17, 0, vec![1, 2, 2, 2])), "{ev:?}");
    let windows = srv::snapshot_surfaces();
    assert_eq!(windows.len(), 1);
    let id = windows[0].conn_id;
    assert!(srv::surface_pixels(id, 11, |p, _, _| {
        assert_eq!(p[17], u32::MAX);
        assert_ne!(p[16], u32::MAX)
    }));
    srv::send_pointer_motion(id, 11, 2, 3);
    conn.pump(&process::Process);
    assert!(events(&tx.0.lock())
        .iter()
        .any(|(id, op, v)| *id == 7 && *op == 0 && v[1..] == [14, 256, 256]));
    srv::send_pointer_motion(id, 11, 6, 6);
    srv::send_pointer_button(id, 11, 272, true);
    conn.pump(&process::Process);
    assert!(events(&tx.0.lock()).contains(&(17, 1, vec![])));
    assert!(srv::surface_pixels(id, 11, |p, _, _| assert_ne!(
        p[17],
        u32::MAX
    )));
}
