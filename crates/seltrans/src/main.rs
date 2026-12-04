use std::io::ErrorKind;
use std::process::ExitCode;
use std::sync::Arc;

use seltrans_core::ipc::{self, Invocation};
use seltrans_core::notebook::{LearningRepository, SqliteLearningRepository};

mod highlight;
mod logos;
mod notebook_ui;
mod settings_ui;
mod speech;
mod ui;

fn main() -> ExitCode {
    let mode = match std::env::args().nth(1).as_deref() {
        None | Some("run") => ui::StartupMode::Hidden,
        Some("--open") => ui::StartupMode::PresentWindow,
        Some("settings") | Some("--settings") | Some("setup") => ui::StartupMode::OpenSettings,
        Some("--help") | Some("-h") => {
            println!(
                "Usage: seltrans [run | --open | settings]\n\
                 \x20 run       Start once with window hidden and remain resident (default)\n\
                 \x20 --open    Present the resident window (opens AI setup on first run)\n\
                 \x20 settings  Open the AI provider setup & API key guide\n\
                 The Alt+Q trigger is the separate seltrans-trigger executable."
            );
            return ExitCode::SUCCESS;
        }
        Some(other) => {
            eprintln!("seltrans: unknown command '{other}'; use seltrans --help");
            return ExitCode::FAILURE;
        }
    };
    match run_resident(mode) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("seltrans: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_resident(mode: ui::StartupMode) -> Result<(), String> {
    let (listener, socket_guard) = match ipc::bind_resident() {
        Ok(bound) => bound,
        Err(error)
            if error.kind() == ErrorKind::AlreadyExists && mode != ui::StartupMode::Hidden =>
        {
            return ui::activate_running_resident(mode);
        }
        Err(error) => return Err(error.to_string()),
    };

    // Arrivals are delivered as main-context events instead of a polling
    // timeout, so the GTK loop can sleep fully between triggers.
    let (sender, receiver) = async_channel::bounded::<Invocation>(64);
    std::thread::spawn(move || {
        ipc::serve(listener, move |invocation| {
            sender.try_send(invocation).map_err(|error| match error {
                async_channel::TrySendError::Full(invocation)
                | async_channel::TrySendError::Closed(invocation) => invocation,
            })
        })
    });

    let repository: Result<Arc<dyn LearningRepository>, String> =
        match SqliteLearningRepository::open_default() {
            Ok(repo) => Ok(Arc::new(repo)),
            Err(error) => {
                eprintln!("seltrans: notebook storage unavailable: {error}");
                Err(error.to_string())
            }
        };
    println!(
        "seltrans is resident. Set GNOME Alt+Q to seltrans-trigger; Ctrl+C stops this process."
    );
    ui::run(receiver, repository, mode);
    // Do not remove the socket until the GTK resident instance has stopped.
    drop(socket_guard);
    Ok(())
}
