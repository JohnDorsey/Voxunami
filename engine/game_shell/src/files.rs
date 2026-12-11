//! The files a game reads and writes: worlds and recordings.

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use namespaced_id::NamespacedId;
use replay::RecordingConnection;
use secret_derivation::WorldSecret;
use transport::Connection;
use world_storage::{DirectoryShipFiles, ParsedWorld, WorldData, private_file_beside};

use crate::definition::GameContent;

/// What to do about the private file beside a world file, which holds the secrets of its materials.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrivateFileUse {
    /// Open it, and refuse a world whose file is missing or is not its own.
    #[default]
    Open,
    /// Leave it alone (`--without-private-file`): no materials are made, and no save writes one.
    RunWithout,
}

impl PrivateFileUse {
    /// What the `--without-private-file` flag of a command line asks for.
    pub fn from_flag(without: bool) -> Self {
        if without {
            Self::RunWithout
        } else {
            Self::Open
        }
    }
}

/// The world in `path` if the file exists, else a new world with `seed`, with its private file.
pub fn open_world<Content: GameContent>(
    content: &mut Content,
    path: Option<&Path>,
    seed: u64,
) -> Result<WorldData, String> {
    open_world_with(content, path, seed, PrivateFileUse::Open, None)
}

/// As [`open_world`], told what to do about the private file, and what the materials of a world that has none yet are to be made from
/// (`--material-seed`; without one, from the system's randomness). A world whose materials were made otherwise is refused.
///
///
/// A world opened this way is opened to be run, so its planets' materials are made and placed (see [`crate::place_planet_materials`]), which starts the world's
/// secret if it has none.
pub fn open_world_with<Content: GameContent>(
    content: &mut Content,
    path: Option<&Path>,
    seed: u64,
    private_file: PrivateFileUse,
    material_seed: Option<&str>,
) -> Result<WorldData, String> {
    let mut world = read_world(content, path, seed)?;
    if let Some(path) = path {
        open_private_file(&mut world, path, private_file)?;
    }
    if let Some(material_seed) = material_seed {
        use_material_seed(content, &mut world, material_seed)?;
    }
    crate::place_planet_materials(content, &mut world)?;
    Ok(world)
}

/// Starts the secret of a world that is to have materials and has none yet from `material_seed`, and refuses a world that has another.
fn use_material_seed<Content: GameContent>(
    content: &mut Content,
    world: &mut WorldData,
    material_seed: &str,
) -> Result<(), String> {
    // (A game without materials, or a world with no planet to have them, is given no secret and no private file.)
    if content.material_generator().is_none()
        || (world.private_world().is_none() && world.planets_with_material_slots().is_empty())
    {
        return Ok(());
    }
    let chosen = || WorldSecret::from_chosen_seed(material_seed);
    let Ok(private) = world.private_world_or_start(chosen) else {
        return Ok(());
    };
    if private.started_with(&chosen()) {
        Ok(())
    } else {
        Err(
            "this world already has materials, and they were not made with this --material-seed: \
             leave the option out to open the world as it is"
                .to_owned(),
        )
    }
}

/// Opens (or leaves alone, if told to) the private file beside the world file at `path`.
fn open_private_file(
    world: &mut WorldData,
    path: &Path,
    private_file: PrivateFileUse,
) -> Result<(), String> {
    match private_file {
        PrivateFileUse::RunWithout => world.run_without_private_file(),
        PrivateFileUse::Open => {
            let beside = private_file_beside(path);
            let refused = |why: String| {
                format!(
                    "{}: {why} (--without-private-file runs the world without its materials)",
                    beside.display()
                )
            };
            let bytes = match std::fs::read(&beside) {
                Ok(bytes) => Some(bytes),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(refused(error.to_string())),
            };
            world
                .open_private_file(bytes.as_deref())
                .map_err(|error| refused(error.to_string()))?;
        }
    }
    Ok(())
}

/// The world file alone.
fn read_world<Content: GameContent>(
    content: &mut Content,
    path: Option<&Path>,
    seed: u64,
) -> Result<WorldData, String> {
    let Some(path) = path.filter(|path| path.exists()) else {
        return Ok(content.new_world(seed));
    };
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let parsed =
        ParsedWorld::parse(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    let world_seed = parsed.world_seed();
    let (world, mut report) = parsed
        .load(content.load_context(world_seed))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    // Blocks the game makes from their names (materials) are made now, and are not missing content.
    if content.define_loaded_blocks() > 0 {
        let data = content.package_data();
        report.missing_content.retain(|(kind, identifier)| {
            *kind != data.block_registry
                || data
                    .raw_of(identifier)
                    .is_none_or(|raw| data.blocks[raw as usize].1.is_none())
        });
    }
    let missing = report.missing_namespaces();
    if !missing.is_empty() {
        println!(
            "note: the world uses content from plugins that are not loaded ({}); it is kept as it is",
            missing.into_iter().collect::<Vec<_>>().join(", ")
        );
    }
    Ok(world)
}

/// Saves the world to `path`, its private file beside it if it has materials, and the files of its ships to the folder beside it: the
/// private file first and the world file last, so that whatever happens there is a world that can be read.
pub fn save_world<Content: GameContent>(
    content: &Content,
    world: &mut WorldData,
    path: &Path,
) -> Result<(), String> {
    world.prune_unmodified_overrides();
    let save = world
        .save_with_ships(&content.registries())
        .map_err(|error| format!("{}: {error}", path.display()))?;
    save.write(path, &mut DirectoryShipFiles::beside(path))
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// Wraps `connection` so what it receives is recorded to `path`.
pub fn record_connection<C: Connection + 'static>(
    connection: C,
    path: &Path,
) -> Result<Box<dyn Connection>, String> {
    let file = File::create(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let recording = RecordingConnection::new(connection, BufWriter::new(file))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(Box::new(recording))
}

/// Opens a recording for playback.
pub fn open_recording(path: &Path) -> Result<replay::ReplayConnection<BufReader<File>>, String> {
    let file = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    replay::ReplayConnection::new(BufReader::new(file))
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// The game a recording was made by, from its welcome.
pub fn recorded_game(path: &Path) -> Result<NamespacedId, String> {
    replay::read_welcome(path)
        .map(|welcome| welcome.game)
        .map_err(|error| format!("{}: {error}", path.display()))
}
