//! Paths as the transcript shows them: `web/src/lib/paths.ts`.

use serde_json::Value;

/// `path` relative to `cwd` when it is an absolute path inside it, else as it is.
pub fn cwd_relative<'a>(path: &'a str, cwd: &str) -> &'a str {
    let inside = path.strip_prefix(cwd.trim_end_matches('/')).and_then(|rest| rest.strip_prefix('/'));
    inside.filter(|rest| !cwd.is_empty() && !rest.is_empty()).unwrap_or(path)
}

/// The name and the directory of a path: `app.ts` and `src` of `src/app.ts`.
pub fn split_path(path: &str) -> (&str, &str) {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rsplit_once('/') {
        _ if trimmed.is_empty() => (if path.is_empty() { "" } else { "/" }, ""),
        None => (trimmed, ""),
        Some(("", name)) => (name, "/"),
        Some((dir, name)) => (name, dir),
    }
}

/// The file in a tool's arguments: `path`, or `file_path` as some models send.
pub fn arg_path(args: &Value) -> Option<&str> {
    ["path", "file_path"].into_iter().find_map(|key| args.get(key)?.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_inside_the_folder_are_relative() {
        assert_eq!(cwd_relative("/repo/src/a.ts", "/repo"), "src/a.ts");
        assert_eq!(cwd_relative("/repo/src/a.ts", "/repo/"), "src/a.ts");
        for (path, cwd) in [("/repository/a", "/repo"), ("/repo/", "/repo"), ("src/a", "/repo"), ("/a", "")] {
            assert_eq!(cwd_relative(path, cwd), path);
        }
    }

    #[test]
    fn paths_are_split_into_name_and_directory() {
        let split = [("src/app.ts", ("app.ts", "src")), ("a", ("a", "")), ("/a/b/", ("b", "/a"))];
        for (path, expected) in
            split.into_iter().chain([("/a", ("a", "/")), ("/", ("/", "")), ("", ("", ""))])
        {
            assert_eq!(split_path(path), expected, "{path}");
        }
    }
}
