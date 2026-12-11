//! The command lines of a game: playing, and watching a recording.

use std::path::PathBuf;

use renderer::AdapterPreference;

use crate::definition::GameDefinition;

/// The help for playing `G`.
pub fn play_usage<G: GameDefinition>() -> String {
    let camera = G::default_camera();
    format!(
        "{title}: {summary}

Usage: voxunami {command} [options]
  --seed NUMBER                   terrain seed of a new world (default {seed})
  --material-seed TEXT            make a new world's materials from this, the same every time (default: new
                                  ones for every new world); anyone who knows it can work them all out
  --world FILE                    load this world if it exists, and save to it on exit
  --without-private-file          run --world without the private file beside it (FILE.private, the secrets
                                  of its materials), which is otherwise required of a world with materials
  --record FILE                   record what you see, to watch later with `voxunami replay`
  --host [ADDRESS]                also let others join over the network (default port {port})
  --join ADDRESS                  join a game hosted elsewhere instead of starting one
  --packs DIRECTORY               load the data packs in this folder into the server this starts
  --identity FILE                 the key that says who you are to servers (default: made once, in the
                                  game data folder; keep it to stay the same player)
  --nickname NAME                 what you would like to be called in chat (letters, digits and _,
                                  at most 32; default: player; a server may add a number if it is taken)
  --autosave SECONDS              save the world to --world this often while playing
  --view-radius BRICKS            how far to see, in 32-voxel bricks (default 12)
  --adapter discrete|integrated   which GPU to use (default: best available)
  --size WIDTHxHEIGHT             window or image size (default 1280x720)
  --camera X,Y,Z                  start position in voxels (default {x},{y},{z})
  --yaw DEGREES --pitch DEGREES   start orientation (default {yaw}, {pitch})
  --time TIME                     pin the sun at a time of day for you (noon, midnight, 18:30);
                                  by default it follows the world's clock
  --shadows on|off                shadows of the terrain (default on); .shadows changes it while playing
  --pixel-shadows on|off          every pixel of a block's picture wholly lit or wholly shaded (default off);
                                  .pixelshadows changes it while playing
  --map-release on|off            let go at once of the pictures made for a map that is taken away
                                  (default on); .maprelease changes it while playing
  --map                           draw the map (a camera that goes round the player) in a screenshot or a
                                  benchmark; --map-distance VOXELS, --map-azimuth DEGREES and
                                  --map-elevation DEGREES place it (each implies --map)
  --shader-pack NAME              start with this shader pack (its id or name, or the beginning of one);
                                  .shader changes it while playing
  --shader-packs DIRECTORY        shader packs to choose from besides the `shaderpacks` folder of the
                                  game data folder
  --watch                         read shader packs and their settings (and the engine's shaders, with
                                  --engine-shaders) again when their files change; .reload does it at once.
                                  A server this starts with --packs reads those again too
  --interface DIRECTORY           your own screens, looks and words over the server's, in this window only
  --texture-pack DIRECTORY        draw blocks with the pictures in this folder where it has them
                                  (NAMESPACE/textures/NAME.png, as `stone_top.png`, with `_s` and `_n`
                                  companions); .reload pictures and --watch read it again. Without it,
                                  a folder named `plugins` in the folder you start from is used (for now,
                                  so that what is painted in the source shows at once)
  --no-texture-pack               draw only with the pictures of the world, not the `plugins` folder
  --engine-shaders DIRECTORY      a developer's: read the engine's own shaders from this folder (the source's
                                  `engine/renderer/src`) instead of the program
  --screenshot FILE.png           render one image without a window and exit
  --benchmark                     time frames without a window and exit
  --no-vsync                      do not wait for the display refresh
  --exit-after SECONDS            close the window after this long
  --help                          show this text

Controls: click the window to capture the mouse (hold Left Alt to use the pointer; coming back to the window takes the mouse again). / starts typing a command for
the server and . one for the window, which the server never sees (Enter sends it, Esc drops it):
.ambient 0-255 sets how bright a face is that no light reaches (0 is black), .help lists them.
{controls}",
        title = G::title(),
        summary = G::summary(),
        command = G::command(),
        seed = G::default_seed(),
        x = camera.position[0],
        y = camera.position[1],
        z = camera.position[2],
        yaw = camera.yaw_degrees,
        pitch = camera.pitch_degrees,
        controls = G::controls(),
        port = crate::host::DEFAULT_PORT,
    )
}

/// The help for preparing the ships of a world.
pub fn prepare_usage<G: GameDefinition>() -> String {
    format!(
        "{title}: make the ships of a world ready to be seen from afar.

Usage: voxunami prepare-ships {command} --world FILE [options]
  --world FILE                    the world to prepare (it is written again when it is done)
  --packs DIRECTORY               load the data packs in this folder
  --help                          show this text

Brings every ship into memory in a server with no player, lets it make the nodes a far view is drawn from, and saves the world: the ships are in
files again with their nodes beside them. Nothing moves, and the clock of the world is as it was. A ship that waits for those aboard is left as it is.
Needed for a world that was saved before ships were kept ready, and for ships that were made by another program; a world that is saved by a game as
it ends is ready already.",
        title = G::title(),
        command = G::command(),
    )
}

/// Reads what preparing the ships of a world was asked for: the world is needed.
pub fn parse_prepare(
    arguments: impl IntoIterator<Item = String>,
) -> Result<Parsed<crate::prepare::PrepareOptions>, String> {
    let (mut world_file, mut packs) = (None, None);
    let mut arguments = arguments.into_iter();
    while let Some(flag) = arguments.next() {
        let mut value = |flag: &str| {
            arguments
                .next()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match flag.as_str() {
            "--help" | "-h" => return Ok(Parsed::ShowHelp),
            "--world" => world_file = Some(PathBuf::from(value(&flag)?)),
            "--packs" => packs = Some(PathBuf::from(value(&flag)?)),
            other => return Err(format!("unknown option {other:?}; try --help")),
        }
    }
    let world_file = world_file.ok_or("which world? --world FILE is needed")?;
    Ok(Parsed::Run(crate::prepare::PrepareOptions {
        world_file,
        packs,
    }))
}

/// The help for running a server with no window.
pub fn serve_usage<G: GameDefinition>() -> String {
    format!(
        "{title}: run a dedicated server.

Usage: voxunami serve {command} [options]
  --listen ADDRESS                where to accept players (default 0.0.0.0:{port})
  --seed NUMBER                   terrain seed of a new world (default {seed})
  --material-seed TEXT            make a new world's materials from this, the same every time (default: new
                                  ones for every new world); anyone who knows it can work them all out
  --world FILE                    load this world if it exists, and save to it
  --without-private-file          run --world without the private file beside it (FILE.private, the secrets
                                  of its materials), which is otherwise required of a world with materials
  --packs DIRECTORY               load the data packs in this folder
  --watch                         read the packs again, and tell the players, when their files change
  --autosave SECONDS              save the world this often (default 60 with --world)
  --view-radius BRICKS            the view radius players are expected to use (default 12)
  --ship-simulation-distance N    ships move while a player is within N voxels of them (default 1024)
  --ship-unload-distance N        ships farther than N voxels from every player are put in files (default 1024;
                                  not less than the simulation distance)
  --ship-logout-policy POLICY     chair, always-stay or always-vanish: what a pilot's logout does to their ship
                                  (default chair: each ship does what it says)
  --roots FILE                    the keys of those who may use everything, one a line (default: the world file with
                                  .roots after its name)
  --root KEY                      add a player's key to that list (a player's .key shows theirs); may be said again
  --ops FILE                      the keys of the ops, one a line, written when /perm changes them (default: the world
                                  file with .ops after its name)
  --rules FILE                    the groups and rules /perm writes (default: the world file with .rules after its
                                  name); the changes are logged beside it, with .log after its name
  --help                          show this text

While the list is empty the server prints a code, and the first player to type /perm become_root CODE becomes root.
What is typed here is run as a command of the console, which may use everything (/perm group add op NAME, say).

Players join with `voxunami {command} --join HOST[:PORT]`. The server saves on Ctrl-C.
There are no passwords or encryption: run it on networks you trust.",
        title = G::title(),
        command = G::command(),
        port = crate::host::DEFAULT_PORT,
        seed = G::default_seed(),
    )
}

/// The help for watching a recording.
pub fn replay_usage() -> String {
    "Watch a recording made with `voxunami GAME --record`.

Usage: voxunami replay FILE [options]
  --view-radius BRICKS            how far to see, in bricks (default 12; at most what was recorded)
  --adapter discrete|integrated   which GPU to use (default: best available)
  --size WIDTHxHEIGHT             window or image size (default 1280x720)
  --screenshot FILE.png           render the view at --tick (default: the end) and exit
  --tick NUMBER                   the tick to render with --screenshot
  --time TIME                     pin the sun at a time of day (noon, midnight, 18:30), not the recorded clock
  --shadows on|off                shadows of the terrain (default on)
  --shader-pack NAME              draw with this shader pack (its id or name, or the beginning of one)
  --shader-packs DIRECTORY        shader packs to choose from besides the `shaderpacks` folder of the
                                  game data folder
  --watch                         read shader packs and their settings (and the engine's shaders, with
                                  --engine-shaders) again when their files change; .reload does it at once
  --interface DIRECTORY           your own screens, looks and words over the server's, in this window only
  --texture-pack DIRECTORY        draw blocks with the pictures in this folder where it has them
                                  (NAMESPACE/textures/NAME.png, as `stone_top.png`, with `_s` and `_n`
                                  companions); .reload pictures and --watch read it again. Without it,
                                  a folder named `plugins` in the folder you start from is used (for now,
                                  so that what is painted in the source shows at once)
  --no-texture-pack               draw only with the pictures of the world, not the `plugins` folder
  --engine-shaders DIRECTORY      a developer's: read the engine's own shaders from this folder (the source's
                                  `engine/renderer/src`) instead of the program
  --no-vsync                      do not wait for the display refresh
  --exit-after SECONDS            close the window after this long
  --help                          show this text

The recording plays in real time, from the recorded player's point of view."
        .to_owned()
}

/// What both commands share.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewOptions {
    pub adapter: AdapterPreference,
    pub view_radius: i128,
    pub width: u32,
    pub height: u32,
    pub vsync: bool,
    pub exit_after_seconds: Option<f32>,
    pub screenshot: Option<PathBuf>,
    /// The time of day to pin the sun at, in minutes from midnight (`--time`), instead of following the world's clock.
    pub time: Option<u16>,
    /// Whether the terrain casts shadows (`--shadows`); on by default.
    pub shadows: bool,
    /// Whether each pixel of a block's picture is wholly in the light or wholly in a shadow (`--pixel-shadows`); off by default.
    pub pixelated_shadows: bool,
    /// Whether the pictures made for a map that is kept ready are let go of when it is taken away (`--map-release`); on by default.
    pub release_map_pictures: bool,
    /// The map to draw instead of the player's eyes in a screenshot or a benchmark (`--map` and the options that place it).
    pub map: Option<MapStart>,
    /// A folder of shader packs besides the one in the game data folder (`--shader-packs`).
    pub shader_packs: Option<PathBuf>,
    /// The shader pack to start with (`--shader-pack`): an id or a name, or the beginning of one.
    pub shader_pack: Option<String>,
    /// A folder of loose pictures that override the world's block pictures on this client (`--texture-pack`: `NAMESPACE/textures/NAME.png`, see [`crate::texture_pack`]); read at
    /// the start, and again by `.reload pictures` and, with `--watch`, when the files change.
    pub texture_pack: Option<PathBuf>,
    /// The player's own interface folder (`--interface`): `screens`, `screen_additions`, `styles` and `languages`, over what
    /// the server sends, for this window only.
    pub interface_folder: Option<PathBuf>,
    /// Whether `--no-texture-pack` was given: no folder is read, not even [`DEFAULT_TEXTURE_PACK`] (see [`ViewOptions::use_default_texture_pack`]).
    pub no_texture_pack: bool,
    /// The folder to read the engine's own shaders from instead of the program (`--engine-shaders`): a developer's, `engine/renderer/src` of the source, so that a change to a
    /// shader shows without making the program again (`.reload engine-shaders`, or by itself with `--watch`). `None` is the shaders the program has.
    pub engine_shaders: Option<PathBuf>,
    /// Whether what can be reloaded (shader packs and their settings) is reloaded by itself when its files change (`--watch`); off by default. `.reload` always works.
    pub watch: bool,
}

/// The folder of pictures a client reads when `--texture-pack` is not given (and `--no-texture-pack` is not): the `plugins` folder of the source, as seen from the folder the
/// program is started in. Only the commands `play` and `replay` do this, not the option parser, so a test that parses or builds options never reads a folder.
pub const DEFAULT_TEXTURE_PACK: &str = "plugins";

impl ViewOptions {
    /// Chooses [`DEFAULT_TEXTURE_PACK`] if no folder was asked for or refused and `default_exists` says that the folder is there.
    pub fn use_default_texture_pack(&mut self, default_exists: bool) {
        if self.texture_pack.is_none() && !self.no_texture_pack && default_exists {
            self.texture_pack = Some(PathBuf::from(DEFAULT_TEXTURE_PACK));
        }
    }
}

impl Default for ViewOptions {
    fn default() -> Self {
        Self {
            adapter: AdapterPreference::HighPerformance,
            view_radius: 12,
            width: 1280,
            height: 720,
            vsync: true,
            exit_after_seconds: None,
            screenshot: None,
            time: None,
            shadows: true,
            pixelated_shadows: false,
            release_map_pictures: true,
            map: None,
            shader_packs: None,
            engine_shaders: None,
            texture_pack: None,
            interface_folder: None,
            no_texture_pack: false,
            shader_pack: None,
            watch: false,
        }
    }
}

/// Where the map starts in a screenshot or a benchmark (`--map`): round the player, as far as the distance says, at these angles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapStart {
    /// How far from the player's body, in voxels; `None` is the distance the map starts at.
    pub distance: Option<f64>,
    /// Degrees round the player's up axis, from straight back (`Orbit::azimuth`).
    pub azimuth_degrees: f64,
    /// Degrees above the level (`Orbit::elevation`).
    pub elevation_degrees: f64,
}

impl Default for MapStart {
    /// The map as `Session::show_map` starts it.
    fn default() -> Self {
        Self {
            distance: None,
            azimuth_degrees: 0.0,
            elevation_degrees: 0.5_f64.to_degrees(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlayOptions {
    pub view: ViewOptions,
    pub seed: u64,
    /// What a new world's materials are made from (`--material-seed`): `None` for the system's randomness.
    pub material_seed: Option<String>,
    pub world_file: Option<PathBuf>,
    /// Run the world without the private file beside it (`--without-private-file`).
    pub without_private_file: bool,
    pub record: Option<PathBuf>,
    /// Accept players over the network here, as well as the one at this computer.
    pub host: Option<String>,
    /// Join a server here instead of running one.
    pub join: Option<String>,
    /// Where the player's private key is kept: `None` for the file in the game data folder.
    pub identity: Option<PathBuf>,
    /// What the player would like to be called to other players: `None` for `player`. A server makes a valid, unused nickname of it.
    pub nickname: Option<String>,
    /// A directory of data packs for the server this runs.
    pub packs: Option<PathBuf>,
    pub autosave_seconds: Option<f32>,
    pub camera: [f64; 3],
    pub yaw_degrees: f64,
    pub pitch_degrees: f64,
    pub benchmark: bool,
}

impl PlayOptions {
    /// What to ask servers to call this player.
    pub fn nickname(&self) -> &str {
        self.nickname.as_deref().unwrap_or("player")
    }

    /// The options a command line without arguments gives for game `G`.
    pub fn defaults_for<G: GameDefinition>() -> Self {
        let camera = G::default_camera();
        Self {
            view: ViewOptions::default(),
            seed: G::default_seed(),
            material_seed: None,
            world_file: None,
            without_private_file: false,
            record: None,
            host: None,
            join: None,
            identity: None,
            nickname: None,
            packs: None,
            autosave_seconds: None,
            camera: camera.position,
            yaw_degrees: camera.yaw_degrees,
            pitch_degrees: camera.pitch_degrees,
            benchmark: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplayOptions {
    pub view: ViewOptions,
    pub file: PathBuf,
    pub tick: Option<u64>,
}

/// What a command line asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Parsed<T> {
    Run(T),
    ShowHelp,
}

fn parse_number<T: std::str::FromStr>(flag: &str, text: &str) -> Result<T, String> {
    text.parse()
        .map_err(|_| format!("{flag}: {text:?} is not a valid number"))
}

/// Reads the options both commands share. Returns false if `flag` is not one of them.
fn parse_view_flag(
    view: &mut ViewOptions,
    flag: &str,
    arguments: &mut impl Iterator<Item = String>,
) -> Result<bool, String> {
    let mut value = |flag: &str| {
        arguments
            .next()
            .ok_or_else(|| format!("{flag} needs a value"))
    };
    match flag {
        "--adapter" => {
            view.adapter = match value(flag)?.as_str() {
                "discrete" | "best" => AdapterPreference::HighPerformance,
                "integrated" => AdapterPreference::Integrated,
                other => return Err(format!("--adapter: unknown kind {other:?}")),
            };
        }
        "--view-radius" => {
            view.view_radius = parse_number(flag, &value(flag)?)?;
            if !(1..=16).contains(&view.view_radius) {
                return Err("--view-radius must be between 1 and 16".to_owned());
            }
        }
        "--size" => {
            let text = value(flag)?;
            let (width, height) = text
                .split_once('x')
                .ok_or_else(|| format!("--size: {text:?} should look like 1280x720"))?;
            view.width = parse_number(flag, width)?;
            view.height = parse_number(flag, height)?;
            if view.width == 0 || view.height == 0 {
                return Err("--size must be positive".to_owned());
            }
        }
        "--shader-packs" => view.shader_packs = Some(PathBuf::from(value(flag)?)),
        "--interface" => view.interface_folder = Some(PathBuf::from(value(flag)?)),
        "--texture-pack" => {
            view.texture_pack = Some(PathBuf::from(value(flag)?));
            view.no_texture_pack = false;
        }
        "--no-texture-pack" => {
            view.texture_pack = None;
            view.no_texture_pack = true;
        }
        "--engine-shaders" => view.engine_shaders = Some(PathBuf::from(value(flag)?)),
        "--shader-pack" => view.shader_pack = Some(value(flag)?),
        "--watch" => view.watch = true,
        "--screenshot" => view.screenshot = Some(PathBuf::from(value(flag)?)),
        "--no-vsync" => view.vsync = false,
        "--exit-after" => view.exit_after_seconds = Some(parse_number(flag, &value(flag)?)?),
        "--time" => {
            let text = value(flag)?;
            view.time = Some(
                crate::client_commands::minutes_of_day(&text).ok_or_else(|| {
                    format!("--time: {text:?} should be noon, midnight, or a time like 7 or 18:30")
                })?,
            );
        }
        "--shadows" => {
            view.shadows = match value(flag)?.as_str() {
                "on" => true,
                "off" => false,
                other => return Err(format!("--shadows: {other:?} should be on or off")),
            };
        }
        "--pixel-shadows" => {
            view.pixelated_shadows = match value(flag)?.as_str() {
                "on" => true,
                "off" => false,
                other => return Err(format!("--pixel-shadows: {other:?} should be on or off")),
            };
        }
        "--map" => {
            view.map.get_or_insert_with(MapStart::default);
        }
        "--map-distance" => {
            let distance: f64 = parse_number(flag, &value(flag)?)?;
            if !(distance.is_finite() && distance > 0.0) {
                return Err("--map-distance must be a number of voxels over nothing".to_owned());
            }
            view.map.get_or_insert_with(MapStart::default).distance = Some(distance);
        }
        "--map-azimuth" => {
            let degrees = parse_number(flag, &value(flag)?)?;
            view.map
                .get_or_insert_with(MapStart::default)
                .azimuth_degrees = degrees;
        }
        "--map-elevation" => {
            let degrees = parse_number(flag, &value(flag)?)?;
            view.map
                .get_or_insert_with(MapStart::default)
                .elevation_degrees = degrees;
        }
        "--map-release" => {
            view.release_map_pictures = match value(flag)?.as_str() {
                "on" => true,
                "off" => false,
                other => return Err(format!("--map-release: {other:?} should be on or off")),
            };
        }
        _ => return Ok(false),
    }
    Ok(true)
}

pub fn parse_play<G: GameDefinition>(
    arguments: impl IntoIterator<Item = String>,
) -> Result<Parsed<PlayOptions>, String> {
    let mut options = PlayOptions::defaults_for::<G>();
    let mut arguments = arguments.into_iter();
    while let Some(flag) = arguments.next() {
        if flag == "--help" || flag == "-h" {
            return Ok(Parsed::ShowHelp);
        }
        if parse_view_flag(&mut options.view, &flag, &mut arguments)? {
            continue;
        }
        let mut value = |flag: &str| {
            arguments
                .next()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match flag.as_str() {
            "--seed" => options.seed = parse_number(&flag, &value(&flag)?)?,
            "--material-seed" => options.material_seed = Some(value(&flag)?),
            "--world" => options.world_file = Some(PathBuf::from(value(&flag)?)),
            "--without-private-file" => options.without_private_file = true,
            "--record" => options.record = Some(PathBuf::from(value(&flag)?)),
            "--host" => options.host = Some(complete_address(&value(&flag)?, "0.0.0.0")),
            "--join" => options.join = Some(complete_address(&value(&flag)?, "127.0.0.1")),
            "--identity" => options.identity = Some(PathBuf::from(value(&flag)?)),
            "--nickname" => options.nickname = Some(value(&flag)?),
            "--packs" => options.packs = Some(PathBuf::from(value(&flag)?)),
            "--autosave" => options.autosave_seconds = Some(parse_number(&flag, &value(&flag)?)?),
            "--camera" => {
                let text = value(&flag)?;
                let parts: Vec<&str> = text.split(',').collect();
                let [x, y, z] = parts[..] else {
                    return Err(format!("--camera: {text:?} should look like 16,110,16"));
                };
                options.camera = [
                    parse_number(&flag, x)?,
                    parse_number(&flag, y)?,
                    parse_number(&flag, z)?,
                ];
            }
            "--yaw" => options.yaw_degrees = parse_number(&flag, &value(&flag)?)?,
            "--pitch" => options.pitch_degrees = parse_number(&flag, &value(&flag)?)?,
            "--benchmark" => options.benchmark = true,
            other => return Err(format!("unknown option {other:?}; try --help")),
        }
    }
    if options.join.is_some()
        && (options.host.is_some()
            || options.world_file.is_some()
            || options.packs.is_some()
            || options.autosave_seconds.is_some()
            || options.material_seed.is_some())
    {
        return Err("--join plays on someone else's server: it cannot be combined with --host, --world, --packs, --autosave or --material-seed".to_owned());
    }
    refuse_a_material_seed_without_materials(
        options.material_seed.as_deref(),
        options.without_private_file,
    )?;
    if options.autosave_seconds.is_some() && options.world_file.is_none() {
        return Err("--autosave needs --world to say where to save".to_owned());
    }
    if options.without_private_file && options.world_file.is_none() {
        return Err("--without-private-file needs --world: it is that world's file".to_owned());
    }
    if options
        .autosave_seconds
        .is_some_and(|seconds| seconds <= 0.0)
    {
        return Err("--autosave must be a positive number of seconds".to_owned());
    }
    Ok(Parsed::Run(options))
}

/// A world run without its private file makes no materials, so there is nothing for a seed of them to say.
fn refuse_a_material_seed_without_materials(
    material_seed: Option<&str>,
    without_private_file: bool,
) -> Result<(), String> {
    if material_seed.is_some() && without_private_file {
        return Err("--material-seed cannot be combined with --without-private-file, which runs the world without materials".to_owned());
    }
    Ok(())
}

/// What a dedicated server was asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct ServeOptions {
    pub listen: String,
    pub seed: u64,
    /// What a new world's materials are made from (`--material-seed`): `None` for the system's randomness.
    pub material_seed: Option<String>,
    pub world_file: Option<PathBuf>,
    /// Run the world without the private file beside it (`--without-private-file`).
    pub without_private_file: bool,
    /// A directory of data packs.
    pub packs: Option<PathBuf>,
    /// Read `packs` again by itself when its files change (`--watch`).
    pub watch: bool,
    pub autosave_seconds: f32,
    pub view_radius: i128,
    /// How ships are kept.
    pub ships: server::ShipSettings,
    /// Where the list of root keys is kept (`--roots`): `None` is beside the world file, or nowhere without one.
    pub roots_file: Option<PathBuf>,
    /// Keys to add to the list (`--root`).
    pub root_keys: Vec<protocol::PlayerKey>,
    /// Where the list of ops is kept (`--ops`): `None` is beside the world file, or nowhere without one.
    pub ops_file: Option<PathBuf>,
    /// Where the rules are kept (`--rules`): `None` is beside the world file, or nowhere without one.
    pub rules_file: Option<PathBuf>,
}

pub fn parse_serve<G: GameDefinition>(
    arguments: impl IntoIterator<Item = String>,
) -> Result<Parsed<ServeOptions>, String> {
    let mut options = ServeOptions {
        listen: format!("0.0.0.0:{}", crate::host::DEFAULT_PORT),
        seed: G::default_seed(),
        material_seed: None,
        world_file: None,
        without_private_file: false,
        packs: None,
        watch: false,
        autosave_seconds: 60.0,
        view_radius: ViewOptions::default().view_radius,
        ships: server::ShipSettings::default(),
        roots_file: None,
        root_keys: Vec::new(),
        ops_file: None,
        rules_file: None,
    };
    let mut arguments = arguments.into_iter();
    while let Some(flag) = arguments.next() {
        let mut value = |flag: &str| {
            arguments
                .next()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match flag.as_str() {
            "--help" | "-h" => return Ok(Parsed::ShowHelp),
            "--listen" => options.listen = complete_address(&value(&flag)?, "0.0.0.0"),
            "--seed" => options.seed = parse_number(&flag, &value(&flag)?)?,
            "--material-seed" => options.material_seed = Some(value(&flag)?),
            "--world" => options.world_file = Some(PathBuf::from(value(&flag)?)),
            "--without-private-file" => options.without_private_file = true,
            "--packs" => options.packs = Some(PathBuf::from(value(&flag)?)),
            "--watch" => options.watch = true,
            "--autosave" => {
                options.autosave_seconds = parse_number(&flag, &value(&flag)?)?;
                if options.autosave_seconds <= 0.0 {
                    return Err("--autosave must be a positive number of seconds".to_owned());
                }
            }
            "--view-radius" => {
                options.view_radius = parse_number(&flag, &value(&flag)?)?;
                if !(1..=16).contains(&options.view_radius) {
                    return Err("--view-radius must be between 1 and 16".to_owned());
                }
            }
            "--roots" => options.roots_file = Some(PathBuf::from(value(&flag)?)),
            "--ops" => options.ops_file = Some(PathBuf::from(value(&flag)?)),
            "--rules" => options.rules_file = Some(PathBuf::from(value(&flag)?)),
            "--root" => {
                let typed = value(&flag)?;
                options.root_keys.push(typed.parse().map_err(|_| {
                    format!(
                        "--root: {typed:?} is not a player's key (64 hexadecimal digits; .key shows a player theirs)"
                    )
                })?);
            }
            "--ship-simulation-distance" => {
                options.ships.simulation_distance = parse_number(&flag, &value(&flag)?)?;
            }
            "--ship-unload-distance" => {
                options.ships.unload_distance = parse_number(&flag, &value(&flag)?)?;
            }
            "--ship-logout-policy" => {
                let name = value(&flag)?;
                options.ships.logout_policy =
                    server::LogoutPolicy::from_name(&name).ok_or_else(|| {
                        format!(
                            "--ship-logout-policy must be chair, always-stay or always-vanish, not {name:?}"
                        )
                    })?;
            }
            other => return Err(format!("unknown option {other:?}; try --help")),
        }
    }
    if options.without_private_file && options.world_file.is_none() {
        return Err("--without-private-file needs --world: it is that world's file".to_owned());
    }
    refuse_a_material_seed_without_materials(
        options.material_seed.as_deref(),
        options.without_private_file,
    )?;
    // The two distances are a pair: one that does not agree with the other (or with the one it was not given) is refused.
    server::ShipSettings::new(
        options.ships.simulation_distance,
        options.ships.unload_distance,
    )
    .map_err(|error| {
        format!(
            "--ship-simulation-distance {} and --ship-unload-distance {}: {error}",
            options.ships.simulation_distance, options.ships.unload_distance
        )
    })?;
    Ok(Parsed::Run(options))
}

/// An address as typed, made complete: with the default port added if it has none
/// (`example.org` becomes `example.org:24816`), and a bare port number such as `1234` meaning port
/// 1234 on `host_for_bare_port`.
pub fn complete_address(text: &str, host_for_bare_port: &str) -> String {
    if let Ok(port) = text.parse::<u16>() {
        return format!("{host_for_bare_port}:{port}");
    }
    let has_port = match text.rsplit_once(':') {
        Some((host, port)) => {
            port.parse::<u16>().is_ok() && (!host.contains(':') || host.ends_with(']'))
        }
        None => false,
    };
    if has_port {
        text.to_owned()
    } else if text.contains(':') && !text.starts_with('[') {
        format!("[{text}]:{}", crate::host::DEFAULT_PORT) // a bare IPv6 address
    } else {
        format!("{text}:{}", crate::host::DEFAULT_PORT)
    }
}

pub fn parse_replay(
    arguments: impl IntoIterator<Item = String>,
) -> Result<Parsed<ReplayOptions>, String> {
    let mut view = ViewOptions::default();
    let mut file = None;
    let mut tick = None;
    let mut arguments = arguments.into_iter();
    while let Some(flag) = arguments.next() {
        if flag == "--help" || flag == "-h" {
            return Ok(Parsed::ShowHelp);
        }
        if parse_view_flag(&mut view, &flag, &mut arguments)? {
            continue;
        }
        match flag.as_str() {
            "--tick" => {
                let text = arguments
                    .next()
                    .ok_or_else(|| "--tick needs a value".to_owned())?;
                tick = Some(parse_number("--tick", &text)?);
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown option {other:?}; try --help"));
            }
            path => {
                if file.replace(PathBuf::from(path)).is_some() {
                    return Err("only one recording can be watched at a time".to_owned());
                }
            }
        }
    }
    let file = file.ok_or_else(|| "which recording? give its file name".to_owned())?;
    Ok(Parsed::Run(ReplayOptions { view, file, tick }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::ExampleGame;

    fn arguments(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    fn play(text: &str) -> PlayOptions {
        match parse_play::<ExampleGame>(arguments(text)).unwrap() {
            Parsed::Run(options) => options,
            Parsed::ShowHelp => panic!("expected options"),
        }
    }

    fn view_after(text: &str, default_exists: bool) -> ViewOptions {
        let mut view = play(text).view;
        view.use_default_texture_pack(default_exists);
        view
    }

    #[test]
    fn the_plugins_folder_is_the_texture_pack_when_none_is_named_and_it_is_there() {
        assert_eq!(
            view_after("", true).texture_pack,
            Some(PathBuf::from(DEFAULT_TEXTURE_PACK))
        );
        assert_eq!(view_after("", false).texture_pack, None);
    }

    #[test]
    fn a_named_texture_pack_beats_the_default_and_no_texture_pack_turns_it_off() {
        assert_eq!(
            view_after("--texture-pack mine", true).texture_pack,
            Some(PathBuf::from("mine"))
        );
        assert_eq!(view_after("--no-texture-pack", true).texture_pack, None);
        // The last of the two wins, either way round.
        assert_eq!(
            view_after("--no-texture-pack --texture-pack mine", true).texture_pack,
            Some(PathBuf::from("mine"))
        );
        assert_eq!(
            view_after("--texture-pack mine --no-texture-pack", true).texture_pack,
            None
        );
    }

    #[test]
    fn parsing_alone_never_chooses_a_folder() {
        assert_eq!(play("").view.texture_pack, None);
    }

    #[test]
    fn no_arguments_gives_the_defaults() {
        assert_eq!(play(""), PlayOptions::defaults_for::<ExampleGame>());
    }

    #[test]
    fn every_play_option_is_read() {
        let parsed = play(
            "--adapter integrated --view-radius 8 --seed 7 --size 640x360 --camera 1.5,2,-3 \
             --yaw 90 --pitch -45 --screenshot out.png --benchmark --no-vsync --exit-after 2.5 \
             --world w.voxunami --record r.voxreplay --host 4000 --autosave 30 \n             --identity me.key --nickname Alex --packs my_packs --time 18:30 --shadows off \
             --map-release off --map-distance 100 --shader-pack cel --shader-packs my_shaders --watch --engine-shaders src_shaders --texture-pack my_pictures --interface my_screens",
        );
        assert_eq!(
            parsed,
            PlayOptions {
                view: ViewOptions {
                    adapter: AdapterPreference::Integrated,
                    view_radius: 8,
                    width: 640,
                    height: 360,
                    vsync: false,
                    exit_after_seconds: Some(2.5),
                    screenshot: Some(PathBuf::from("out.png")),
                    time: Some(18 * 60 + 30),
                    shadows: false,
                    pixelated_shadows: false,
                    release_map_pictures: false,
                    map: Some(MapStart {
                        distance: Some(100.0),
                        ..MapStart::default()
                    }),
                    shader_packs: Some(PathBuf::from("my_shaders")),
                    shader_pack: Some("cel".to_owned()),
                    engine_shaders: Some(PathBuf::from("src_shaders")),
                    texture_pack: Some(PathBuf::from("my_pictures")),
                    interface_folder: Some(PathBuf::from("my_screens")),
                    no_texture_pack: false,
                    watch: true,
                },
                seed: 7,
                world_file: Some(PathBuf::from("w.voxunami")),
                without_private_file: false,
                material_seed: None,
                record: Some(PathBuf::from("r.voxreplay")),
                host: Some("0.0.0.0:4000".to_owned()),
                join: None,
                identity: Some(PathBuf::from("me.key")),
                nickname: Some("Alex".to_owned()),
                packs: Some(PathBuf::from("my_packs")),
                autosave_seconds: Some(30.0),
                camera: [1.5, 2.0, -3.0],
                yaw_degrees: 90.0,
                pitch_degrees: -45.0,
                benchmark: true,
            }
        );
    }

    #[test]
    fn pixelated_shadows_are_off_unless_the_player_says_on_and_nothing_else_is_a_state() {
        assert!(!play("").view.pixelated_shadows);
        assert!(play("--pixel-shadows on").view.pixelated_shadows);
        assert!(!play("--pixel-shadows off").view.pixelated_shadows);
        for bad in ["maybe", "1", "ON", ""] {
            let error = parse_play::<ExampleGame>(arguments(&format!("--pixel-shadows {bad}")))
                .unwrap_err();
            assert!(error.contains("--pixel-shadows"), "{bad:?}: {error}");
        }
    }

    #[test]
    fn the_map_is_drawn_only_if_asked_for_and_any_of_the_options_that_place_it_asks() {
        assert_eq!(play("").view.map, None);
        assert_eq!(play("--map").view.map, Some(MapStart::default()));
        let placed = play("--map-distance 250.5 --map-azimuth -30 --map-elevation 60")
            .view
            .map
            .unwrap();
        assert_eq!(
            placed,
            MapStart {
                distance: Some(250.5),
                azimuth_degrees: -30.0,
                elevation_degrees: 60.0
            }
        );
        // One of them alone is the map, with the rest as the map starts.
        assert_eq!(
            play("--map-elevation 10").view.map,
            Some(MapStart {
                elevation_degrees: 10.0,
                ..MapStart::default()
            })
        );
        for bad in [
            "--map-distance 0",
            "--map-distance -5",
            "--map-distance x",
            "--map-distance inf",
        ] {
            assert!(parse_play::<ExampleGame>(arguments(bad)).is_err(), "{bad}");
        }
        // A recording can be watched from the map too.
        let Parsed::Run(options) = parse_replay(arguments("r.voxreplay --map")).unwrap() else {
            panic!("a recording to watch");
        };
        assert_eq!(options.view.map, Some(MapStart::default()));
    }

    #[test]
    fn map_pictures_are_released_unless_the_player_says_off_and_nothing_else_is_a_state() {
        assert!(play("").view.release_map_pictures);
        assert!(play("--map-release on").view.release_map_pictures);
        assert!(!play("--map-release off").view.release_map_pictures);
        for bad in ["maybe", "1", "ON", ""] {
            let error =
                parse_play::<ExampleGame>(arguments(&format!("--map-release {bad}"))).unwrap_err();
            assert!(error.contains("--map-release"), "{bad:?}: {error}");
        }
        // A recording can be watched either way.
        let Parsed::Run(options) =
            parse_replay(arguments("r.voxreplay --map-release off")).unwrap()
        else {
            panic!("a recording to watch");
        };
        assert!(!options.view.release_map_pictures);
    }

    #[test]
    fn shadows_are_on_unless_the_player_says_off_and_nothing_else_is_a_state() {
        assert!(play("").view.shadows);
        assert!(play("--shadows on").view.shadows);
        assert!(!play("--shadows off").view.shadows);
        for bad in ["maybe", "1", "ON", ""] {
            let error =
                parse_play::<ExampleGame>(arguments(&format!("--shadows {bad}"))).unwrap_err();
            assert!(error.contains("--shadows"), "{bad:?}: {error}");
        }
        assert!(
            parse_play::<ExampleGame>(arguments("--shadows"))
                .unwrap_err()
                .contains("--shadows")
        );
        // A recording can be watched without them too.
        let Parsed::Run(options) = parse_replay(arguments("r.voxreplay --shadows off")).unwrap()
        else {
            panic!("a replay");
        };
        assert!(!options.view.shadows);
    }

    #[test]
    fn the_time_of_day_is_noon_midnight_hours_or_hours_and_minutes_and_nothing_else() {
        assert_eq!(play("").view.time, None);
        assert_eq!(play("--time noon").view.time, Some(12 * 60));
        assert_eq!(play("--time midnight").view.time, Some(0));
        assert_eq!(play("--time 7").view.time, Some(7 * 60));
        assert_eq!(play("--time 07:05").view.time, Some(7 * 60 + 5));
        assert_eq!(play("--time 23:59").view.time, Some(23 * 60 + 59));
        for bad in ["24", "12:60", "lots", "-1", "12:", "auto"] {
            let error = parse_play::<ExampleGame>(arguments(&format!("--time {bad}"))).unwrap_err();
            assert!(error.contains("--time"), "{bad}: {error}");
        }
        assert!(
            parse_play::<ExampleGame>(arguments("--time"))
                .unwrap_err()
                .contains("needs a value")
        );
        // A recording can be watched at a time of day too.
        let Parsed::Run(options) = parse_replay(arguments("r.voxreplay --time 18:00")).unwrap()
        else {
            panic!("expected options")
        };
        assert_eq!(options.view.time, Some(18 * 60));
    }

    #[test]
    fn replay_needs_exactly_one_file_and_reads_its_options() {
        let Parsed::Run(options) = parse_replay(arguments(
            "session.voxreplay --tick 40 --screenshot a.png --size 320x200",
        ))
        .unwrap() else {
            panic!("expected options")
        };
        assert_eq!(options.file, PathBuf::from("session.voxreplay"));
        assert_eq!(options.tick, Some(40));
        assert_eq!(options.view.screenshot, Some(PathBuf::from("a.png")));
        assert_eq!((options.view.width, options.view.height), (320, 200));
        assert!(
            parse_replay(arguments("--tick 4"))
                .unwrap_err()
                .contains("which recording")
        );
        assert!(
            parse_replay(arguments("a b"))
                .unwrap_err()
                .contains("only one")
        );
    }

    #[test]
    fn help_wins() {
        assert_eq!(
            parse_play::<ExampleGame>(arguments("--help")).unwrap(),
            Parsed::ShowHelp
        );
        assert_eq!(
            parse_play::<ExampleGame>(arguments("--seed 3 -h")).unwrap(),
            Parsed::ShowHelp
        );
        assert_eq!(
            parse_replay(arguments("x --help")).unwrap(),
            Parsed::ShowHelp
        );
    }

    #[test]
    fn bad_input_is_reported_with_the_offending_flag() {
        let error = |text: &str| parse_play::<ExampleGame>(arguments(text)).unwrap_err();
        assert!(error("--bogus").contains("--bogus"));
        assert!(error("--seed").contains("--seed needs a value"));
        assert!(error("--seed abc").contains("--seed"));
        assert!(error("--adapter turbo").contains("turbo"));
        assert!(error("--size 100").contains("1280x720"));
        assert!(error("--size 0x100").contains("positive"));
        assert!(error("--camera 1,2").contains("--camera"));
        assert!(error("--view-radius 0").contains("between"));
        assert!(error("--view-radius 17").contains("between"));
        assert!(
            parse_replay(arguments("x --bogus"))
                .unwrap_err()
                .contains("--bogus")
        );
    }

    #[test]
    fn addresses_are_completed_the_way_people_type_them() {
        let local = |text: &str| complete_address(text, "127.0.0.1");
        assert_eq!(local("example.org"), "example.org:24816");
        assert_eq!(local("example.org:99"), "example.org:99");
        assert_eq!(local("192.168.1.5"), "192.168.1.5:24816");
        assert_eq!(local("192.168.1.5:7000"), "192.168.1.5:7000");
        assert_eq!(local("7000"), "127.0.0.1:7000");
        assert_eq!(complete_address("7000", "0.0.0.0"), "0.0.0.0:7000");
        assert_eq!(local("[::1]:7000"), "[::1]:7000");
        assert_eq!(local("::1"), "[::1]:24816");
        assert_eq!(local("localhost"), "localhost:24816");
    }

    #[test]
    fn joining_and_hosting_are_read_and_do_not_mix_with_what_only_a_host_does() {
        let joined = play("--join example.org");
        assert_eq!(joined.join.as_deref(), Some("example.org:24816"));
        assert_eq!(joined.host, None);
        let hosted = play("--host 0.0.0.0:5000 --world w --autosave 5");
        assert_eq!(hosted.host.as_deref(), Some("0.0.0.0:5000"));
        let error = |text: &str| parse_play::<ExampleGame>(arguments(text)).unwrap_err();
        for combined in [
            "--join a --host b",
            "--join a --world w",
            "--join a --autosave 1",
            "--join a --packs p",
        ] {
            assert!(error(combined).contains("--join"), "{combined}");
        }
        assert!(error("--autosave 5").contains("--world"));
        assert!(error("--world w --autosave 0").contains("positive"));
        assert!(error("--join").contains("needs a value"));
    }

    #[test]
    fn a_material_seed_is_read_by_a_game_and_a_server_and_refused_where_it_could_say_nothing() {
        assert_eq!(play("").material_seed, None);
        assert_eq!(
            play("--material-seed quartz").material_seed.as_deref(),
            Some("quartz")
        );
        let serve = |text: &str| parse_serve::<ExampleGame>(arguments(text));
        let Parsed::Run(options) = serve("--material-seed quartz").unwrap() else {
            panic!("expected options")
        };
        assert_eq!(options.material_seed.as_deref(), Some("quartz"));

        let error = |text: &str| parse_play::<ExampleGame>(arguments(text)).unwrap_err();
        assert!(error("--join a --material-seed q").contains("--material-seed"));
        let without = "--world w --without-private-file --material-seed q";
        assert!(error(without).contains("--material-seed"));
        assert!(serve(without).unwrap_err().contains("--material-seed"));
        assert!(error("--material-seed").contains("needs a value"));
    }

    #[test]
    fn running_a_world_without_its_private_file_is_asked_for_and_needs_the_world() {
        assert!(!play("--world w").without_private_file);
        assert!(play("--world w --without-private-file").without_private_file);
        let serve = |text: &str| parse_serve::<ExampleGame>(arguments(text));
        for (text, expected) in [
            ("--world w", false),
            ("--world w --without-private-file", true),
        ] {
            let Parsed::Run(options) = serve(text).unwrap() else {
                panic!("expected options")
            };
            assert_eq!(options.without_private_file, expected, "{text}");
        }
        let refusals = [
            parse_play::<ExampleGame>(arguments("--without-private-file")).unwrap_err(),
            serve("--without-private-file").unwrap_err(),
        ];
        for refusal in refusals {
            assert!(refusal.contains("--world"), "{refusal}");
        }
    }

    #[test]
    fn preparing_the_ships_of_a_world_needs_the_world_and_reads_the_packs() {
        let parse = |text: &str| parse_prepare(arguments(text));
        assert!(parse("").unwrap_err().contains("--world"));
        assert_eq!(parse("--help").unwrap(), Parsed::ShowHelp);
        assert!(parse("--bogus").unwrap_err().contains("--bogus"));
        assert!(parse("--world").unwrap_err().contains("needs a value"));
        let Parsed::Run(options) = parse("--world w.voxunami").unwrap() else {
            panic!("expected options")
        };
        assert_eq!(
            options,
            crate::prepare::PrepareOptions {
                world_file: PathBuf::from("w.voxunami"),
                packs: None,
            }
        );
        let Parsed::Run(options) = parse("--packs mods --world w.voxunami").unwrap() else {
            panic!("expected options")
        };
        assert_eq!(options.packs, Some(PathBuf::from("mods")));
        assert!(prepare_usage::<ExampleGame>().contains("voxunami prepare-ships example"));
    }

    #[test]
    fn a_dedicated_server_reads_its_options() {
        let parse = |text: &str| parse_serve::<ExampleGame>(arguments(text));
        let Parsed::Run(defaults) = parse("").unwrap() else {
            panic!("expected options")
        };
        assert_eq!(defaults.listen, "0.0.0.0:24816");
        assert_eq!(defaults.seed, 2024);
        assert_eq!(defaults.autosave_seconds, 60.0);
        let Parsed::Run(options) = parse(
            "--listen 9000 --seed 5 --world w.voxunami --packs mods --autosave 10 --view-radius 6",
        )
        .unwrap() else {
            panic!("expected options")
        };
        assert_eq!(
            options,
            ServeOptions {
                listen: "0.0.0.0:9000".to_owned(),
                seed: 5,
                world_file: Some(PathBuf::from("w.voxunami")),
                without_private_file: false,
                material_seed: None,
                packs: Some(PathBuf::from("mods")),
                watch: false,
                autosave_seconds: 10.0,
                view_radius: 6,
                ships: server::ShipSettings::default(),
                roots_file: None,
                ops_file: None,
                rules_file: None,
                root_keys: Vec::new(),
            }
        );
        let Parsed::Run(watching) = parse("--packs mods --watch").unwrap() else {
            panic!("expected options")
        };
        assert!(watching.watch);
        assert!(!defaults.watch, "off unless asked for");
        assert_eq!(parse("--help").unwrap(), Parsed::ShowHelp);
        assert!(parse("--bogus").unwrap_err().contains("--bogus"));
        assert!(parse("--autosave -1").unwrap_err().contains("positive"));
        assert!(parse("--view-radius 99").unwrap_err().contains("between"));
        assert!(serve_usage::<ExampleGame>().contains("voxunami serve example"));
    }

    #[test]
    fn a_dedicated_server_is_told_who_is_root_and_refuses_a_key_that_is_none() {
        let parse =
            |text: &str| parse_serve::<ExampleGame>(text.split_whitespace().map(str::to_owned));
        let first = protocol::PlayerKey::new([7; 32]);
        let second = protocol::PlayerKey::new([9; 32]);
        let Parsed::Run(options) = parse(&format!(
            "--roots who.txt --root {first} --root {second} --ops them.txt --rules what.txt"
        ))
        .unwrap() else {
            panic!("expected options")
        };
        assert_eq!(options.roots_file, Some(PathBuf::from("who.txt")));
        assert_eq!(options.ops_file, Some(PathBuf::from("them.txt")));
        assert_eq!(options.rules_file, Some(PathBuf::from("what.txt")));
        assert_eq!(options.root_keys, [first, second]);
        assert!(
            parse("--root me")
                .unwrap_err()
                .contains("not a player's key")
        );
        assert!(parse("--root").unwrap_err().contains("needs a value"));
        let usage = serve_usage::<ExampleGame>();
        for text in ["--roots", "--root KEY", "--ops", "--rules", "become_root"] {
            assert!(usage.contains(text), "{text}");
        }
    }

    #[test]
    fn a_dedicated_server_is_told_how_to_keep_ships_and_refuses_distances_that_do_not_fit() {
        let parse =
            |text: &str| parse_serve::<ExampleGame>(text.split_whitespace().map(str::to_owned));
        let ships = |text: &str| match parse(text).unwrap() {
            Parsed::Run(options) => options.ships,
            Parsed::ShowHelp => panic!("expected options"),
        };
        assert_eq!(ships(""), server::ShipSettings::default());
        let set = ships(
            "--ship-simulation-distance 100 --ship-unload-distance 400 --ship-logout-policy always-vanish",
        );
        assert_eq!(set.simulation_distance, 100.0);
        assert_eq!(set.unload_distance, 400.0);
        assert_eq!(set.logout_policy, server::LogoutPolicy::AlwaysVanish);
        // One of the two, with the other what it was: each must still fit the other.
        assert_eq!(
            ships("--ship-simulation-distance 500").simulation_distance,
            500.0
        );
        let error = parse("--ship-simulation-distance 2000").unwrap_err();
        assert!(error.contains("2000") && error.contains("1024"), "{error}");
        assert!(
            parse("--ship-unload-distance 10")
                .unwrap_err()
                .contains("--ship-unload-distance 10")
        );
        assert!(parse("--ship-simulation-distance -5").is_err());
        assert!(parse("--ship-simulation-distance far").is_err());
        assert!(
            parse("--ship-logout-policy sometimes")
                .unwrap_err()
                .contains("always-stay")
        );
        let usage = serve_usage::<ExampleGame>();
        for flag in [
            "--ship-simulation-distance",
            "--ship-unload-distance",
            "--ship-logout-policy",
        ] {
            assert!(usage.contains(flag), "{flag}");
        }
    }

    #[test]
    fn the_usage_text_names_the_game_and_its_defaults() {
        let usage = play_usage::<ExampleGame>();
        assert!(usage.contains("Example: a game for tests"));
        assert!(usage.contains("voxunami example [options]"));
        assert!(usage.contains("(default 2024)"));
        assert!(usage.contains("(default 16,110,16)"));
        assert!(usage.contains("Nothing else."));
        assert!(replay_usage().contains("voxunami replay FILE"));
    }
}
