mod failure;

use clap::Parser;
use failure::Failure;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "paint", version)]
struct Cli {}

fn main() -> ExitCode {
    let result = run();

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            let json = failure.to_json();
            let code = ExitCode::from(failure.exit_code());
            eprintln!("{json}");
            code
        }
    }
}

fn run() -> Result<(), Failure> {
    let parsed = Cli::try_parse();

    match parsed {
        Ok(_cli) => Ok(()),
        Err(error) if error.use_stderr() => Err(Failure::Usage(
            error.render().to_string().trim_end().to_string(),
        )),
        Err(error) => error.exit(),
    }
}
