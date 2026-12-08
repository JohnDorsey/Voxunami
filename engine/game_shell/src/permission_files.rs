//! The files a server is run with that say who may do what with it (scripting-spec.md 7): who is root, who is an op, the rules,
//! what shared functions were given by their owners (marks and loans) and the log of changes. All are kept apart from the world, since they say who may do what with the server and not what the
//! world is.
//!
//! The lists of roots and of ops are text files of one public key a line. The rules are a text file of one group, member or rule
//! a line (the server writes it at each change, so comments added by hand are not kept). Blank lines and lines that start with
//! `#` are not read; a line that cannot be read stops the server from starting, since a file that is half read would say less
//! than its owner meant. The log of changes only ever grows, a line at a time, and decides nothing.

use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use plugin_host::{ListKeeper, Ops, Roots, RuleKeeper, Rules};
use protocol::PlayerKey;
use world_storage::file::write_atomically;

use crate::options::ServeOptions;

const ROOTS_HEADING: &str =
    "# The public keys of those who may use everything on this server, one a line.\n";
const OPS_HEADING: &str = "# The public keys of the ops of this server, one a line.\n";
const RULES_HEADING: &str =
    "# Who may use what on this server. Written by the server at each change: see /perm.\n";

/// The file beside the world file under its name with `suffix` after it.
fn beside(world_file: &Path, suffix: &str) -> Option<PathBuf> {
    let mut name = world_file.file_name()?.to_owned();
    name.push(suffix);
    Some(world_file.with_file_name(name))
}

/// Where the list of root keys is kept: the file that was named, else beside the world file, else nowhere.
fn roots_file(options: &ServeOptions) -> Option<PathBuf> {
    options
        .roots_file
        .clone()
        .or_else(|| beside(options.world_file.as_deref()?, ".roots"))
}

/// Where the list of ops is kept: the file that was named, else beside the world file, else nowhere.
pub(crate) fn ops_file(world_file: Option<&Path>, named: Option<PathBuf>) -> Option<PathBuf> {
    named.or_else(|| beside(world_file?, ".ops"))
}

/// Where the rules are kept: the file that was named, else beside the world file, else nowhere.
pub(crate) fn rules_file(world_file: Option<&Path>, named: Option<PathBuf>) -> Option<PathBuf> {
    named.or_else(|| beside(world_file?, ".rules"))
}

/// Where the changes of the rules kept in `rules` are logged: beside them.
fn log_file(rules: &Path) -> Option<PathBuf> {
    beside(rules, ".log")
}

/// Where the marks and loans of shared functions are kept: beside the rules kept in `rules`.
fn powers_file(rules: &Path) -> Option<PathBuf> {
    beside(rules, ".powers")
}

const POWERS_HEADING: &str = "# What shared functions were given by their owners: marks and loans. Written by the server: see /shared_function.\n";

/// The text of the file; nothing if there is no file.
fn read_text(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

/// The keys in the file; none if there is no file.
fn read(path: &Path) -> Result<BTreeSet<PlayerKey>, String> {
    read_text(path)?
        .lines()
        .enumerate()
        .map(|(number, line)| (number, line.trim()))
        .filter(|(_, line)| !line.is_empty() && !line.starts_with('#'))
        .map(|(number, line)| {
            line.parse().map_err(|_| {
                format!(
                    "line {} of {} is not a player's key (64 hexadecimal digits)",
                    number + 1,
                    path.display()
                )
            })
        })
        .collect()
}

fn write(path: &Path, heading: &str, keys: &BTreeSet<PlayerKey>) -> Result<(), String> {
    let mut text = heading.to_owned();
    for key in keys {
        text.push_str(&format!("{key}\n"));
    }
    write_atomically(path, text.as_bytes())
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

/// Keeps a list in its file, if it has one, and prints what the console should see.
struct FileKeeper {
    path: Option<PathBuf>,
    heading: &'static str,
}

impl ListKeeper for FileKeeper {
    fn keep(&mut self, keys: &BTreeSet<PlayerKey>) -> Result<(), String> {
        match &self.path {
            Some(path) => write(path, self.heading, keys),
            None => Err("this server has no file for it (--roots or --world)".to_owned()),
        }
    }

    fn note(&mut self, line: &str) {
        println!("{line}");
    }
}

/// Keeps the rules and what functions were given in their files and adds the changes to the log beside them.
struct RuleFiles {
    rules: PathBuf,
    log: PathBuf,
    powers: PathBuf,
}

impl RuleKeeper for RuleFiles {
    fn keep(&mut self, rules: &str) -> Result<(), String> {
        let text = format!("{RULES_HEADING}{rules}");
        write_atomically(&self.rules, text.as_bytes())
            .map_err(|error| format!("cannot write {}: {error}", self.rules.display()))
    }

    fn record(&mut self, line: &str) -> Result<(), String> {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log)
            .and_then(|mut file| writeln!(file, "{line}"))
            .map_err(|error| format!("cannot write {}: {error}", self.log.display()))
    }

    fn keep_function_powers(&mut self, powers: &str) -> Result<(), String> {
        let text = format!("{POWERS_HEADING}{powers}");
        write_atomically(&self.powers, text.as_bytes())
            .map_err(|error| format!("cannot write {}: {error}", self.powers.display()))
    }

    fn note(&mut self, line: &str) {
        println!("{line}");
    }
}

/// The rules in this file, and the log, the marks and the loans beside it (none if they are not there), written back as they change.
pub(crate) fn rules_kept_in(path: PathBuf) -> Result<Rules, String> {
    let log = log_file(&path).ok_or_else(|| format!("{} is not a file's name", path.display()))?;
    // (the log decides nothing, so what is damaged in it is passed over and not an error)
    let changes = match std::fs::read(&log) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("cannot read {}: {error}", log.display())),
    };
    let rules = Rules::read(&read_text(&path)?, &changes)
        .map_err(|error| format!("{} of {}", error, path.display()))?;
    let powers =
        powers_file(&path).ok_or_else(|| format!("{} is not a file's name", path.display()))?;
    let rules = rules
        .with_function_powers(&read_text(&powers)?)
        .map_err(|error| format!("{} of {}", error, powers.display()))?;
    Ok(rules.kept_by(Box::new(RuleFiles {
        rules: path,
        log,
        powers,
    })))
}

/// Refuses options that would have one file be two things: a list of ops that was also the list of roots would make every op
/// root at the next start, and rules written over the world would lose it.
fn check_the_files_differ(options: &ServeOptions) -> Result<(), String> {
    let world = options.world_file.as_deref();
    let rules = rules_file(world, options.rules_file.clone());
    let files = [
        ("the world", options.world_file.clone()),
        ("the list of roots", roots_file(options)),
        ("the list of ops", ops_file(world, options.ops_file.clone())),
        ("the rules", rules.clone()),
        ("the log of changes", rules.as_deref().and_then(log_file)),
        (
            "the marks and loans",
            rules.as_deref().and_then(powers_file),
        ),
    ];
    for (index, (first, path)) in files.iter().enumerate() {
        for (second, other) in &files[index + 1..] {
            if path.is_some() && path == other {
                return Err(format!("{first} and {second} cannot be the same file"));
            }
        }
    }
    Ok(())
}

/// The ops listed in this file (none if it is not there), who are written back to it when they change.
pub(crate) fn ops_kept_in(path: PathBuf) -> Result<Ops, String> {
    let keys = read(&path)?;
    Ok(Ops::of(keys).kept_by(Box::new(FileKeeper {
        path: Some(path),
        heading: OPS_HEADING,
    })))
}

/// What a dedicated server that was asked for `options` says of who is root, and the lines to print for whoever runs it.
pub(crate) fn roots_for_serving(options: &ServeOptions) -> Result<(Roots, Vec<String>), String> {
    check_the_files_differ(options)?;
    let path = roots_file(options);
    let mut keys = match &path {
        Some(path) => read(path)?,
        None => BTreeSet::new(),
    };
    let listed = keys.len();
    keys.extend(options.root_keys.iter().copied());
    if keys.len() > listed
        && let Some(path) = &path
    {
        write(path, ROOTS_HEADING, &keys)?;
    }
    let mut said = Vec::new();
    let roots = Roots::of(keys.iter().copied()).kept_by(Box::new(FileKeeper {
        path: path.clone(),
        heading: ROOTS_HEADING,
    }));
    let roots = if keys.is_empty() {
        let code = identity::setup_code();
        said.push("this server has no root yet; to become root, join it and type:".to_owned());
        said.push(format!("  /perm become_root {code}"));
        if path.is_none() {
            said.push(
                "(with no --world and no --roots, who is root is forgotten when the server stops)"
                    .to_owned(),
            );
        }
        roots.with_setup_code(&code)
    } else {
        said.push(match keys.len() {
            1 => "one key is root".to_owned(),
            count => format!("{count} keys are root"),
        });
        roots
    };
    Ok((roots, said))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::{Parsed, parse_serve};
    use crate::test_support::ExampleGame;

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("key_lists_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn options(arguments: &[String]) -> ServeOptions {
        match parse_serve::<ExampleGame>(arguments.to_vec()).unwrap() {
            Parsed::Run(options) => options,
            Parsed::ShowHelp => panic!("expected options"),
        }
    }

    fn words(text: &[&str]) -> Vec<String> {
        text.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn the_lists_are_beside_the_world_file_unless_others_are_named() {
        let world = Path::new("saves/home.vox");
        let beside = options(&words(&["--world", "saves/home.vox"]));
        assert_eq!(
            roots_file(&beside),
            Some(PathBuf::from("saves/home.vox.roots"))
        );
        assert_eq!(
            ops_file(Some(world), None),
            Some(PathBuf::from("saves/home.vox.ops"))
        );
        assert_eq!(
            rules_file(Some(world), None),
            Some(PathBuf::from("saves/home.vox.rules"))
        );
        assert_eq!(
            log_file(Path::new("saves/home.vox.rules")),
            Some(PathBuf::from("saves/home.vox.rules.log"))
        );
        let named = options(&words(&["--world", "saves/home.vox", "--roots", "who"]));
        assert_eq!(roots_file(&named), Some(PathBuf::from("who")));
        assert_eq!(
            ops_file(Some(world), Some(PathBuf::from("them"))),
            Some(PathBuf::from("them"))
        );
        assert_eq!(roots_file(&options(&[])), None);
        assert_eq!(ops_file(None, None), None);
        assert_eq!(rules_file(None, None), None);
    }

    #[test]
    fn a_list_is_read_back_as_written_and_a_bad_line_is_an_error_that_names_it() {
        let folder = scratch("read");
        let path = folder.join("list");
        assert_eq!(read(&path), Ok(BTreeSet::new()), "no file is an empty list");
        let keys: BTreeSet<PlayerKey> = [4, 1].map(|byte| PlayerKey::new([byte; 32])).into();
        write(&path, OPS_HEADING, &keys).unwrap();
        assert_eq!(read(&path), Ok(keys.clone()));
        let first = PlayerKey::new([1; 32]);
        std::fs::write(&path, format!("\n# hers\n  {first}  \n")).unwrap();
        assert_eq!(read(&path), Ok([first].into()));
        std::fs::write(&path, format!("{first}\nnot a key\n")).unwrap();
        let error = read(&path).unwrap_err();
        assert!(error.contains("line 2"), "{error}");
        assert!(ops_kept_in(path).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_rules_and_their_log_are_written_and_read_back_and_a_bad_line_stops_the_start() {
        let folder = scratch("rules");
        let path = folder.join("home.rules");
        let log = folder.join("home.rules.log");
        let powers = folder.join("home.rules.powers");
        let mut files = RuleFiles {
            rules: path.clone(),
            log: log.clone(),
            powers: powers.clone(),
        };
        assert!(rules_kept_in(path.clone()).is_ok(), "no files are no rules");
        files.keep("group red\n").unwrap();
        files.record("1\tconsole\tfirst").unwrap();
        files.record("2\tconsole\tsecond").unwrap();
        files.keep("group blue\n").unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.starts_with('#'), "{written}");
        assert!(written.ends_with("group blue\n"), "{written}");
        assert!(!written.contains("group red"), "the whole is written anew");
        assert_eq!(
            std::fs::read_to_string(&log).unwrap(),
            "1\tconsole\tfirst\n2\tconsole\tsecond\n",
            "the log only grows"
        );
        assert!(rules_kept_in(path.clone()).is_ok());
        // the marks and loans are beside the rules, and a line of them that is none stops the start as one of the rules does
        files
            .keep_function_powers("home\tconsole\ttest:tp\tread:score:1\tdef home(): pass\n")
            .unwrap();
        assert!(std::fs::read_to_string(&powers).unwrap().starts_with('#'));
        assert!(rules_kept_in(path.clone()).is_ok());
        std::fs::write(&powers, "# given\nnot a line of them\n").unwrap();
        let error = rules_kept_in(path.clone()).unwrap_err();
        assert!(
            error.contains("line 2") && error.contains("home.rules.powers"),
            "{error}"
        );
        std::fs::remove_file(&powers).unwrap();
        // the log decides nothing: a damaged one does not stop the start
        std::fs::write(&log, [0xff, 0xfe, b'\n']).unwrap();
        assert!(rules_kept_in(path.clone()).is_ok());
        std::fs::write(&path, "group blue\nnot a rule\n").unwrap();
        let error = rules_kept_in(path).unwrap_err();
        assert!(
            error.contains("line 2") && error.contains("home.rules"),
            "{error}"
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_server_with_no_root_prints_a_code_and_one_with_a_root_does_not() {
        let folder = scratch("serving");
        let path = folder.join("roots");
        let named = path.to_str().unwrap().to_owned();
        let (roots, said) = roots_for_serving(&options(&words(&["--roots", &named]))).unwrap();
        assert!(said[1].starts_with("  /perm become_root "), "{said:?}");
        assert_eq!(said.len(), 2);
        assert!(format!("{roots:?}").contains("has_setup_code: true"));
        assert!(!path.exists(), "nothing to keep yet");
        // a key said on the command line is added to the file, and then there is no code
        let key = PlayerKey::new([6; 32]).to_string();
        let (roots, said) =
            roots_for_serving(&options(&words(&["--roots", &named, "--root", &key]))).unwrap();
        assert_eq!(said, ["one key is root"]);
        assert!(format!("{roots:?}").contains("has_setup_code: false"));
        assert_eq!(read(&path).unwrap().len(), 1);
        let (_, said) = roots_for_serving(&options(&words(&["--roots", &named]))).unwrap();
        assert_eq!(said, ["one key is root"], "it is in the file now");
        // with nowhere to keep it the code says so
        let (_, said) = roots_for_serving(&options(&[])).unwrap();
        assert_eq!(said.len(), 3, "{said:?}");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn one_file_cannot_be_two_things() {
        for arguments in [
            &["--roots", "who", "--ops", "who"][..],
            &["--world", "home.vox", "--roots", "home.vox.ops"],
            &["--world", "home.vox", "--ops", "home.vox.roots"],
            &["--rules", "who", "--ops", "who"],
            &["--world", "home.vox", "--rules", "home.vox"],
            &["--world", "home.vox", "--rules", "home.vox.roots"],
            &["--rules", "who", "--roots", "who.log"],
            &["--rules", "who", "--roots", "who.powers"],
        ] {
            let error = roots_for_serving(&options(&words(arguments))).unwrap_err();
            assert!(error.contains("the same file"), "{arguments:?}: {error}");
        }
    }
}
