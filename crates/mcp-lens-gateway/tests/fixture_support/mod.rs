use tokio::process::Command;

pub(super) fn isolated_fixture_env(command: &mut Command) -> &mut Command {
    command.env_clear().env(
        "PATH",
        std::env::var_os("PATH").expect("fixture PATH is required"),
    );
    #[cfg(windows)]
    command.env(
        "SystemRoot",
        std::env::var_os("SystemRoot").expect("Windows fixture requires SystemRoot"),
    );
    command
}
