//! One-shot worker results are owned by the active view. Dropping the
//! receiver when a page or data source changes also discards stale replies.
use std::sync::mpsc::{self, Receiver};

pub(super) type Job<T> = Option<Receiver<Result<T, String>>>;

pub(super) fn spawn<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<Receiver<Result<T, String>>, String> {
    let (send, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("tokenscope-worker".into())
        .spawn(move || {
            let _ = send.send(job());
        })
        .map_err(|_| "无法启动后台任务")?;
    Ok(receiver)
}

pub(super) fn receive<T>(job: &mut Job<T>) -> Option<Result<T, String>> {
    let result = match job.as_ref()?.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Empty) => return None,
        Err(mpsc::TryRecvError::Disconnected) => Err("后台任务已中断".into()),
    };
    *job = None;
    Some(result)
}
