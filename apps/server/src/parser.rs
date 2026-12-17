use clap::{error::ErrorKind, CommandFactory, Parser, Subcommand};

/// Headless product entry arguments.
#[derive(Debug, Parser)]
#[command(name = "print-bridge", about = "PrintBridge headless Agent")]
pub struct ServerArgs {
    #[command(subcommand)]
    pub command: Option<ServerCommand>,
}

/// Process commands only the headless product provides.
#[derive(Debug, Subcommand)]
pub enum ServerCommand {
    /// Runs the PrintBridge agent in the foreground.
    Serve,
}

impl ServerArgs {
    /// Parses testable arguments and prints help when no subcommand is given.
    pub fn try_parse_product_from<I, T>(args: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<std::ffi::OsString> + Clone,
    {
        let parsed = Self::try_parse_from(args);
        match parsed {
            Ok(args) if args.command.is_none() => {
                Err(Self::command().error(ErrorKind::DisplayHelp, Self::command().render_help()))
            }
            result => result,
        }
    }
}
