use std::env;

pub fn cd(args: &[String]) -> Result<String, String> {
    let target = match args.first() {
        Some(path) => path.clone(),
        None => env::var("HOME").map_err(|_| "cd: HOME is not set".to_string())?,
    };
    env::set_current_dir(&target).map_err(|e| format!("cd: {}: {}", target, e))?;
    Ok(String::new()) // cd prints nothing
}

pub fn pwd() -> Result<String, String> {
    let dir = env::current_dir().map_err(|e| format!("pwd: {}", e))?;
    Ok(format!("{}\n", dir.display()))
}

pub fn ls(args: &[String]) -> Result<String, String> {
    let target = args.first().map(|s| s.as_str()).unwrap_or(".");

    let entries = std::fs::read_dir(target).map_err(|e| format!("ls: {}: {}", target, e))?;

    let mut names: Vec<String> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();

    if names.is_empty() {
        return Ok(String::new());
    }
    Ok(names.join("\n") + "\n")
}