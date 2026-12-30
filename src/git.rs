//! Offline plumbing only. Never pass a user revision to diff or a blob
//! through checkout, filters or text conversion.
use crate::input::{InputError, MAX_FILE_BYTES, Workflows, invalid, operational};
use pushloon::parse_workflow;
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
};

pub struct Git<'a>(pub &'a Path);
type Result<T> = std::result::Result<T, InputError>;
const MAX_OUTPUT: u64 = 16 * 1024 * 1024;

impl Git<'_> {
    fn run(&self, args: &[&str], limit: u64) -> Result<Vec<u8>> {
        let mut child = Command::new("git")
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("LC_ALL", "C")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .args([
                "--no-pager",
                "--no-replace-objects",
                "--no-lazy-fetch",
                "-C",
            ])
            .arg(self.0)
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.warnAmbiguousRefs=true",
                "-c",
                "core.commitGraph=false",
                "-c",
                "submodule.recurse=false",
                "-c",
                "log.showSignature=false",
            ])
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| {
                operational("cannot start Git; install Git with --no-lazy-fetch support")
            })?;
        // Drain diagnostics concurrently. Even successful rev-parse may
        // warn about an ambiguous ref. Never echo repository diagnostics.
        let mut stderr = child.stderr.take().unwrap();
        let diagnostics =
            std::thread::spawn(move || std::io::copy(&mut stderr, &mut std::io::sink()));
        let stdout = child.stdout.take().unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut data = Vec::new();
            let read = stdout.take(limit + 1).read_to_end(&mut data);
            let _ = sender.send((read, data));
        });
        let Ok((read, data)) = receiver.recv_timeout(std::time::Duration::from_secs(30)) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(operational("local Git timed out or output reader failed"));
        };
        if read.is_err() || data.len() as u64 > limit {
            let _ = child.kill();
        }
        let status = child
            .wait()
            .map_err(|_| operational("cannot wait for Git"))?;
        let warnings = diagnostics
            .join()
            .map_err(|_| operational("Git diagnostic reader failed"))?
            .map_err(|_| operational("cannot read Git diagnostics"))?;
        read.map_err(|_| operational("cannot read Git output"))?;
        if data.len() as u64 > limit {
            return Err(invalid("Git output exceeds local size limit"));
        }
        if !status.success() || warnings != 0 {
            return Err(invalid(format!(
                "Git {} failed or reported a warning",
                args[0]
            )));
        }
        Ok(data)
    }

    fn line(&self, args: &[&str]) -> Result<String> {
        let data = self.run(args, 65536)?;
        let text = String::from_utf8(data).map_err(|_| invalid("expected UTF-8 Git metadata"))?;
        Ok(text.strip_suffix('\n').unwrap_or(&text).to_owned())
    }

    pub fn shallow(&self) -> Result<bool> {
        self.line(&["rev-parse", "--is-shallow-repository"])
            .map(|s| s == "true")
            .map_err(|e| {
                if e.exit_code == 1 {
                    e
                } else {
                    invalid("check --repo and Git support for --no-lazy-fetch")
                }
            })
    }

    pub fn resolve(&self, rev: &str, flag: &str) -> Result<String> {
        if rev.is_empty()
            || rev.starts_with(['-', '^'])
            || rev.contains([':', '{', '}', '\0'])
            || rev.contains("..")
        {
            return Err(invalid(format!(
                "{flag} expects one commit, branch, tag or ancestry expression"
            )));
        }
        let spec = format!("{rev}^{{commit}}");
        let oid = self.line(&["rev-parse","--verify","--end-of-options",&spec])
            .map_err(|e| {
                if e.exit_code == 1 {return e;}
                invalid(format!("{flag} missing, ambiguous or not a commit. Use a full SHA or qualified ref and check local history"))
            })?;
        if !matches!(oid.len(), 40 | 64) || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid(format!("{flag} must resolve to one commit")));
        }
        Ok(oid)
    }

    pub fn single_parent(&self, commit: &str) -> Option<String> {
        let row = self
            .line(&["rev-list", "--parents", "-1", commit, "--"])
            .ok()?;
        let mut fields = row.split(' ');
        let _ = fields.next()?;
        let parent = fields.next()?;
        fields.next().is_none().then(|| parent.to_owned())
    }

    pub fn branch(&self, rev: &str) -> Option<String> {
        // HEAD is symbolic only in an attached worktree. A SHA, tag,
        // remote or ancestry expression supplies no local branch identity.
        let name = self
            .line(&[
                "rev-parse",
                "--symbolic-full-name",
                "--verify",
                "--end-of-options",
                rev,
            ])
            .ok()?;
        name.strip_prefix("refs/heads/").map(str::to_owned)
    }

    pub fn merge_bases(&self, a: &str, b: &str) -> Result<Vec<String>> {
        self.line(&["merge-base", "--all", a, b])
            .map(|s| s.lines().map(str::to_owned).collect())
    }

    pub fn ancestor(&self, a: &str, b: &str) -> bool {
        self.line(&["merge-base", "--is-ancestor", a, b]).is_ok()
    }

    pub fn count(&self, a: &str, b: &str) -> Option<u64> {
        self.line(&["rev-list", "--count", &format!("{a}..{b}"), "--"])
            .ok()?
            .parse()
            .ok()
    }

    pub fn changes(&self, a: &str, b: &str) -> Result<Option<Vec<String>>> {
        // Disable similarity heuristics. Moves contribute both names.
        let data = self.run(
            &[
                "diff-tree",
                "-r",
                "--no-commit-id",
                "--name-only",
                "-z",
                "--no-relative",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--ignore-submodules=none",
                "-O/dev/null",
                a,
                b,
                "--",
            ],
            MAX_OUTPUT,
        );
        let data = match data {
            Ok(data) => data,
            Err(e) if e.exit_code == 2 => return Ok(None),
            Err(e) => return Err(e),
        };
        let text = String::from_utf8(data)
            .map_err(|_| invalid("non-UTF-8 filename in comparison; cannot match safely"))?;
        Ok(Some(
            text.split_terminator('\0').map(str::to_owned).collect(),
        ))
    }

    pub fn workflows(&self, commit: &str) -> Result<Workflows> {
        let data = self.run(
            &[
                "ls-tree",
                "-z",
                "--full-tree",
                commit,
                "--",
                ".github/workflows/",
            ],
            MAX_OUTPUT,
        )?;
        let tree =
            std::str::from_utf8(&data).map_err(|_| invalid("non-UTF-8 workflow tree name"))?;
        let mut result = Vec::new();
        let mut total = 0;
        for entry in tree.split_terminator('\0') {
            let (meta, path) = entry
                .split_once('\t')
                .ok_or_else(|| invalid("invalid Git tree entry"))?;
            let name = path
                .strip_prefix(".github/workflows/")
                .ok_or_else(|| invalid("unexpected Git path"))?;
            if name.contains('/')
                || meta.starts_with("040000 ")
                || !matches!(
                    Path::new(name).extension().and_then(|s| s.to_str()),
                    Some("yaml" | "yml")
                )
            {
                continue;
            }
            let oid = meta
                .strip_prefix("100644 blob ")
                .or_else(|| meta.strip_prefix("100755 blob "))
                .ok_or_else(|| invalid("expected regular workflow blob (no symlinks)"))?;
            let blob = self
                .run(&["cat-file", "blob", oid], MAX_FILE_BYTES)
                .map_err(|_| {
                    invalid(format!(
                        "cannot read workflow {name:?}; check blob availability and 1 MiB limit"
                    ))
                })?;
            total += blob.len();
            if total > MAX_OUTPUT as usize || result.len() >= 512 {
                return Err(invalid("workflow snapshot exceeds 512 files or 16 MiB"));
            }
            let source =
                std::str::from_utf8(&blob).map_err(|_| invalid("expected UTF-8 workflow"))?;
            let workflow = parse_workflow(source)
                .map_err(|e| invalid(format!("malformed workflow {name:?}: {e}")))?;
            result.push((name.to_owned(), workflow));
        }
        result.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        Ok(result)
    }
}
