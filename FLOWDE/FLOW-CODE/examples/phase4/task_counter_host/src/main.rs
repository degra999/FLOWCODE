use std::{
    cell::RefCell,
    error::Error,
    io::{BufRead, BufReader, BufWriter, Write},
    path::PathBuf,
    process::{Child, ChildStdout, Command, Stdio},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use slint::{ComponentHandle, Timer, TimerMode};

slint::include_modules!();

struct Request {
    id: u64,
    event: &'static str,
}

enum WorkerMessage {
    Response(Value),
    Fatal(String),
}

fn send_event(
    requests: &Sender<Request>,
    next_id: &AtomicU64,
    event: &'static str,
) -> Result<(), String> {
    let id = next_id.fetch_add(1, Ordering::Relaxed);
    requests
        .send(Request { id, event })
        .map_err(|_| "worker request channel is closed".to_string())
}

fn response_reader(stdout: ChildStdout, messages: Sender<Result<Value, String>>) {
    let mut reader = BufReader::new(stdout);
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                let response = serde_json::from_str(&line)
                    .map_err(|error| format!("invalid worker response: {error}"));
                if messages.send(response).is_err() {
                    break;
                }
            }
            Err(error) => {
                let _ = messages.send(Err(format!("failed reading worker response: {error}")));
                break;
            }
        }
    }
}

fn stop_child(child: &mut Child, timeout: Duration) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(format!("worker exited with status {status}")),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                child
                    .kill()
                    .map_err(|error| format!("failed to stop worker after timeout: {error}"))?;
                let status = child
                    .wait()
                    .map_err(|error| format!("failed to reap worker: {error}"))?;
                return Err(format!("worker did not exit gracefully (status {status})"));
            }
            Err(error) => return Err(format!("failed checking worker status: {error}")),
        }
    }
}

fn worker_loop(
    worker: PathBuf,
    requests: Receiver<Request>,
    messages: Sender<WorkerMessage>,
) -> Result<(), String> {
    let mut child = Command::new(&worker)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|error| {
            format!(
                "failed to start FlowCode worker {}: {error}",
                worker.display()
            )
        })?;

    let mut reader_handle = None;
    let result = (|| {
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "worker stdin was not available".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "worker stdout was not available".to_string())?;
        let mut writer = BufWriter::new(stdin);
        let (response_tx, response_rx) = mpsc::channel();
        reader_handle = Some(thread::spawn(move || response_reader(stdout, response_tx)));
        let mut shutdown_requested = false;

        while let Ok(request) = requests.recv() {
            let payload = json!({
                "id": request.id,
                "event": request.event,
                "payload": {}
            });
            serde_json::to_writer(&mut writer, &payload)
                .map_err(|error| format!("failed encoding worker request: {error}"))?;
            writer
                .write_all(b"\n")
                .and_then(|()| writer.flush())
                .map_err(|error| format!("failed writing worker request: {error}"))?;

            let response = response_rx
                .recv_timeout(Duration::from_secs(2))
                .map_err(|error| format!("worker response timed out or closed: {error}"))?
                .map_err(|error| error)?;
            if response.get("id").and_then(Value::as_u64) != Some(request.id) {
                return Err(format!(
                    "worker response id did not match request {}",
                    request.id
                ));
            }
            messages
                .send(WorkerMessage::Response(response))
                .map_err(|_| "UI response channel is closed".to_string())?;

            if request.event == "shutdown" {
                shutdown_requested = true;
                break;
            }
        }

        drop(writer);
        if shutdown_requested {
            stop_child(&mut child, Duration::from_secs(2))?;
        } else {
            child
                .kill()
                .map_err(|error| format!("failed to stop worker: {error}"))?;
            child
                .wait()
                .map_err(|error| format!("failed to reap worker: {error}"))?;
        }
        Ok(())
    })();

    let cleanup = match child.try_wait() {
        Ok(Some(_)) => Ok(()),
        Ok(None) => child
            .kill()
            .and_then(|()| child.wait().map(|_| ()))
            .map_err(|error| format!("failed to clean up worker process: {error}")),
        Err(error) => Err(format!("failed checking worker during cleanup: {error}")),
    };
    let reader = reader_handle
        .map(|handle| {
            handle
                .join()
                .map_err(|_| "worker response reader panicked".to_string())
        })
        .unwrap_or(Ok(()));

    match (result, cleanup, reader) {
        (Err(error), Err(cleanup), _) => Err(format!("{error}; {cleanup}")),
        (Err(error), _, Err(reader)) => Err(format!("{error}; {reader}")),
        (Err(error), _, _) => Err(error),
        (Ok(()), Err(cleanup), _) => Err(cleanup),
        (Ok(()), _, Err(reader)) => Err(reader),
        (Ok(()), Ok(()), Ok(())) => Ok(()),
    }
}

fn apply_response(window: &TaskCounterWindow, response: Value) -> Result<(), String> {
    match response.get("error") {
        Some(Value::Null) => window.set_error("".into()),
        Some(Value::String(error)) => {
            window.set_error(error.as_str().into());
            if !error.is_empty() {
                return Ok(());
            }
        }
        _ => return Err("worker response has an invalid error field".into()),
    }

    let state = response
        .get("state")
        .and_then(Value::as_object)
        .ok_or_else(|| "worker response has no state object".to_string())?;
    let total = state
        .get("total")
        .and_then(Value::as_i64)
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| "worker total is not a valid UI integer".to_string())?;
    let done = state
        .get("done")
        .and_then(Value::as_i64)
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| "worker done count is not a valid UI integer".to_string())?;
    let summary = state
        .get("summary")
        .and_then(Value::as_str)
        .ok_or_else(|| "worker summary is not a string".to_string())?;

    window.set_total(total);
    window.set_done(done);
    window.set_summary(summary.into());
    Ok(())
}

fn stop_event_loop(timer: &Rc<RefCell<Timer>>) -> Result<(), String> {
    timer.borrow_mut().stop();
    slint::quit_event_loop().map_err(|error| format!("failed to stop Slint event loop: {error}"))
}

fn main() -> Result<(), Box<dyn Error>> {
    let worker = std::env::var_os("FLOWCODE_TASK_COUNTER_WORKER")
        .map(PathBuf::from)
        .ok_or("FLOWCODE_TASK_COUNTER_WORKER must name the compiled FlowCode worker")?;
    if !worker.is_file() {
        return Err(format!("FlowCode worker does not exist: {}", worker.display()).into());
    }

    let (request_tx, request_rx) = mpsc::channel();
    let (message_tx, message_rx) = mpsc::channel();
    let worker_thread = thread::spawn(move || {
        if let Err(error) = worker_loop(worker, request_rx, message_tx.clone()) {
            let _ = message_tx.send(WorkerMessage::Fatal(error));
        }
    });

    let window = TaskCounterWindow::new()?;
    let next_id = Arc::new(AtomicU64::new(1));
    let add_requests = request_tx.clone();
    let add_sequence = Arc::clone(&next_id);
    let add_window = window.as_weak();
    window.on_add_task(move || {
        if let Err(error) = send_event(&add_requests, &add_sequence, "add_task") {
            if let Some(window) = add_window.upgrade() {
                window.set_error(error.into());
            }
        }
    });

    let complete_requests = request_tx.clone();
    let complete_sequence = Arc::clone(&next_id);
    let complete_window = window.as_weak();
    window.on_complete_task(move || {
        if let Err(error) = send_event(&complete_requests, &complete_sequence, "complete_task") {
            if let Some(window) = complete_window.upgrade() {
                window.set_error(error.into());
            }
        }
    });

    let weak_window = window.as_weak();
    let timer = Rc::new(RefCell::new(Timer::default()));
    timer
        .borrow_mut()
        .start(TimerMode::Repeated, Duration::from_millis(20), move || {
            let Some(window) = weak_window.upgrade() else {
                return;
            };
            loop {
                match message_rx.try_recv() {
                    Ok(WorkerMessage::Response(response)) => {
                        if let Err(error) = apply_response(&window, response) {
                            window.set_error(error.into());
                        }
                    }
                    Ok(WorkerMessage::Fatal(error)) => window.set_error(error.into()),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        window.set_error("worker communication stopped".into());
                        break;
                    }
                }
            }
        });
    let close_timer = Rc::clone(&timer);
    window.window().on_close_requested(move || {
        if let Err(error) = stop_event_loop(&close_timer) {
            eprintln!("{error}");
            return slint::CloseRequestResponse::KeepWindowShown;
        }
        slint::CloseRequestResponse::HideWindow
    });
    let close_timer = Rc::clone(&timer);
    let close_window = window.as_weak();
    window.on_close_app(move || {
        if let Err(error) = stop_event_loop(&close_timer) {
            if let Some(window) = close_window.upgrade() {
                window.set_error(error.into());
            }
        }
    });

    send_event(&request_tx, &next_id, "init")
        .map_err(|error| format!("failed to initialize worker: {error}"))?;
    let ui_result = window.run();
    let shutdown_result = send_event(&request_tx, &next_id, "shutdown");
    drop(request_tx);
    worker_thread
        .join()
        .map_err(|_| "worker communication thread panicked")?;
    ui_result?;
    shutdown_result.map_err(|error| format!("failed to shut down worker: {error}"))?;
    Ok(())
}
