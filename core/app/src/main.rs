//! Datardo's program: the process of a playground's run when started with `--playground` (T6), and otherwise
//! Datardo itself, one instance on its data folder (`window.single-instance`): a second one shows the first one's window
//! and ends.

// A window, not a console program, once built for a release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use datardo::data_folder::{Locked, chosen_data_folder, lock_data_folder};
use datardo_playground::{PLAYGROUND_ARGUMENT, run_child};
use std::process::ExitCode;

fn main() -> ExitCode {
    if std::env::args_os().nth(1).is_some_and(|argument| argument == PLAYGROUND_ARGUMENT) {
        return run_child();
    }
    let Some(folder) = chosen_data_folder() else {
        eprintln!("datardo: no folder for Datardo's data: neither the home folder nor DATARDO_DATA is known.");
        return ExitCode::FAILURE;
    };
    match lock_data_folder(&folder) {
        #[cfg(feature = "test-bridge")]
        Ok(Locked::Held(held))
            if std::env::args_os().nth(1).is_some_and(|argument| argument == datardo::test_bridge::ARGUMENT) =>
        {
            datardo::test_bridge::run(folder, held)
        }
        Ok(Locked::Held(held)) => datardo::app::run(folder, held),
        Ok(Locked::Taken) => {
            // Another Datardo runs on this data folder: it shows its window, and this one ends without one.
            if !datardo::wake::wake(&folder) {
                eprintln!("datardo: another Datardo holds {} and did not answer.", folder.display());
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("datardo: the data folder {} cannot be used: {error}", folder.display());
            ExitCode::FAILURE
        }
    }
}
