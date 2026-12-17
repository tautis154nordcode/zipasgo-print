// Prevents an extra console window in Windows release builds. Do not remove!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(not(target_os = "windows"))]
    if is_cli_invocation() {
        std::process::exit(print_bridge_lib::run_cli_from_env());
    }

    print_bridge_lib::run()
}

#[cfg(not(target_os = "windows"))]
fn is_cli_invocation() -> bool {
    let mut args = std::env::args();
    should_run_cli(args.next().as_deref(), args.next().as_deref())
}

#[cfg(not(target_os = "windows"))]
fn is_cli_command(command: Option<&str>) -> bool {
    command.is_some()
}

/// Decides from the invoked name and the first argument whether to run the CLI.
#[cfg(not(target_os = "windows"))]
fn should_run_cli(program: Option<&str>, command: Option<&str>) -> bool {
    is_cli_command(command)
        || (program
            .and_then(|value| std::path::Path::new(value).file_name())
            .and_then(|value| value.to_str())
            == Some("print-bridge")
            && !is_macos_app_bundle_executable(program))
}

#[cfg(not(target_os = "windows"))]
fn is_macos_app_bundle_executable(program: Option<&str>) -> bool {
    program.is_some_and(|value| {
        std::path::Path::new(value)
            .ancestors()
            .any(|path| path.extension().is_some_and(|extension| extension == "app"))
    })
}

#[cfg(all(test, not(target_os = "windows")))]
mod tests {
    use super::*;

    #[test]
    fn serve_is_routed_to_cli_for_an_unknown_command_error() {
        assert!(is_cli_command(Some("serve")));
    }

    #[test]
    fn unknown_command_is_routed_to_cli_error() {
        assert!(is_cli_command(Some("missing")));
    }

    #[test]
    fn print_bridge_command_without_arguments_is_routed_to_cli_help() {
        assert!(should_run_cli(Some("/usr/local/bin/print-bridge"), None));
    }

    #[test]
    fn macos_app_without_arguments_is_routed_to_gui() {
        assert!(!should_run_cli(
            Some("/Applications/PrintBridge.app/Contents/MacOS/print-bridge"),
            None
        ));
    }
}
