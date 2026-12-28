pub mod application;
pub mod config;
pub mod storage;

use clap::Parser;

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cli = config::cli::CliArgs::parse();

    let config = config::load(&cli)?;

    println!("clos3t application initialized");
    println!("Listening Address: {}", config.listen_addr);
    println!("Data Directory: {:?}", config.data_dir);
    println!("Maximum connections {}", config.max_connections);

    Ok(())
}
