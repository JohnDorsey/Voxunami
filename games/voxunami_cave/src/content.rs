//! What the game is made of: its plugins' content, and how worlds are made and loaded from it.

use std::sync::{Arc, OnceLock};

use base_blocks::{
    BaseBlockIds, BaseBlocks, block_channel_identifier, block_registry_kind,
    light_channel_identifier, orientation_channel_identifier, state_channel_identifier,
};
use block_models::{BlockDefinition, Shape, ShapeBox};
use content_registry::{IdentifierRegistry, Registry};
use game_shell::{
    BodySupport, ContentPackage, GameContent, GameDefinition, MaterialTraits, PackErrors,
    PackageData, PackageSpec, RawPack, ServerOnly,
};
use namespaced_id::NamespacedId;
use secret_derivation::MaterialDraws;
use terrain::GeneratorId;
use voxel_grid::{ChannelDefinition, ChannelIndex};
use voxel_space::FaceDirection;
use world_storage::{GeneratorRecipe, LoadContext, MaterialGenerator, RecipeError, WorldData};
use world_view::ViewChannels;

use crate::generators::{
    self, empty_generator_identifier, great_rivers_generator_identifier,
    rolling_hills_generator_identifier,
};
use crate::items::{CREATIVE_ONLY, CREATIVE_ONLY_BY_DEFAULT, PLACEABLE, PLACEABLE_BY_DEFAULT};
use crate::multiscale_light;

/// How bright, from 0 to 255, a face is that no light reaches. There is no sky light yet (it was
/// stood in for by 160, a lit day), so the world is as dark as its lamps leave it, until sky light
/// is calculated. A player can change how it is drawn with the window's `.ambient` command.
pub const AMBIENT_LIGHT: u8 = 0;

/// Terrain generators are assigned to cubes of 8 bricks (256 voxels) per side.
pub const ASSIGNMENT_CUBE_LEVEL: u8 = 3;

/// The level players start in, and the only one a new world has.
pub fn overworld_id() -> NamespacedId {
    "voxunami_cave:overworld"
        .parse()
        .expect("constant identifier is valid")
}

/// The level of space with a planet in it (Phase 39), where players start in a new world. It has no pull of its own: what is there falls toward the planet.
pub fn mini_cosmos_id() -> NamespacedId {
    "voxunami_cave:mini_cosmos"
        .parse()
        .expect("constant identifier is valid")
}

/// The level of the real solar system (`docs/specs/cosmos-spec.md`): the Sun and the planets at their real sizes, masses, distances and turns, and the Moon, for testing rockets, orbits and
/// the map. Nothing is in it but them. A new world has it third, after [`mini_cosmos_id`] (where players start, and whose small planet is the owner's to try things on) and the overworld.
pub fn cosmos_id() -> NamespacedId {
    "voxunami_cave:cosmos"
        .parse()
        .expect("constant identifier is valid")
}

pub fn game_id() -> NamespacedId {
    "voxunami_cave:game"
        .parse()
        .expect("constant identifier is valid")
}

/// The plugins this game uses, declared as a package. Both the server and every client have one.
#[derive(Debug)]
pub struct CaveContent {
    /// The ids of the base blocks (the registry itself is in the package).
    pub blocks: BaseBlockIds,
    package: ContentPackage,
}

/// The identifier of the dev docking port.
pub fn dev_docking_port_id() -> NamespacedId {
    "voxunami_cave:dev_docking_port"
        .parse()
        .expect("constant identifier is valid")
}

/// Cave's own pack, as the canonical archive `build.rs` makes of the `data` folder (`pack.json`, `blocks/*.json`, `bodies/*.json`, `screens/*.json`, `styles/*.json`;
/// `docs/specs/pack-archive-spec.md`, step 3).
const PACK_ARCHIVE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/voxunami_cave.pack.zip"));

/// The id of Cave's pack, which is its namespace.
const PACK_ID: &str = "voxunami_cave";

/// The bytes of Cave's pack, the canonical archive of its files: the same on every machine, so its root hash (`pack_archive::FileIndex`) names Cave's content.
pub fn pack_archive_bytes() -> &'static [u8] {
    PACK_ARCHIVE
}

/// What Cave's client offers to screen files (`client.rs`), with a sample of each: a test holds the two to each other.
pub fn live_values() -> Vec<data_packs::LiveValue> {
    use ui::Data;
    let text = |text: &str| Data::Text(text.to_owned());
    let record = |fields: Vec<(&str, Data)>| {
        Data::Map(
            fields
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
        )
    };
    let block = |more: Vec<(&'static str, Data)>| {
        let mut fields = vec![
            ("block", text("base_blocks:stone")),
            (
                "name",
                record(vec![
                    ("key", text("base_blocks:stone")),
                    ("fallback", text("stone")),
                ]),
            ),
        ];
        fields.extend(more);
        record(fields)
    };
    let value = |name, summary, sample| data_packs::LiveValue {
        name,
        summary,
        sample,
    };
    vec![
        value(
            "voxunami_cave:placeable",
            "the blocks that can be placed: block, name, count (none in creative), selected",
            Data::List(vec![block(vec![
                ("count", Data::Integer(12)),
                ("selected", Data::Truth(true)),
            ])]),
        ),
        value(
            "voxunami_cave:carried",
            "what the player carries: block, name, count",
            Data::List(vec![block(vec![("count", Data::Integer(3))])]),
        ),
        value(
            "voxunami_cave:selected",
            "the block chosen to place: block, name, shape",
            block(vec![("shape", text("whole"))]),
        ),
        value(
            "voxunami_cave:survival",
            "whether the world is in survival",
            Data::Truth(true),
        ),
        value(
            "voxunami_cave:inventory_open",
            "whether the player has the inventory open (E)",
            Data::Truth(true),
        ),
        value(
            "voxunami_cave:flight",
            "a pilot's flight: seated, lines (the readout), and as texts speed (m/s), distance (m from the planet's middle), speed_away (m/s); throttle from 0 to 1",
            record(vec![
                ("seated", Data::Truth(true)),
                ("lines", Data::List(vec![text("throttle 50 %, 1 engine")])),
                ("speed", text("1,234")),
                ("distance", text("56,000")),
                ("speed_away", text("1.5")),
                ("throttle", Data::Float(0.5)),
            ]),
        ),
    ]
}

/// The body of Cave's own data with this file name: its identifier and the text of the file.
fn body_of_the_pack(name: &str) -> (NamespacedId, &'static str) {
    (
        format!("voxunami_cave:{name}")
            .parse()
            .expect("a file's name of Cave's pack makes an identifier"),
        pack()
            .bodies
            .iter()
            .find(|file| file.name == name)
            .unwrap_or_else(|| panic!("the pack of Cave has the body {name}"))
            .text
            .as_str(),
    )
}

/// Cave's pack, read once from [`PACK_ARCHIVE`].
fn pack() -> &'static RawPack {
    static PACK: OnceLock<RawPack> = OnceLock::new();
    PACK.get_or_init(|| data_packs::read_builtin(PACK_ID, PACK_ARCHIVE))
}

/// A block of Cave that is a data file (in `data/blocks/`), read against the properties of the base blocks and of Cave. `name` is the block's, after `voxunami_cave:`,
/// and the name of its file in the pack.
fn block_from_data(name: &str) -> (NamespacedId, BlockDefinition) {
    let file = pack()
        .blocks
        .iter()
        .find(|file| file.name == name)
        .unwrap_or_else(|| panic!("the pack of Cave has no file for the block {name}"));
    let mut properties = base_blocks::property_schema();
    for declaration in [PLACEABLE.declaration(), CREATIVE_ONLY.declaration()] {
        properties
            .declare(declaration)
            .expect("the properties of Cave are distinct from those of the base blocks");
    }
    let path = format!("games/voxunami_cave/data/blocks/{name}.json");
    data_packs::read_block(&path, PACK_ID, name, &file.text, &properties)
        .unwrap_or_else(|errors| panic!("the file of {name} is wrong: {errors}"))
}

/// The dev docking port (a block for building and testing ships, creative only): a cube with one yellow face, the one that docks with
/// the yellow face of another. It has one state, made with the yellow face to the east, which is also its front, and its top up: it is placed with its top away from the face that was clicked, as a log is, and
/// its front turned to the player's side as far as that allows (see `placement.rs`); the orientation of the voxel says which way the yellow is. It is data: `data/blocks/dev_docking_port.json`, and its
/// colour is the average of its pictures, which are in the pictures of `base_blocks`.
pub fn dev_docking_port() -> BlockDefinition {
    let (identifier, definition) = block_from_data("dev_docking_port");
    assert_eq!(identifier, dev_docking_port_id());
    let mut port = [(identifier, definition)];
    data_packs::settle_game_pictures(&mut port, &base_blocks::textures()).unwrap_or_else(
        |errors| panic!("the pictures of the dev docking port are wrong: {errors}"),
    );
    let [(_, definition)] = port;
    definition
}

/// The identifier of the dev ball joint.
pub fn dev_ball_joint_id() -> NamespacedId {
    "voxunami_cave:dev_ball_joint"
        .parse()
        .expect("constant identifier is valid")
}

/// The dev ball joint (a block for building and testing ships with parts that move against each other, creative only): a gunmetal gray bar of 0.75 by 0.5 by 0.5 metres whose end is a
/// blue face, the end of the joint (`engine:joint_face`); two of them whose blue ends look at each other across a cell boundary, half a metre apart, hold a ball between them that
/// the two cars turn on (`docs/decisions/joints-and-cars.md`). It has one state, made with the blue end up, its flat end flush with the bottom of the cell and the blue end a quarter of a metre
/// short of the top, centred across. It is placed like a log, with the blue end away from the face that was clicked (the bar is the same all round, so it has no front). It is data:
/// `data/blocks/dev_ball_joint.json`, in flat colours: it has no pictures yet.
pub fn dev_ball_joint() -> BlockDefinition {
    let (identifier, definition) = block_from_data("dev_ball_joint");
    assert_eq!(identifier, dev_ball_joint_id());
    definition
}

/// The identifier of the dev hinge joint.
pub fn dev_hinge_joint_id() -> NamespacedId {
    "voxunami_cave:dev_hinge_joint"
        .parse()
        .expect("constant identifier is valid")
}

/// The dev hinge joint (creative only): the dev ball joint's bar, with a hinge where that has a ball. It is a bronze gray bar of 0.75 by 0.5 by 0.5 metres whose end is a green face, the end of
/// the joint (`engine:joint_face`), and whose east and west faces, the ends of the line it turns about (`engine:hinge_face`), are orange; two of them whose green ends look at each other across a cell
/// boundary with their orange faces on one line, half a metre apart, hold a cylinder between them that the two cars bend about, and about nothing else
/// (`docs/decisions/joints-and-cars.md`, "The dev hinge joint"). It has one state, made with the green end up and the line along east and west. It is placed like the docking port, with the green
/// end away from the face that was clicked and an orange face (its front) to the player's side across it. It is data: `data/blocks/dev_hinge_joint.json`, in flat colours, with no pictures yet.
pub fn dev_hinge_joint() -> BlockDefinition {
    let (identifier, definition) = block_from_data("dev_hinge_joint");
    assert_eq!(identifier, dev_hinge_joint_id());
    definition
}

/// The identifier of the dev axle joint.
pub fn dev_axle_joint_id() -> NamespacedId {
    "voxunami_cave:dev_axle_joint"
        .parse()
        .expect("constant identifier is valid")
}

/// The dev axle joint (creative only): the dev ball joint's bar, with an axle where that has a ball. It is a blue gray bar of 0.75 by 0.5 by 0.5 metres whose end is a purple face, the end of the
/// joint (`engine:joint_face`) and one end of the line it turns about (`engine:joint_line_face`), which runs along the bar. Two of them whose purple ends look at each other across a cell
/// boundary, half a metre apart, hold a cylinder from the tip of one to the tip of the other that the two cars spin about, with no limit, and about nothing else
/// (`docs/decisions/joints-and-cars.md`, "The dev axle joint"). It has one state, made with the purple end up, and is placed like a log, with that end away from the face that was clicked.
/// It is data: `data/blocks/dev_axle_joint.json`, in flat colours, with no pictures yet.
pub fn dev_axle_joint() -> BlockDefinition {
    let (identifier, definition) = block_from_data("dev_axle_joint");
    assert_eq!(identifier, dev_axle_joint_id());
    definition
}

/// The names, after `voxunami_cave:`, of the dev blocks that give way when something presses on them, in the order they are registered in: a sponge (soft, and it does not
/// wobble), rubber (as soft, and it wobbles a little) and a waterbed (softer, and it wobbles and rocks for seconds). Creative only. Each is data: `data/blocks/<name>.json`, in a
/// flat colour. What they do is `docs/specs/squishy-blocks-spec.md`.
pub const SQUISHY_DEV_BLOCKS: [&str; 3] = ["dev_sponge", "dev_rubber", "dev_waterbed"];

/// The identifiers of the [`SQUISHY_DEV_BLOCKS`], in their order.
pub fn squishy_dev_block_ids() -> [NamespacedId; 3] {
    SQUISHY_DEV_BLOCKS.map(|name| {
        format!("voxunami_cave:{name}")
            .parse()
            .expect("constant identifier is valid")
    })
}

/// The identifier of the dev command seat.
pub fn dev_command_seat_id() -> NamespacedId {
    "voxunami_cave:dev_command_seat"
        .parse()
        .expect("constant identifier is valid")
}

/// The identifier of the dev rocket engine.
pub fn dev_rocket_engine_id() -> NamespacedId {
    "voxunami_cave:dev_rocket_engine"
        .parse()
        .expect("constant identifier is valid")
}

/// The colour of the dev blocks of flight, gunmetal gray (that of the dev docking port).
const GUNMETAL: [f32; 3] = [0.17, 0.21, 0.22];

/// The brown of the surfaces a sitter sits against, and the red of the exhaust face (the bytes the faces were given in before a face had a colour of its own).
const SEAT_BROWN: [f32; 3] = [110.0 / 255.0, 70.0 / 255.0, 35.0 / 255.0];
const EXHAUST_RED: [f32; 3] = [200.0 / 255.0, 30.0 / 255.0, 30.0 / 255.0];
/// How much force a face of the dev blocks for ships takes (`engine:strength`), as of a metal. (The joints have none: a joint never breaks, the owner, 2026-11-09.)
const DEV_BLOCK_STRENGTH: i64 = 6_000;

/// The dev command seat (a block for building and testing ships, creative only): a stair in gunmetal gray whose bottom and back, the surfaces a sitter sits against, are brown.
/// It is made with its back to the east, so a sitter faces west; its back is its front face, so it is placed with its back to the player and whoever sits in it faces the way
/// the player looked. Its orientation says which way the sitter faces and which way is up for them.
pub fn dev_command_seat() -> BlockDefinition {
    BlockDefinition::cube(GUNMETAL)
        .with_shapes(vec![Shape::stair(FaceDirection::PositiveX)])
        .with_face_colors(&[
            (FaceDirection::PositiveX, SEAT_BROWN),
            (FaceDirection::NegativeY, SEAT_BROWN),
        ])
        .with_front_face(FaceDirection::PositiveX)
        .with_property_value(
            "engine:strength".parse().expect("a constant identifier"),
            DEV_BLOCK_STRENGTH,
        )
}

/// The dev rocket engine (a block for building and testing ships, creative only): a pyramid of three tiers in gunmetal gray, wide at the exhaust end, which is a red face. It
/// is made with the exhaust up, and is placed like a log, along the face it is put against with the exhaust end away from it, so it pushes the ship toward that surface.
pub fn dev_rocket_engine() -> BlockDefinition {
    // (In eighths of a voxel: the wide tier at the top, the narrowest at the bottom.)
    let tiers = Shape::from_boxes(&[
        ShapeBox {
            min: [0, 5, 0],
            max: [8, 8, 8],
        },
        ShapeBox {
            min: [1, 3, 1],
            max: [7, 5, 7],
        },
        ShapeBox {
            min: [2, 0, 2],
            max: [6, 3, 6],
        },
    ]);
    BlockDefinition::cube(GUNMETAL)
        .with_shapes(vec![tiers])
        .with_face_colors(&[(FaceDirection::PositiveY, EXHAUST_RED)])
        .with_axis_face(FaceDirection::PositiveY)
        .with_property_value(
            "engine:strength".parse().expect("a constant identifier"),
            DEV_BLOCK_STRENGTH,
        )
}

/// The blocks of a registry, with the flags that say a player can place a block, and that a block is for creative only, set on the ones Cave says
/// they are.
fn mark_placeable(blocks: Registry<BlockDefinition>) -> Registry<BlockDefinition> {
    let key = |property: &str| -> NamespacedId {
        property.parse().expect("a property key is an identifier")
    };
    let (placeable, creative_only) = (key(PLACEABLE.id()), key(CREATIVE_ONLY.id()));
    let mut marked = Registry::new();
    for (_, entry) in blocks.iter() {
        let identifier = entry.identifier().clone();
        match entry.content() {
            Some(definition) => {
                let mut definition = definition.clone();
                if PLACEABLE_BY_DEFAULT.contains(&identifier.as_str()) {
                    definition.set_property_value(placeable.clone(), None, 1);
                }
                if CREATIVE_ONLY_BY_DEFAULT.contains(&identifier.as_str()) {
                    definition.set_property_value(creative_only.clone(), None, 1);
                }
                marked
                    .register(identifier, definition)
                    .expect("the blocks of a registry are distinct");
            }
            None => {
                marked.register_missing(identifier);
            }
        }
    }
    marked
}

impl Default for CaveContent {
    fn default() -> Self {
        Self::new()
    }
}

impl CaveContent {
    /// The levels of a new world, with no bodies in them.
    fn new_world_of_levels(&self, seed: u64) -> WorldData {
        self.package.new_world_of(
            seed,
            &[
                (mini_cosmos_id(), great_rivers_generator_identifier()),
                (overworld_id(), rolling_hills_generator_identifier()),
                (cosmos_id(), empty_generator_identifier()),
            ],
        )
    }

    /// A new world as [`GameContent::new_world`] makes it, but with no bodies in the level of the solar system: the home planet, the bodies of the packs, and nothing after them. It is the
    /// world the tests of ships start in, in which the first ship a test makes is the next after those of the packs, as it was before there was a solar system (the world of the game has
    /// ten ships more, made last, so that nothing is moved: `PackageSpec::late_builtin_bodies`); the tests of the level itself use the world of the game.
    pub fn new_world_without_the_solar_system(&self, seed: u64) -> WorldData {
        let mut world = self.new_world_of_levels(seed);
        self.package
            .add_bodies_without_the_late_ones(&mut world)
            .unwrap_or_else(|why| panic!("the bodies of a new world cannot be made: {why}"));
        world
    }

    /// A new world with the overworld alone in it, which is the world Cave began with (rolling hills everywhere, nothing edited): the world the tests of the
    /// overworld start in. A new game starts in [`GameContent::new_world`].
    pub fn new_overworld_world(&self, seed: u64) -> WorldData {
        self.package.new_world(seed)
    }

    pub fn new() -> Self {
        let base = BaseBlocks::new();
        let ids = base.ids();
        // The base blocks have the ids they always had; Cave's own come after them.
        let mut blocks = base.into_registry();
        blocks
            .register(dev_docking_port_id(), dev_docking_port())
            .expect("the name of the dev docking port is not a base block's");
        blocks
            .register(dev_command_seat_id(), dev_command_seat())
            .expect("the name of the dev command seat is not another block's");
        blocks
            .register(dev_rocket_engine_id(), dev_rocket_engine())
            .expect("the name of the dev rocket engine is not another block's");
        blocks
            .register(dev_ball_joint_id(), dev_ball_joint())
            .expect("the name of the dev ball joint is not another block's");
        blocks
            .register(dev_hinge_joint_id(), dev_hinge_joint())
            .expect("the name of the dev hinge joint is not another block's");
        blocks
            .register(dev_axle_joint_id(), dev_axle_joint())
            .expect("the name of the dev axle joint is not another block's");
        for name in SQUISHY_DEV_BLOCKS {
            let (identifier, definition) = block_from_data(name);
            blocks
                .register(identifier, definition)
                .expect("the name of a squishy block is not another block's");
        }
        let spec = PackageSpec {
            textures: base_blocks::textures(),
            level: overworld_id(),
            block_registry_kind: block_registry_kind(),
            // The channels of every brick: the block of each voxel, its state (which shape it
            // has), and the block light in it.
            channels: vec![
                ids.block_channel(),
                ids.state_channel(),
                ids.light_channel(),
                // The levels of the light of each scale, kept at the first voxel of each cell (a
                // world has either these or the light channel lit, see `LightModel`).
                ChannelDefinition::number(multiscale_light::channel_identifier(0), 0),
                ChannelDefinition::number(multiscale_light::channel_identifier(1), 0),
                ChannelDefinition::number(multiscale_light::channel_identifier(2), 0),
                ChannelDefinition::number(multiscale_light::channel_identifier(3), 0),
                ChannelDefinition::number(multiscale_light::channel_identifier(4), 0),
                ChannelDefinition::number(multiscale_light::channel_identifier(5), 0),
                ChannelDefinition::number(multiscale_light::channel_identifier(6), 0),
                // (After all the others, so that the numbers of the channels of worlds saved before it do not move.)
                ids.orientation_channel(),
            ],
            block_channel: block_channel_identifier(),
            state_channel: Some(state_channel_identifier()),
            orientation_channel: Some(orientation_channel_identifier()),
            light_channel: Some(light_channel_identifier()),
            properties: {
                let mut properties = base_blocks::property_declarations();
                properties.push(PLACEABLE.declaration());
                properties.push(CREATIVE_ONLY.declaration());
                properties
            },
            generators: Arc::new(move |seed, layout| {
                let block_channel = layout
                    .channel_index(&block_channel_identifier())
                    .expect("the layout has the block channel");
                generators::terrain_generators(&ids, seed, block_channel)
            }),
            families: Arc::new(move |layout| {
                let block_channel = layout
                    .channel_index(&block_channel_identifier())
                    .expect("the layout has the block channel");
                generators::generator_families(&ids, block_channel)
            }),
            // The planet of a new world is a body of the game's own data (`data/bodies/planet.json`); packs may add more.
            body_support: BodySupport {
                families: generators::family_data(),
                levels: vec![mini_cosmos_id(), overworld_id(), cosmos_id()],
            },
            // The home planet first (it is the first ship of every world), the bodies of the packs after it, and the bodies of the solar system of the level `cosmos` last, so that the ships of a
            // pack's bodies are numbered as they were before there was a solar system (and what goes round what makes the order among them: `docs/specs/rails-and-recipes-spec.md`).
            builtin_bodies: vec![body_of_the_pack("planet")],
            late_builtin_bodies: pack()
                .bodies
                .iter()
                .filter(|file| file.name != "planet")
                .map(|file| body_of_the_pack(&file.name))
                .collect(),
            pull_strength: crate::game::Cave::gravity().pull_strength,
            default_generator: rolling_hills_generator_identifier(),
            assignment_cube_level: ASSIGNMENT_CUBE_LEVEL,
            ambient_light: AMBIENT_LIGHT,
            interface: data_packs::GameInterface {
                files: data_packs::builtin_interface(pack(), &live_values()),
                live_values: live_values(),
            },
        };
        Self {
            blocks: ids,
            package: ContentPackage::new(mark_placeable(blocks), spec),
        }
    }

    /// Adds a terrain generator that is data to a world of this game (a planet of another size or seed, for instance): `recipe` names the instance, the family
    /// (`voxunami_cave:planet_v1` is the planets) and the parameters. The world keeps the recipe, and a client that joins makes the same generator from it.
    pub fn add_generator_recipe(
        &self,
        world: &mut WorldData,
        recipe: GeneratorRecipe,
    ) -> Result<GeneratorId, RecipeError> {
        self.package.add_generator_recipe(world, recipe)
    }

    /// The channel holding each voxel's block.
    pub fn block_channel(&self) -> ChannelIndex {
        self.package.block_channel()
    }

    /// The channel holding each voxel's block state.
    /// The channel holding each voxel's orientation.
    pub fn orientation_channel(&self) -> ChannelIndex {
        self.package.orientation_channel()
    }

    pub fn state_channel(&self) -> ChannelIndex {
        self.package.state_channel()
    }

    /// The channel holding the block light of each voxel.
    pub fn light_channel(&self) -> ChannelIndex {
        self.package.channel(&light_channel_identifier())
    }

    /// The channel holding the levels of the light of a scale (see [`crate::multiscale_light`]).
    pub fn scale_channel(&self, scale: usize) -> ChannelIndex {
        self.package
            .channel(&multiscale_light::channel_identifier(scale))
    }
}

impl GameContent for CaveContent {
    fn view_channels(&self) -> ViewChannels {
        self.package.view_channels()
    }

    fn package_data(&self) -> PackageData {
        self.package.package_data()
    }

    fn live_values(&self) -> Vec<data_packs::LiveValue> {
        live_values()
    }

    fn apply_packs(&mut self, packs: &[RawPack]) -> Result<Vec<String>, PackErrors> {
        self.package.apply_packs(packs)
    }

    /// Cave's rules follow a replaced package (`plugins::cave_plugins_sharing`), so its packs may be read again while it runs.
    fn reload_packs(&mut self, packs: &[RawPack]) -> Result<Vec<String>, PackErrors> {
        let warnings = self.package.reload_packs(packs)?;
        // (Reading the packs again leaves the materials there are without a definition, as blocks nothing makes.)
        self.define_loaded_blocks();
        Ok(warnings)
    }

    fn material_generator(&self) -> Option<MaterialGenerator> {
        Some(crate::materials::generator())
    }

    /// The blocks Cave makes from their names are materials.
    fn define_blocks(&mut self, identifiers: &[NamespacedId]) -> usize {
        let materials: Vec<(NamespacedId, BlockDefinition)> = identifiers
            .iter()
            .filter(|identifier| crate::materials::is_material(identifier))
            .map(|identifier| (identifier.clone(), crate::materials::block_definition()))
            .collect();
        self.package.define_blocks(&materials)
    }

    fn visible_traits(&self, draws: &MaterialDraws) -> Vec<(NamespacedId, i64)> {
        crate::materials::traits::VisibleTraits::drawn(draws).to_message()
    }

    fn hidden_properties(&self, draws: &MaterialDraws) -> Vec<(NamespacedId, i64)> {
        crate::materials::properties::MaterialProperties::drawn(draws).for_the_server()
    }

    fn keep_on_the_server(&mut self, values: ServerOnly) {
        self.package.keep_on_the_server(values);
    }

    fn draw_pictures(&self, package: &mut PackageData, traits: &MaterialTraits) {
        crate::materials::draw_pictures(package, traits);
    }

    fn body_support(&self) -> BodySupport {
        self.package.body_support()
    }

    fn replicated_packs(&self) -> &[server::ServedPack] {
        self.package.replicated_packs()
    }

    fn set_replicated_packs(&mut self, packs: Vec<server::ServedPack>) {
        self.package.set_replicated_packs(packs);
    }

    fn packs_whole(&self) -> bool {
        self.package.packs_whole()
    }

    fn body_names(&self) -> Vec<NamespacedId> {
        self.package.body_names()
    }

    /// A new world with this seed: a level of space first, with the planet in it and the great rivers across it, the overworld (rolling hills everywhere) second, and third the level of the real solar
    /// system, empty but for its bodies (its terrain is air). Nothing is edited. A world that was saved before there was a planet is loaded as it was: with the overworld as its only level, and one
    /// saved before the solar system is loaded without it.
    fn new_world(&self, seed: u64) -> WorldData {
        let mut world = self.new_world_of_levels(seed);
        // The planet, and the bodies of the packs, and the solar system: the files were checked when the packs were loaded.
        self.package
            .add_bodies(&mut world)
            .unwrap_or_else(|why| panic!("the bodies of a new world cannot be made: {why}"));
        world
    }

    /// What loading a world file, or a server's description of a world, needs. `seed` is the
    /// world's: terrain generators are built from it.
    fn load_context(&mut self, seed: u64) -> LoadContext<'_> {
        self.package.load_context(seed)
    }

    /// The content tables a save or a description needs.
    fn registries(&self) -> Vec<(NamespacedId, &dyn IdentifierRegistry)> {
        self.package.registries()
    }
}

#[cfg(test)]
mod tests {
    use terrain::WorldTerrain;
    use voxel_grid::{Grid, GridLayout};
    use world_storage::{LevelData, ParsedWorld};

    use super::*;

    #[test]
    fn the_pack_of_cave_holds_the_files_of_the_data_folder_and_the_code_reads_every_one() {
        use pack_archive::{Archive, Limits};
        // A block file put in `data/blocks` and not registered in `CaveContent::new` would be a block nobody gets, and a body one nobody makes: the files the pack has
        // are the files the code names, no more and no fewer.
        let pack = pack();
        let blocks: Vec<&str> = pack.blocks.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(
            blocks,
            [
                "dev_axle_joint",
                "dev_ball_joint",
                "dev_docking_port",
                "dev_hinge_joint",
                "dev_rubber",
                "dev_sponge",
                "dev_waterbed"
            ]
        );
        let bodies: Vec<&str> = pack.bodies.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(
            bodies,
            [
                "cosmos_earth",
                "cosmos_jupiter",
                "cosmos_mars",
                "cosmos_mercury",
                "cosmos_moon",
                "cosmos_neptune",
                "cosmos_saturn",
                "cosmos_sun",
                "cosmos_uranus",
                "cosmos_venus",
                "planet"
            ]
        );
        assert!(pack.patches.is_empty() && pack.textures.is_empty());
        // (every screen and file of looks goes into the content by `builtin_interface`, which takes them all)
        let screens: Vec<&str> = pack.screens.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(screens, ["hotbar", "inventory"]);
        let styles: Vec<&str> = pack.styles.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(styles, ["cave"]);
        // The archive is the canonical one of exactly those files and the manifest.
        let archive = Archive::from_bytes(pack_archive_bytes(), &Limits::default())
            .expect("Cave's pack is a canonical archive");
        let paths: Vec<&str> = archive.files().map(|(path, _)| path).collect();
        assert_eq!(
            paths,
            [
                "blocks/dev_axle_joint.json",
                "blocks/dev_ball_joint.json",
                "blocks/dev_docking_port.json",
                "blocks/dev_hinge_joint.json",
                "blocks/dev_rubber.json",
                "blocks/dev_sponge.json",
                "blocks/dev_waterbed.json",
                "bodies/cosmos_earth.json",
                "bodies/cosmos_jupiter.json",
                "bodies/cosmos_mars.json",
                "bodies/cosmos_mercury.json",
                "bodies/cosmos_moon.json",
                "bodies/cosmos_neptune.json",
                "bodies/cosmos_saturn.json",
                "bodies/cosmos_sun.json",
                "bodies/cosmos_uranus.json",
                "bodies/cosmos_venus.json",
                "bodies/planet.json",
                "pack.json",
                "screens/hotbar.json",
                "screens/inventory.json",
                "styles/cave.json"
            ]
        );
    }

    #[test]
    fn a_new_overworld_world_saves_and_loads_back_as_the_same_world() {
        let content = CaveContent::new();
        let world = content.new_overworld_world(77);
        let bytes = world.save(&content.registries()).unwrap();

        let mut later = CaveContent::new();
        let parsed = ParsedWorld::parse(&bytes).unwrap();
        let seed = parsed.world_seed();
        let (loaded, report) = parsed.load(later.load_context(seed)).unwrap();
        assert_eq!(seed, 77);
        assert!(report.missing_content.is_empty());
        assert!(report.extra_channels.is_empty());
        assert_eq!(loaded.world_seed, 77);
        assert_eq!(
            loaded.main().preferred_default_generator(),
            &rolling_hills_generator_identifier()
        );
        assert_eq!(loaded.save(&later.registries()).unwrap(), bytes);
    }

    #[test]
    fn a_world_saved_before_blocks_had_states_loads_with_every_block_in_the_first_state() {
        // The old layout had the block channel alone.
        let content = CaveContent::new();
        let old_layout = Arc::new(
            GridLayout::new(vec![content.blocks.block_channel()])
                .expect("one channel is a valid layout"),
        );
        let generators =
            generators::terrain_generators(&content.blocks, 5, content.block_channel());
        let default = generators
            .runtime_id(&rolling_hills_generator_identifier())
            .unwrap();
        let mut old_world = WorldData::new(
            5,
            overworld_id(),
            LevelData::new(
                WorldTerrain::new(generators, default, ASSIGNMENT_CUBE_LEVEL).unwrap(),
                Grid::new(old_layout),
            ),
        );
        let edited = voxel_space::VoxelCoordinate::new(3, 4, 5);
        old_world
            .main_mut()
            .overrides
            .set(content.block_channel(), edited, content.blocks.stone);
        let bytes = old_world.save(&content.registries()).unwrap();

        let mut later = CaveContent::new();
        let parsed = ParsedWorld::parse(&bytes).unwrap();
        let seed = parsed.world_seed();
        let (loaded, report) = parsed.load(later.load_context(seed)).unwrap();
        assert!(report.missing_content.is_empty());
        assert!(report.extra_channels.is_empty());
        let overrides = &loaded.main().overrides;
        assert_eq!(
            overrides.get(later.block_channel(), edited),
            later.blocks.stone
        );
        assert_eq!(overrides.get(later.state_channel(), edited), 0);
        // Saving it again writes the channel it now has.
        assert_ne!(loaded.save(&later.registries()).unwrap(), bytes);
    }

    #[test]
    fn faces_no_light_reaches_are_black_until_there_is_sky_light() {
        assert_eq!(AMBIENT_LIGHT, 0);
        assert_eq!(CaveContent::new().ambient_light(), 0);
    }

    #[test]
    fn the_block_channel_is_the_first_and_defaults_to_air() {
        let content = CaveContent::new();
        assert_eq!(content.block_channel().get(), 0);
        assert_eq!(content.state_channel().get(), 1);
        assert_eq!(content.light_channel().get(), 2);
        assert_eq!(content.blocks.light_channel().default_value, 0);
        assert_eq!(content.blocks.state_channel().default_value, 0);
        assert_eq!(
            content.blocks.block_channel().default_value,
            content.blocks.air
        );
    }
}
