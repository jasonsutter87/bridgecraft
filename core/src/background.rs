//! Work that goes on while the window does. On a computer each piece has a thread.
//! A page in a browser has only one, so there the pieces take turns: `turns` gives
//! them a little time in every frame, and nothing here ever waits.
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Condvar, MutexGuard};
use std::time::Duration;

/// What a step of the work says when it is done with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next { Again, /** Nothing to do for now. A thread has already waited by then. */ Rest, Stop }

pub use ways::*;

#[cfg(not(target_arch = "wasm32"))]
mod ways {
    use super::*;
    pub use std::thread::JoinHandle as Worker;

    /// Does something once. False if it couldn't be started; then `work` is dropped.
    pub fn once(name: &str, work: impl FnOnce() + Send + 'static) -> bool { std::thread::Builder::new().name(name.into()).spawn(work).is_ok() }
    /// Does the same step until it says `Stop`.
    pub fn keep(mut step: impl FnMut() -> Next + Send + 'static) -> Worker<()> { std::thread::spawn(move || while step() != Next::Stop {}) }
    /// What comes next, or what the step should say when there is nothing.
    pub fn take<T>(inbox: &Receiver<T>) -> Result<T, Next> { inbox.recv().map_err(|_| Next::Stop) }
    pub fn wait<T>(inbox: &Receiver<T>, longest: Duration) -> Result<T, RecvTimeoutError> { inbox.recv_timeout(longest) }
    pub fn pause(time: Duration) { std::thread::sleep(time) }
    /// Waits for the bell. `None` where nothing can wait: then the step should rest.
    pub fn until<'a, T>(bell: &Condvar, held: MutexGuard<'a, T>) -> Option<MutexGuard<'a, T>> { Some(bell.wait(held).unwrap()) }
}

#[cfg(target_arch = "wasm32")]
mod ways {
    use super::*;
    use crate::clock::Instant;
    use std::cell::RefCell;
    use std::sync::mpsc::TryRecvError;

    type Step = Box<dyn FnMut() -> Next>;
    thread_local! { static STEPS: RefCell<Vec<Step>> = const { RefCell::new(vec![]) } }

    /// Nothing here can be waited for.
    pub struct Worker<T>(std::marker::PhantomData<T>);
    impl<T: Default> Worker<T> { pub fn join(self) -> std::thread::Result<T> { Ok(T::default()) } }

    /// Does something once, right now.
    pub fn once(_: &str, work: impl FnOnce() + Send + 'static) -> bool { work(); true }
    /// Does the same step again and again, in the time that `turns` gives it, until it says `Stop`.
    pub fn keep(step: impl FnMut() -> Next + Send + 'static) -> Worker<()> {
        STEPS.with_borrow_mut(|all| all.push(Box::new(step)));
        Worker(std::marker::PhantomData)
    }
    pub fn take<T>(inbox: &Receiver<T>) -> Result<T, Next> { inbox.try_recv().map_err(|e| if e == TryRecvError::Empty { Next::Rest } else { Next::Stop }) }
    pub fn wait<T>(inbox: &Receiver<T>, _: Duration) -> Result<T, RecvTimeoutError> { inbox.try_recv().map_err(|e| if e == TryRecvError::Empty { RecvTimeoutError::Timeout } else { RecvTimeoutError::Disconnected }) }
    pub fn pause(_: Duration) {}
    pub fn until<'a, T>(_: &Condvar, _: MutexGuard<'a, T>) -> Option<MutexGuard<'a, T>> { None }

    /// Lets the work go on for about this long. True if there is more to do now.
    pub fn turns(time: Duration) -> bool {
        let start = Instant::now();
        // A step may start other work, so the list isn't held meanwhile.
        let mut all = STEPS.take();
        let mut busy = true;
        while busy && start.elapsed() < time {
            busy = false;
            all.retain_mut(|step| { let next = step(); busy |= next == Next::Again; next != Next::Stop });
        }
        STEPS.with_borrow_mut(|new| { all.append(new); *new = all });
        busy
    }
}
