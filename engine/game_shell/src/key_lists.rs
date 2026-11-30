//! The lists of keys a server is run with (scripting-spec.md 7.8): who is root and who is an op. Each is a text file of one
//! public key a line, kept apart from the world, since it says who may do what with the server and not what the world is. Lines
//! that are blank or start with `#` are not read; a line that is neither those nor a key stops the server from starting, since
//! a list that is half read would say less than its owner meant. A list is read when the server starts and written when the
//! server changes it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use plugin_host::{ListKeeper, Ops, Roots};
use protocol::PlayerKey;
use world_storage::file::write_atomically;

use crate::options::ServeOptions;

const ROOTS_HEADING: &str =
    "# The public keys of those who may use everything on this server, one a line.\n";
const OPS_HEADING: &str = "# The public keys of the ops of this server, one a line.\n";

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

/// The keys in the file; none if there is no file.
fn read(path: &Path) -> Result<BTreeSet<PlayerKey>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    text.lines()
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
    let path = roots_file(options);
    // (an op list that was also the root list would make every op root at the next start)
    if path.is_some() && path == ops_file(options.world_file.as_deref(), options.ops_file.clone()) {
        return Err("the list of roots and the list of ops cannot be the same file".to_owned());
    }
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
        let named = options(&words(&["--world", "saves/home.vox", "--roots", "who"]));
        assert_eq!(roots_file(&named), Some(PathBuf::from("who")));
        assert_eq!(
            ops_file(Some(world), Some(PathBuf::from("them"))),
            Some(PathBuf::from("them"))
        );
        assert_eq!(roots_file(&options(&[])), None);
        assert_eq!(ops_file(None, None), None);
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
    fn one_file_cannot_be_both_lists() {
        for arguments in [
            &["--roots", "who", "--ops", "who"][..],
            &["--world", "home.vox", "--roots", "home.vox.ops"],
            &["--world", "home.vox", "--ops", "home.vox.roots"],
        ] {
            let error = roots_for_serving(&options(&words(arguments))).unwrap_err();
            assert!(error.contains("the same file"), "{arguments:?}: {error}");
        }
    }
}
