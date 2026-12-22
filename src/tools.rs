// is this program in one of the folders of PATH? (no process is started)
pub fn read_tool_found(name: &str) -> bool {
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    // root-only tools live here; on Debian a normal user's PATH may not list them
    dirs.push("/usr/sbin".into());
    dirs.push("/sbin".into());
    dirs.iter().any(|d| d.join(name).is_file())
}
