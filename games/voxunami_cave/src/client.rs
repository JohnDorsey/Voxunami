//! The client halves of Cave's plugins: what the light looks like (the server says how it is cut into
//! cells), what the number keys and mouse buttons do to blocks, and the key that flies.

use std::sync::{Arc, Mutex, MutexGuard};

use base_blocks::{SHAPE_NAMES, shape_name};
use block_models::BlockDefinition;
use entities::{Inventory, ItemStack};
use game_shell::client_plugin::{
    ActionSpec, Appearance, ClientContext, ClientPlugin, ClientRegistrar, MouseButton,
};
use game_shell::session::ViewCommand;
use game_shell::{GameContent, KeyCode};
use grid_bodies::{JointRigid, joint_axle_kind, joint_ball_kind, joint_hinge_kind};
use namespaced_id::NamespacedId;
use player_presence::{PlayerClient, player_kind};
use renderer::EntityShape;
use ui::Data;
use voxel_grid::ChannelIndex;
use voxel_space::{GridId, VoxelCoordinate};
use world_view::{BulkLight, RayHit};

use crate::content::{CaveContent, dev_axle_joint_id, dev_ball_joint_id, dev_hinge_joint_id};
use crate::flight::FlightNumbers;
use crate::items::{GameMode, PLACEABLE, dropped_item_kind, state_for, state_name};
use crate::messages::{
    FlightNumbersAre, FlightReadoutIs, GameModeIs, LightSchemeChanged, SetBlock,
};
use crate::multiscale_light::{LEVEL_FORMAT, LightScheme, MAXIMUM_SCALES, full_brightness};
use crate::placement::face_between;
use crate::scaled_light::{MultiScaleView, ScaledLight};

fn locked<T>(state: &Mutex<T>) -> MutexGuard<'_, T> {
    state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn identifier(text: &str) -> NamespacedId {
    text.parse().expect("constant identifier is valid")
}

/// The request to put `block` (named by identifier), in `state`, at `at` of the grid `grid`.
pub fn set_block_request(grid: GridId, at: VoxelCoordinate, block: &str, state: u32) -> SetBlock {
    SetBlock {
        grid,
        at,
        block: block.parse().expect("block names are valid identifiers"),
        state,
        against: None,
    }
}

/// The request to put `block` in `state` where the player's crosshair says: in the voxel `hit.previous` next to the clicked voxel `hit.voxel`.
pub fn place_block_request(hit: &RayHit, block: &str, state: u32) -> SetBlock {
    SetBlock {
        against: face_between(hit.voxel, hit.previous),
        ..set_block_request(hit.grid, hit.previous, block, state)
    }
}

/// The client half of `voxunami_cave:light`: how the world's multiscale light is cut into cells, if it has
/// that light, and so how the view blends it.
#[derive(Clone, Debug)]
pub struct ClientLight {
    scale_channels: Vec<ChannelIndex>,
    scheme: Arc<Mutex<Option<LightScheme>>>,
}

impl ClientLight {
    pub fn new(content: &CaveContent) -> Self {
        Self {
            scale_channels: (0..MAXIMUM_SCALES)
                .map(|scale| content.scale_channel(scale))
                .collect(),
            scheme: Arc::default(),
        }
    }

    /// How the light is cut into cells, if the world has the multiscale light (the server says).
    pub fn scheme(&self) -> Option<LightScheme> {
        *locked(&self.scheme)
    }
}

impl ClientPlugin for ClientLight {
    fn id(&self) -> NamespacedId {
        identifier("voxunami_cave:light")
    }

    fn register(&self, registrar: &mut ClientRegistrar<'_>) {
        let scheme = Arc::clone(&self.scheme);
        registrar.on_message(move |LightSchemeChanged(latest)| *locked(&scheme) = latest);

        // The view compares its light hook by identity, so the hook is made once for a scheme and kept
        // until the scheme changes, which meshes the view again.
        let scheme = Arc::clone(&self.scheme);
        let scale_channels = self.scale_channels.clone();
        let mut kept: Option<(LightScheme, BulkLight)> = None;
        registrar.view(move |mut channels| {
            let Some(scheme) = *locked(&scheme) else {
                return channels;
            };
            let hook = match &kept {
                Some((kept_scheme, hook)) if *kept_scheme == scheme => hook.clone(),
                _ => {
                    let scales = (0..scheme.scales())
                        .map(|scale| {
                            let width = scheme.widths()[scale];
                            ScaledLight {
                                channel: scale_channels[scale],
                                cell_width: width,
                                full_brightness: full_brightness(width),
                                format: LEVEL_FORMAT,
                            }
                        })
                        .collect();
                    let hook = BulkLight(Arc::new(MultiScaleView {
                        light: channels.light,
                        scales,
                    }));
                    kept = Some((scheme, hook.clone()));
                    hook
                }
            };
            channels.bulk_light = Some(hook);
            channels
        });
    }
}

/// What the player has chosen to place.
#[derive(Debug, Default)]
struct Selection {
    block: usize,
    /// The state, which is the shape, that placed blocks get (see [`SHAPE_NAMES`]).
    shape: u32,
}

/// The client half of `voxunami_cave:block_editing`: which block and shape are selected, and what the
/// mouse buttons do with them. In survival it also shows how many of the selected block the player has.
#[derive(Clone, Debug, Default)]
pub struct ClientBlockEditing {
    selection: Arc<Mutex<Selection>>,
    /// The game mode the server last said the world is in.
    mode: Arc<Mutex<GameMode>>,
    /// Whether the inventory panel is showing (the `E` key toggles it).
    inventory_open: Arc<Mutex<bool>>,
    /// Whether the player is flying from a command seat, where `E` rolls the ship.
    flight: FlightReadout,
}

/// The lines of the readout of the flight the player is piloting from a command seat, as the server last said them: none when they are not seated.
#[derive(Clone, Debug, Default)]
pub struct FlightReadout {
    lines: Arc<Mutex<Vec<String>>>,
}

impl FlightReadout {
    /// Whether the player sits in a command seat (the server is sending the readout).
    pub fn is_seated(&self) -> bool {
        !locked(&self.lines).is_empty()
    }

    /// The line of the readout at this place, if there is one.
    fn line(&self, index: usize) -> Option<String> {
        locked(&self.lines).get(index).cloned()
    }
}

/// The most lines the readout is drawn in.
const READOUT_LINES: usize = 8;

/// The client half of `voxunami_cave:ships`: the readout of a flight from a command seat on the screen, and the key that sits in the seat you look at or gets up.
#[derive(Clone, Debug, Default)]
pub struct ClientFlight {
    readout: FlightReadout,
}

impl ClientFlight {
    pub fn new(readout: FlightReadout) -> Self {
        Self { readout }
    }
}

impl ClientPlugin for ClientFlight {
    fn id(&self) -> NamespacedId {
        identifier("voxunami_cave:ships")
    }

    fn register(&self, registrar: &mut ClientRegistrar<'_>) {
        let lines = Arc::clone(&self.readout.lines);
        registrar.on_message::<FlightReadoutIs>(move |FlightReadoutIs(latest)| {
            *locked(&lines) = latest;
        });
        for index in 0..READOUT_LINES {
            let readout = self.readout.clone();
            registrar.hud_line(move |_| readout.line(index));
        }
        let numbers = Arc::new(Mutex::new(None));
        let latest = Arc::clone(&numbers);
        registrar.on_message::<FlightNumbersAre>(move |FlightNumbersAre(said)| {
            *locked(&latest) = said;
        });
        let readout = self.readout.clone();
        registrar.value("voxunami_cave:flight", move |_| {
            let lines = locked(&readout.lines);
            let numbers = locked(&numbers);
            let said = |pick: fn(&FlightNumbers) -> &String| {
                numbers
                    .as_ref()
                    .map_or(Data::Nothing, |numbers| text(pick(numbers)))
            };
            record(vec![
                ("seated", Data::Truth(!lines.is_empty())),
                (
                    "lines",
                    Data::List(lines.iter().map(|line| text(line)).collect()),
                ),
                ("speed", said(|numbers| &numbers.speed)),
                ("distance", said(|numbers| &numbers.distance)),
                ("speed_away", said(|numbers| &numbers.speed_away)),
                (
                    "throttle",
                    Data::Float(
                        numbers
                            .as_ref()
                            .map_or(0.0, |numbers| f64::from(numbers.throttle_permille) / 1000.0),
                    ),
                ),
            ])
        });
        registrar.key(
            KeyCode::KeyU,
            ActionSpec::new(
                "voxunami_cave:sit",
                "sits in the command seat you look at (on a ship you are aboard), or gets up from it",
            ),
            |context| context.send_command("/ship sit"),
        );
    }
}

/// The inventory of this player, from the player entity the client has been told of, if it has.
fn own_inventory(context: &ClientContext<'_>) -> Option<Inventory> {
    let own = PlayerClient(context.own_client());
    context
        .entities()
        .iter()
        .filter(|entity| entity.kind == player_kind())
        .find(|entity| entity.component::<PlayerClient>() == Ok(Some(own)))
        .and_then(|entity| entity.component::<Inventory>().ok().flatten())
}

/// How many of an item the player has, if the client has been told of their inventory.
fn held(context: &ClientContext<'_>, item: &NamespacedId) -> Option<u64> {
    own_inventory(context).map(|inventory| inventory.count_of(item))
}

/// Plain data for a screen file: a text no longer than a screen shows.
fn text(text: &str) -> Data {
    Data::Text(text.chars().take(ui::MAXIMUM_TEXT_CHARACTERS).collect())
}

fn number(count: u64) -> Data {
    Data::Integer(i64::try_from(count).unwrap_or(i64::MAX))
}

fn record(fields: Vec<(&str, Data)>) -> Data {
    Data::Map(
        fields
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

/// A block's name as a text that can be translated: the key is the block's own identifier.
fn block_name(block: &NamespacedId) -> Data {
    record(vec![
        ("key", text(block.as_str())),
        ("fallback", text(&block.name().replace('_', " "))),
    ])
}

/// What the state that a placed block of this kind would have is called.
fn shape_shown(context: &ClientContext<'_>, block: &NamespacedId, shape: u32) -> String {
    match context.block_definition(block) {
        Some(definition) => state_name(definition, state_for(shape, definition.state_count())),
        None => shape_name(shape).to_owned(),
    }
}

impl ClientBlockEditing {
    /// The same, knowing when the player is flying from a command seat, where `E` rolls the ship and is not the inventory.
    pub fn with_flight(flight: FlightReadout) -> Self {
        Self {
            flight,
            ..Self::default()
        }
    }

    /// The place in the list of blocks a player can place (in the order of the blocks) of the selected block: the
    /// number key that chose it, less one.
    pub fn selected_block(&self) -> usize {
        locked(&self.selection).block
    }

    /// The state (shape) that placed blocks get.
    pub fn selected_shape(&self) -> u32 {
        locked(&self.selection).shape
    }
}

/// The number key that selects each placeable block, in order. The server says which blocks a player can place
/// (a data pack can add some), so a key that selects a block there is none for does nothing.
const SELECT_KEYS: [KeyCode; 9] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

/// The block a selection means among the blocks that can be placed: the one it counts to, or the first if the list is
/// shorter than it was (a selection never points past the end), or none if there is nothing to place.
fn selected<'a>(placeable: &'a [NamespacedId], selection: &Selection) -> Option<&'a NamespacedId> {
    placeable.get(selection.block).or_else(|| placeable.first())
}

/// Moves the selection `step` places along the blocks that can be placed, round the ends (nothing to place: nothing moves). A selection that points past the end, because the
/// list got shorter, counts from the last.
fn step_selection(selection: &Mutex<Selection>, context: &ClientContext<'_>, step: i64) {
    let count = context.blocks_with(&PLACEABLE).len() as i64;
    if count > 0 {
        let mut selection = locked(selection);
        let current = (selection.block as i64).min(count - 1);
        selection.block = (current + step).rem_euclid(count) as usize;
    }
}

/// Asks the server to break the block under the crosshair.
fn break_target(context: &mut ClientContext<'_>) {
    if let Some(hit) = context.target() {
        context.send_message(&set_block_request(
            hit.grid,
            hit.voxel,
            "base_blocks:air",
            0,
        ));
    }
}

/// Asks the server to place `block` in `state` against the face under the crosshair.
fn place_at_target(context: &mut ClientContext<'_>, block: &str, state: u32) {
    if let Some(hit) = context.target() {
        context.send_message(&place_block_request(&hit, block, state));
    }
}

impl ClientPlugin for ClientBlockEditing {
    fn id(&self) -> NamespacedId {
        identifier("voxunami_cave:block_editing")
    }

    fn register(&self, registrar: &mut ClientRegistrar<'_>) {
        for (index, key) in SELECT_KEYS.into_iter().enumerate() {
            let selection = Arc::clone(&self.selection);
            registrar.key(
                key,
                ActionSpec::new(
                    &format!("voxunami_cave:select_block_{}", index + 1),
                    "selects a block to place: its number is its place in the list of blocks you can place",
                ),
                move |_| locked(&selection).block = index,
            );
        }

        // Past the ninth block (the number keys stop there) the square brackets choose: the one before, the one after, round the list.
        for (key, step, name, description) in [
            (
                KeyCode::BracketLeft,
                -1_i64,
                "voxunami_cave:select_previous_block",
                "selects the block before the selected one in the list of blocks you can place, the last after the first",
            ),
            (
                KeyCode::BracketRight,
                1,
                "voxunami_cave:select_next_block",
                "selects the block after the selected one in the list of blocks you can place, the first after the last",
            ),
        ] {
            let selection = Arc::clone(&self.selection);
            registrar.key(key, ActionSpec::new(name, description), move |context| {
                step_selection(&selection, context, step);
            });
        }

        // So does the wheel, a notch at a time: turned up (away from the player) it goes back along the list as the left bracket does, and turned down it goes on as the right one does.
        for (button, step, name, description) in [
            (
                MouseButton::WheelUp,
                -1_i64,
                "voxunami_cave:select_previous_block_with_wheel",
                "selects the block before the selected one in the list of blocks you can place, as the wheel turns up: one for each notch",
            ),
            (
                MouseButton::WheelDown,
                1,
                "voxunami_cave:select_next_block_with_wheel",
                "selects the block after the selected one in the list of blocks you can place, as the wheel turns down: one for each notch",
            ),
        ] {
            let selection = Arc::clone(&self.selection);
            registrar.mouse(button, ActionSpec::new(name, description), move |context| {
                step_selection(&selection, context, step);
            });
        }

        let selection = Arc::clone(&self.selection);
        // (`C`: `R` is the suit thrusters, as it is the RCS in Kerbal Space Program.)
        registrar.key(
            KeyCode::KeyC,
            ActionSpec::new(
                "voxunami_cave:cycle_shape",
                "cycles the states of the selected block: whole block, slabs and stairs, or the face of a docking port that docks",
            ),
            move |context| {
                let placeable = context.blocks_with(&PLACEABLE);
                let mut selection = locked(&selection);
                let states = selected(&placeable, &selection)
                    .and_then(|block| context.block_definition(block))
                    .map_or(SHAPE_NAMES.len(), BlockDefinition::state_count);
                selection.shape = state_for(selection.shape + 1, states);
            },
        );

        registrar.mouse(
            MouseButton::Primary,
            ActionSpec::new("voxunami_cave:break_block", "breaks the block you look at"),
            break_target,
        );
        let selection = Arc::clone(&self.selection);
        registrar.mouse(
            MouseButton::Secondary,
            ActionSpec::new(
                "voxunami_cave:place_block",
                "places the selected block against the face you look at",
            ),
            move |context| {
                let placeable = context.blocks_with(&PLACEABLE);
                let (block, shape) = {
                    let selection = locked(&selection);
                    (selected(&placeable, &selection).cloned(), selection.shape)
                };
                if let Some(block) = block {
                    let states = context
                        .block_definition(&block)
                        .map_or(SHAPE_NAMES.len(), BlockDefinition::state_count);
                    place_at_target(context, block.as_str(), state_for(shape, states));
                }
            },
        );

        let mode = Arc::clone(&self.mode);
        registrar.on_message::<GameModeIs>(move |GameModeIs(now)| *locked(&mode) = now);

        // What the hotbar and the inventory ask for (`data/screens/hotbar.json`): the blocks that can be placed, with the
        // chosen one and in survival how many of each the player has, and what the player carries.
        let (selection, mode) = (Arc::clone(&self.selection), Arc::clone(&self.mode));
        registrar.value("voxunami_cave:placeable", move |context| {
            let placeable = context.blocks_with(&PLACEABLE);
            let selection = locked(&selection);
            let chosen = selected(&placeable, &selection);
            let survival = *locked(&mode) == GameMode::Survival;
            Data::List(
                placeable
                    .iter()
                    .map(|block| {
                        let count = if survival {
                            number(held(context, block).unwrap_or(0))
                        } else {
                            Data::Nothing
                        };
                        record(vec![
                            ("block", text(block.as_str())),
                            ("name", block_name(block)),
                            ("count", count),
                            ("selected", Data::Truth(Some(block) == chosen)),
                        ])
                    })
                    .collect(),
            )
        });
        registrar.value("voxunami_cave:carried", |context| {
            let inventory = own_inventory(context);
            Data::List(
                inventory
                    .iter()
                    .flat_map(|inventory| inventory.slots().iter().flatten())
                    .map(|stack| {
                        record(vec![
                            ("block", text(stack.item.as_str())),
                            ("name", block_name(&stack.item)),
                            ("count", number(u64::from(stack.count))),
                        ])
                    })
                    .collect(),
            )
        });
        let selection = Arc::clone(&self.selection);
        registrar.value("voxunami_cave:selected", move |context| {
            let placeable = context.blocks_with(&PLACEABLE);
            let selection = locked(&selection);
            let Some(block) = selected(&placeable, &selection) else {
                return Data::Nothing;
            };
            let shape = shape_shown(context, block, selection.shape);
            record(vec![
                ("block", text(block.as_str())),
                ("name", block_name(block)),
                ("shape", text(&shape)),
            ])
        });
        let mode = Arc::clone(&self.mode);
        registrar.value("voxunami_cave:survival", move |_| {
            Data::Truth(*locked(&mode) == GameMode::Survival)
        });
        let open = Arc::clone(&self.inventory_open);
        registrar.value("voxunami_cave:inventory_open", move |_| {
            Data::Truth(*locked(&open))
        });

        // The inventory, on `E` (`data/screens/inventory.json` says what it looks like).
        let open = Arc::clone(&self.inventory_open);
        let flight = self.flight.clone();
        registrar.key(
            KeyCode::KeyE,
            ActionSpec::new(
                "voxunami_cave:toggle_inventory",
                "shows or hides what you are carrying",
            ),
            move |_| {
                // (Seated in a command seat, E rolls the ship.)
                if flight.is_seated() {
                    return;
                }
                let mut open = locked(&open);
                *open = !*open;
            },
        );
        let (selection, mode) = (Arc::clone(&self.selection), Arc::clone(&self.mode));
        registrar.hud_line(move |context| {
            let placeable = context.blocks_with(&PLACEABLE);
            let selection = locked(&selection);
            let block = selected(&placeable, &selection)?;
            let name = block.name();
            let shape = shape_shown(context, block, selection.shape);
            Some(match *locked(&mode) {
                GameMode::Creative => format!("placing {name} ({shape})"),
                GameMode::Survival => {
                    let have = held(context, block).unwrap_or(0);
                    format!("placing {name} ({shape}), {have} in hand")
                }
            })
        });
    }
}

/// The client half of `voxunami_cave:items`: what an item lying on the ground looks like, which is a small box
/// of the colour of the block it puts down.
#[derive(Clone, Debug)]
pub struct ClientItems {
    /// The number of each block, in this game's registry (which has a place for every block the server has). An item is
    /// drawn as the block of its name, and one that is not the name of a block is not drawn.
    block_numbers: std::collections::HashMap<NamespacedId, u32>,
}

impl ClientItems {
    pub fn new(content: &CaveContent) -> Self {
        let registries = content.registries();
        let blocks = registries[0].1;
        let block_numbers = (0..blocks.entry_count() as u32)
            .filter_map(|raw| Some((blocks.identifier_of_raw(raw)?.clone(), raw)))
            .collect();
        Self { block_numbers }
    }
}

impl ClientPlugin for ClientItems {
    fn id(&self) -> NamespacedId {
        identifier("voxunami_cave:items")
    }

    fn register(&self, registrar: &mut ClientRegistrar<'_>) {
        let numbers = self.block_numbers.clone();
        registrar.entity_appearance(dropped_item_kind(), move |entity| {
            let stack = entity.component::<ItemStack>().ok().flatten()?;
            Some(Appearance {
                // Half a voxel each way, standing on the floor of the voxel it is in.
                size: [4, 4, 4],
                material: *numbers.get(&stack.item)?,
                centre_offset: [0.0, -0.25, 0.0],
                shape: EntityShape::Box,
            })
        });
    }
}

/// The client half of the ball of a joint, and of the plugin that moves ships, which makes it (`engine:grid_bodies`; the ball is `engine:joint_ball`, an entity of the server's: `engine/grid_bodies/src/plugin/balls.rs`): a ball of half a voxel across, of the colour of the
/// dev ball joint's block, drawn where the entity is (the middle of the face where two joint ends meet, which the ship the entity is aboard carries with it). A hinge has a cylinder
/// (`engine:joint_hinge`, of the colour of the dev hinge joint's block): half a voxel across and long, turned as its ship is and as the entity is, so that its length runs along the hinge's line. An axle
/// has the same cylinder (`engine:joint_axle`, of the colour of the dev axle joint's block) along the length of its bars.
#[derive(Clone, Copy, Debug)]
pub struct ClientJointBalls {
    /// The number of the ball joint's block in this game's registry (the palette value its ball is drawn in).
    material: u32,
    /// The number of the hinge joint's block (the palette value its cylinder is drawn in).
    hinge_material: u32,
    /// The number of the axle joint's block (the palette value its cylinder is drawn in).
    axle_material: u32,
    /// The number of the block the ball or the cylinder of a rigid joint looks like (a lamp's warm light colour, which no other part of a joint has).
    rigid_material: u32,
}

impl ClientJointBalls {
    pub fn new(content: &CaveContent) -> Self {
        let blocks = content.registries()[0].1;
        let material = blocks
            .raw_id_of(&dev_ball_joint_id())
            .expect("Cave has the dev ball joint");
        let hinge_material = blocks
            .raw_id_of(&dev_hinge_joint_id())
            .expect("Cave has the dev hinge joint");
        let axle_material = blocks
            .raw_id_of(&dev_axle_joint_id())
            .expect("Cave has the dev axle joint");
        Self {
            material,
            hinge_material,
            axle_material,
            rigid_material: content.blocks.lamp,
        }
    }
}

impl ClientPlugin for ClientJointBalls {
    fn id(&self) -> NamespacedId {
        identifier("engine:grid_bodies")
    }

    fn register(&self, registrar: &mut ClientRegistrar<'_>) {
        let Self {
            material,
            hinge_material,
            axle_material,
            rigid_material,
        } = *self;
        for (kind, made_of, shape) in [
            (joint_ball_kind(), material, EntityShape::Ball),
            (joint_hinge_kind(), hinge_material, EntityShape::Cylinder),
            (joint_axle_kind(), axle_material, EntityShape::Cylinder),
        ] {
            registrar.entity_appearance(kind, move |entity| {
                // (A ball or a cylinder whose mark cannot be read is drawn as one that turns.)
                let rigid = matches!(entity.component::<JointRigid>(), Ok(Some(JointRigid(true))));
                Some(Appearance {
                    size: [4, 4, 4],
                    material: if rigid { rigid_material } else { made_of },
                    centre_offset: [0.0; 3],
                    shape,
                })
            });
        }
    }
}

/// The client half of `voxunami_cave:movement`: the keys that fly and that switch the suit thrusters (`R`, the key that switches RCS in Kerbal Space Program), and the keys of the
/// picture's camera, which is where the player is looking from and so a kind of movement: `M` draws the map (a camera that goes round the player, or a ship or a planet that
/// `Tab` locks it on) and draws the player's eyes again; `V` lets the camera go to fly where the mouse points it while the player stands, and takes it back. A map takes no
/// key (the mouse turns it and the wheel zooms it, so that a pilot flies with the map up); a detached camera takes the movement keys and the mouse (the window's work,
/// `docs/specs/viewpoints-spec.md`, phase 5 and 9s).
#[derive(Clone, Copy, Debug, Default)]
pub struct ClientMovement;

impl ClientPlugin for ClientMovement {
    fn id(&self) -> NamespacedId {
        identifier("voxunami_cave:movement")
    }

    fn register(&self, registrar: &mut ClientRegistrar<'_>) {
        registrar.key(
            KeyCode::KeyF,
            ActionSpec::new("voxunami_cave:toggle_flying", "flies or walks"),
            |context| context.send_command("/fly"),
        );
        registrar.key(
            KeyCode::KeyR,
            ActionSpec::new(
                "voxunami_cave:toggle_thrusters",
                "switches the suit thrusters, which push you in the air along the movement keys (space and shift for up and down) with nothing to brake you",
            ),
            |context| context.send_command("/thrusters"),
        );
        registrar.key(
            KeyCode::KeyM,
            ActionSpec::new(
                "voxunami_cave:toggle_map",
                "draws the map, a camera that goes round you (or the ship or planet Tab locks it on), or your own eyes again; the mouse turns it and the wheel zooms it, and your keys still move you or your ship",
            ),
            |context| context.view(ViewCommand::ToggleMap),
        );
        registrar.key(
            KeyCode::KeyV,
            ActionSpec::new(
                "voxunami_cave:toggle_detached_camera",
                "lets the camera go to fly where you point it while you stand, or takes it back",
            ),
            |context| context.view(ViewCommand::ToggleDetached),
        );
        registrar.key(
            KeyCode::Tab,
            ActionSpec::new(
                "voxunami_cave:next_map_focus",
                "locks the map on the next thing it can go round: you, then the ships and planets there are",
            ),
            |context| context.view(ViewCommand::CycleFocus(1)),
        );
    }
}
