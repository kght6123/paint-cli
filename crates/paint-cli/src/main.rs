use clap::Parser;

#[derive(Parser)]
#[command(name = "paint", version)]
struct Cli {}

fn main() {
    let _cli = Cli::parse();
}
