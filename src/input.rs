use std::{
    fmt,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

use pushloon::{Scenario, Workflow, parse_scenario, parse_workflow};

pub const MAX_FILE_BYTES: u64 = 1024 * 1024;

#[derive(Debug)]
pub struct InputError {
    pub exit_code: u8,
    context: &'static str,
    path: Option<PathBuf>,
    detail: String,
}

impl InputError {
    fn invalid(context: &'static str, path: &Path, detail: impl fmt::Display) -> Self {
        Self {
            exit_code: 2,
            context,
            path: Some(path.to_owned()),
            detail: detail.to_string(),
        }
    }

    fn io(context: &'static str, path: &Path, error: io::Error) -> Self {
        let mut diagnostic = Self::invalid(context, path, &error);
        if !matches!(
            error.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
        ) {
            diagnostic.exit_code = 1;
        }
        diagnostic
    }
}

impl fmt::Display for InputError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(path) = &self.path {
            write!(formatter, "{} {:?}: ", self.context, path)?;
        }
        formatter.write_str(&self.detail)
    }
}

pub fn load_workflows(dir: &Path) -> Result<Vec<(String, Workflow)>, InputError> {
    let entries = fs::read_dir(dir)
        .map_err(|error| InputError::io("cannot read workflow directory", dir, error))?;
    let mut paths = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|error| InputError::io("cannot list workflow directory", dir, error))?;
        let path = entry.path();
        if matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("yml" | "yaml")
        ) {
            paths.push(entry);
        }
    }
    paths.sort_unstable_by_key(|entry| entry.file_name());
    let mut workflows = Vec::new();
    for entry in paths {
        let path = entry.path();
        let kind = entry
            .file_type()
            .map_err(|error| InputError::io("cannot inspect workflow", &path, error))?;
        if kind.is_dir() {
            continue;
        }
        let name = entry.file_name().into_string().map_err(|_| {
            InputError::invalid("invalid workflow filename", &path, "expected UTF-8")
        })?;
        let source = read_text(&path, "workflow")?;
        let workflow = parse_workflow(&source)
            .map_err(|error| InputError::invalid("malformed workflow", &path, error))?;
        workflows.push((name, workflow));
    }
    Ok(workflows)
}

pub fn load_scenario(path: &Path) -> Result<Scenario, InputError> {
    let source = read_text(path, "scenario")?;
    parse_scenario(&source).map_err(|error| InputError::invalid("malformed scenario", path, error))
}

fn read_text(path: &Path, label: &'static str) -> Result<String, InputError> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| InputError::io(label, path, error))?;
    if !metadata.is_file() {
        return Err(InputError::invalid(
            label,
            path,
            "expected a regular file (no symlinks)",
        ));
    }
    if metadata.len() > MAX_FILE_BYTES {
        return Err(InputError::invalid(label, path, "input exceeds 1 MiB"));
    }

    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|error| InputError::io(label, path, error))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(InputError::invalid(label, path, "input exceeds 1 MiB"));
    }
    String::from_utf8(bytes).map_err(|_| InputError::invalid(label, path, "expected UTF-8 text"))
}

pub type Workflows = Vec<(String, Workflow)>;

pub fn invalid(message: impl fmt::Display) -> InputError {
    InputError {
        exit_code: 2,
        context: "",
        path: None,
        detail: message.to_string(),
    }
}

pub fn operational(message: impl fmt::Display) -> InputError {
    InputError {
        exit_code: 1,
        ..invalid(message)
    }
}
