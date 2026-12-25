//! What a client needs to show a world, as the server sends it in `Welcome`: how every block looks
//! and which channels the view reads. Nothing here comes from the client's own copy of the game, so a
//! client draws what the server says, and a recording of the stream plays the same with any content
//! installed.
//!
//! The byte form is canonical (see `block_models`' codec): the same data is the same bytes.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

use binary_codec::{ByteReader, ByteWriter, DecodeError};
use block_models::{
    BlockDefinition, BlockTable, FacePictures, MOST_TILE_BYTES, MOST_TILE_SIZES,
    MOST_TILES_OF_A_SIZE, PropertyError, PropertySchema, TileRef,
};
use content_registry::IdentifierRegistry;
use data_packs::{
    BodyLook, InterfaceFiles, MAXIMUM_LANGUAGES, MAXIMUM_SCREENS, MAXIMUM_TRANSLATIONS, Tile,
    is_language, is_tile_size,
};
use namespaced_id::NamespacedId;
use voxel_grid::GridLayout;
use world_view::ViewChannels;

/// Why the data a server sent cannot be used.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PackageError {
    #[error("the package is damaged: {0}")]
    Damaged(#[from] DecodeError),
    #[error("the package's blocks cannot be used: {0}")]
    Blocks(#[from] PropertyError),
    #[error("the package names the channel {0}, which the world does not have")]
    NoChannel(NamespacedId),
    #[error("the package is for the block registry {0}, which this game does not have")]
    NoBlockRegistry(NamespacedId),
    #[error("the blocks need {materials} colours and at most {limit} can be drawn")]
    TooManyMaterials { materials: usize, limit: usize },
    #[error("the package's screens cannot be read: {0}")]
    Screens(String),
}

/// Whether the renderer can draw a table's colours (a block each, and the colours of states): it draws at most
/// [`renderer::MAXIMUM_GAME_MATERIALS`], and a table of more would be a panic there.
pub fn check_materials(table: &BlockTable) -> Result<(), PackageError> {
    let materials = table.palette().len();
    if materials > renderer::MAXIMUM_GAME_MATERIALS {
        return Err(PackageError::TooManyMaterials {
            materials,
            limit: renderer::MAXIMUM_GAME_MATERIALS,
        });
    }
    Ok(())
}

/// The least bytes a block (an identifier and a presence flag) takes, for `read_count`.
const BLOCK_BYTES: usize = 3;

/// The most bodies a package says the look of: more than any world has, so that a server cannot make a client keep a list without end.
const MAXIMUM_BODY_LOOKS: usize = 1 << 16;

/// The least bytes the look of a body takes, for `read_count`.
const BODY_LOOK_BYTES: usize = 7;

/// The data a client builds its view of a world from.
#[derive(Clone, Debug, PartialEq)]
pub struct PackageData {
    /// The properties blocks can set, the engine's and the game's.
    pub properties: PropertySchema,
    /// The kind of the block registry in world files (such as `my_game:block`).
    pub block_registry: NamespacedId,
    /// Every block of the world, in the order of their numbers, with its definition; `None` for a block
    /// whose plugin the server does not have (drawn as unknown).
    pub blocks: Vec<(NamespacedId, Option<BlockDefinition>)>,
    /// The channel holding each voxel's block, and where the game has them, its state and its light.
    pub block_channel: NamespacedId,
    pub state_channel: Option<NamespacedId>,
    pub orientation_channel: Option<NamespacedId>,
    pub light_channel: Option<NamespacedId>,
    /// How bright a face is that no light reaches, 0 to 255.
    pub ambient_light: u8,
    /// The pictures of the blocks, by size, smallest first: each size's pictures in the order of their places (the pictures of a block name them by size number and
    /// place), the sizes all different, each picture as big as its size says. Raw pixels: a client never decodes an image it was sent.
    pub tile_classes: Vec<Vec<Tile>>,
    /// The screens and looks, as their files say them: what a client reads and draws.
    pub interface: InterfaceFiles,
    /// How each body of the world is seen from too far off for its ground to be drawn, by the body's name, which is the name of the generator of its ground.
    pub body_looks: BTreeMap<NamespacedId, BodyLook>,
    /// Values of properties that blocks have **on the server alone** (such as what a generated material weighs): they are in the tables made of this package and **not
    /// in its bytes** ([`PackageData::encode`]), so no client and no recording is given them. A decoded package has none.
    pub server_only: ServerOnly,
}

/// By block, properties and the value each has in every state.
pub type ServerOnly = BTreeMap<NamespacedId, Vec<(NamespacedId, i64)>>;

impl PackageData {
    /// A package with one block and nothing else to say, for tests of what only needs one to exist.
    #[cfg(test)]
    pub(crate) fn for_tests() -> Self {
        let id = |text: &str| text.parse().expect("a valid identifier");
        Self {
            properties: PropertySchema::new(),
            block_registry: id("test:block"),
            blocks: vec![(id("test:air"), Some(BlockDefinition::air()))],
            block_channel: id("test:block"),
            state_channel: None,
            orientation_channel: None,
            light_channel: None,
            ambient_light: 0,
            interface: Default::default(),
            tile_classes: Vec::new(),
            body_looks: BTreeMap::new(),
            server_only: ServerOnly::new(),
        }
    }

    /// The definition of a block as the tables made of this package have it: its own, with the values that are kept on the server.
    fn with_server_values<'a>(
        &self,
        identifier: &NamespacedId,
        definition: &'a BlockDefinition,
    ) -> Cow<'a, BlockDefinition> {
        let Some(values) = self.server_only.get(identifier) else {
            return Cow::Borrowed(definition);
        };
        let mut definition = definition.clone();
        for (key, value) in values {
            definition.set_property_value(key.clone(), None, *value);
        }
        Cow::Owned(definition)
    }

    /// The blocks whose definitions give a true value for the property `key` (a flag a game reads, such as which blocks a player
    /// can place), in the order of the blocks. A block with no definition is not among them.
    /// The colour a block is drawn in on a screen: its definition's, or magenta for one there is none of.
    pub fn swatch_color(&self, block: &NamespacedId) -> ui::Color {
        let [red, green, blue] = self
            .blocks
            .iter()
            .find(|(identifier, _)| identifier == block)
            .and_then(|(_, definition)| definition.as_ref())
            .map_or([1.0, 0.0, 1.0], |definition| definition.color);
        let byte = |component: f32| (component.clamp(0.0, 1.0) * 255.0).round() as u8;
        ui::Color([byte(red), byte(green), byte(blue)])
    }

    pub fn blocks_with(&self, key: &block_models::PropertyKey<bool>) -> Vec<NamespacedId> {
        let key: NamespacedId = key
            .id()
            .parse()
            .expect("a property key is a valid identifier");
        self.blocks
            .iter()
            .filter(|(_, definition)| {
                definition
                    .as_ref()
                    .is_some_and(|definition| definition.property_value(&key, None, 0) != 0)
            })
            .map(|(identifier, _)| identifier.clone())
            .collect()
    }

    /// The number of the block called `identifier`: its place among the blocks, which are in the order of their numbers. `None` for a block the package does not
    /// list.
    pub fn raw_of(&self, identifier: &NamespacedId) -> Option<u32> {
        let place = self
            .blocks
            .iter()
            .position(|(listed, _)| listed == identifier)?;
        u32::try_from(place).ok()
    }

    /// Adds a picture to the package's and returns its place, keeping the sizes smallest first (what blocks say of the places of pictures of a
    /// greater size moves with that size). `None`, with nothing changed, if there is no room: there are [`MOST_TILE_SIZES`] sizes already and
    /// this is another, or [`MOST_TILES_OF_A_SIZE`] pictures of its size. This is for pictures a **client** draws itself: the limit on the
    /// bytes a server may send is not theirs.
    pub fn add_picture(&mut self, tile: Tile) -> Option<TileRef> {
        let size = tile.size();
        let class = self
            .tile_classes
            .iter()
            .position(|class| class[0].size() >= size)
            .unwrap_or(self.tile_classes.len());
        if self
            .tile_classes
            .get(class)
            .is_some_and(|class| class[0].size() == size)
        {
            let place = TileRef::new(class, self.tile_classes[class].len())?;
            self.tile_classes[class].push(tile);
            return Some(place);
        }
        if self.tile_classes.len() >= MOST_TILE_SIZES {
            return None;
        }
        self.tile_classes.insert(class, vec![tile]);
        // The sizes from here up have a number one greater than they had.
        let moved = |place: TileRef| {
            let number = place.class() + usize::from(place.class() >= class);
            TileRef::new(number, place.layer()).expect("there was room for one more size")
        };
        for (_, definition) in &mut self.blocks {
            let Some(definition) = definition else {
                continue;
            };
            if let Some(pictures) = definition.pictures().copied() {
                definition.set_pictures(Some(FacePictures {
                    top: moved(pictures.top),
                    side: moved(pictures.side),
                    bottom: moved(pictures.bottom),
                }));
            }
        }
        TileRef::new(class, 0)
    }

    /// What every block and state looks like and how it fills its cell, by block number. An error if
    /// a definition sets a property the schema lacks, a value it does not take, or a state its block
    /// does not have.
    pub fn block_table(&self) -> Result<BlockTable, PropertyError> {
        let definitions: Vec<Option<Cow<'_, BlockDefinition>>> = self
            .blocks
            .iter()
            .map(|(identifier, definition)| {
                Some(self.with_server_values(identifier, definition.as_ref()?))
            })
            .collect();
        let definitions: Vec<Option<&BlockDefinition>> =
            definitions.iter().map(Option::as_deref).collect();
        BlockTable::try_from_definitions(&self.properties, &definitions)
    }

    /// The same table, with the blocks numbered as `numbering` has them (a client numbers content its own
    /// way and learns the server's numbering only to translate it). A block the package has no definition
    /// for, because the server lacks its plugin or does not know it, is unknown.
    pub fn block_table_numbered_by(
        &self,
        numbering: &dyn IdentifierRegistry,
    ) -> Result<BlockTable, PropertyError> {
        let definitions: HashMap<&NamespacedId, Cow<'_, BlockDefinition>> = self
            .blocks
            .iter()
            .filter_map(|(identifier, definition)| {
                let definition = self.with_server_values(identifier, definition.as_ref()?);
                Some((identifier, definition))
            })
            .collect();
        let numbered: Vec<Option<&BlockDefinition>> = (0..numbering.entry_count() as u32)
            .map(|raw| {
                let identifier = numbering.identifier_of_raw(raw)?;
                definitions.get(identifier).map(Cow::as_ref)
            })
            .collect();
        BlockTable::try_from_definitions(&self.properties, &numbered)
    }

    /// The channels the view reads, found by name in `layout`.
    pub fn view_channels(&self, layout: &GridLayout) -> Result<ViewChannels, PackageError> {
        let find = |identifier: &NamespacedId| {
            layout
                .channel_index(identifier)
                .ok_or_else(|| PackageError::NoChannel(identifier.clone()))
        };
        Ok(ViewChannels::new(
            find(&self.block_channel)?,
            self.state_channel.as_ref().map(find).transpose()?,
            self.light_channel.as_ref().map(find).transpose()?,
        )
        .with_orientations(self.orientation_channel.as_ref().map(find).transpose()?))
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut writer = ByteWriter::new();
        self.properties.encode(&mut writer);
        writer.write_identifier(&self.block_registry);
        writer.write_varint(self.blocks.len() as u64);
        for (identifier, definition) in &self.blocks {
            writer.write_identifier(identifier);
            match definition {
                Some(definition) => {
                    writer.write_u8(1);
                    definition.encode(&mut writer);
                }
                None => writer.write_u8(0),
            }
        }
        writer.write_identifier(&self.block_channel);
        for channel in [
            &self.state_channel,
            &self.light_channel,
            &self.orientation_channel,
        ] {
            match channel {
                Some(identifier) => {
                    writer.write_u8(1);
                    writer.write_identifier(identifier);
                }
                None => writer.write_u8(0),
            }
        }
        writer.write_u8(self.ambient_light);
        writer.write_varint(self.interface.screens.len() as u64);
        for (identifier, text) in &self.interface.screens {
            writer.write_identifier(identifier);
            writer.write_string(text);
        }
        writer.write_varint(self.interface.styles.len() as u64);
        for text in &self.interface.styles {
            writer.write_string(text);
        }
        writer.write_varint(self.interface.languages.len() as u64);
        for (language, translations) in &self.interface.languages {
            writer.write_string(language);
            writer.write_varint(translations.len() as u64);
            for (key, translation) in translations {
                writer.write_identifier(key);
                writer.write_string(translation);
            }
        }
        writer.write_varint(self.body_looks.len() as u64);
        for (identifier, look) in &self.body_looks {
            writer.write_identifier(identifier);
            writer.write_raw(&look.color);
            writer.write_u8(u8::from(look.shines));
        }
        writer.write_varint(self.tile_classes.len() as u64);
        for class in &self.tile_classes {
            let first = class.first().expect("a size of pictures has a picture");
            assert!(
                class.iter().all(|tile| tile.size() == first.size()),
                "the pictures of a size are all of that size"
            );
            writer.write_varint(u64::from(first.size()));
            writer.write_varint(class.len() as u64);
            for tile in class {
                // A byte says which companions follow the picture's pixels (bit 0: the specular picture's, bit 1: the normal picture's).
                writer.write_u8(
                    u8::from(tile.specular().is_some()) | (u8::from(tile.normal().is_some()) << 1),
                );
                writer.write_raw(tile.rgba());
                for companion in [tile.specular(), tile.normal()].into_iter().flatten() {
                    writer.write_raw(companion);
                }
            }
        }
        writer.into_bytes()
    }

    /// Reads what [`PackageData::encode`] wrote. An error for anything that would not have been written,
    /// including two blocks with one identifier.
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut reader = ByteReader::new(bytes);
        let properties = PropertySchema::decode(&mut reader)?;
        let block_registry = reader.read_identifier()?;
        let count = reader.read_count(BLOCK_BYTES)?;
        let mut blocks = Vec::with_capacity(count);
        let mut seen = HashSet::new();
        for _ in 0..count {
            let identifier = reader.read_identifier()?;
            if !seen.insert(identifier.clone()) {
                return Err(DecodeError::Invalid("two blocks have one identifier"));
            }
            let definition = match reader.read_u8()? {
                0 => None,
                1 => Some(BlockDefinition::decode(&mut reader)?),
                _ => return Err(DecodeError::Invalid("a block's flag is neither 0 nor 1")),
            };
            blocks.push((identifier, definition));
        }
        let block_channel = reader.read_identifier()?;
        let optional_channel = |reader: &mut ByteReader<'_>| match reader.read_u8()? {
            0 => Ok(None),
            1 => reader.read_identifier().map(Some),
            _ => Err(DecodeError::Invalid("a channel's flag is neither 0 nor 1")),
        };
        let state_channel = optional_channel(&mut reader)?;
        let light_channel = optional_channel(&mut reader)?;
        let orientation_channel = optional_channel(&mut reader)?;
        let ambient_light = reader.read_u8()?;
        let mut interface = InterfaceFiles::default();
        let count = reader.read_count(2)?;
        if count > MAXIMUM_SCREENS {
            return Err(DecodeError::Invalid("the package has too many screens"));
        }
        for _ in 0..count {
            let identifier = reader.read_identifier()?;
            // in order and each once, so that a package has one byte string
            if interface
                .screens
                .last_key_value()
                .is_some_and(|(last, _)| *last >= identifier)
            {
                return Err(DecodeError::Invalid("the screens are not in order"));
            }
            let text = reader.read_string()?.to_owned();
            interface.screens.insert(identifier, text);
        }
        for _ in 0..reader.read_count(1)? {
            interface.styles.push(reader.read_string()?.to_owned());
        }
        let languages = reader.read_count(2)?;
        if languages > MAXIMUM_LANGUAGES {
            return Err(DecodeError::Invalid("the package has too many languages"));
        }
        let mut translations = 0;
        for _ in 0..languages {
            let language = reader.read_string()?.to_owned();
            if !is_language(&language)
                || interface
                    .languages
                    .last_key_value()
                    .is_some_and(|(last, _)| *last >= language)
            {
                return Err(DecodeError::Invalid("the languages are not in order"));
            }
            let count = reader.read_count(2)?;
            translations += count;
            if translations > MAXIMUM_TRANSLATIONS {
                return Err(DecodeError::Invalid(
                    "the package has too many translations",
                ));
            }
            let mut words = BTreeMap::new();
            for _ in 0..count {
                let key = reader.read_identifier()?;
                if words.last_key_value().is_some_and(|(last, _)| *last >= key) {
                    return Err(DecodeError::Invalid("the translations are not in order"));
                }
                words.insert(key, reader.read_string()?.to_owned());
            }
            interface.languages.insert(language, words);
        }
        let mut body_looks = BTreeMap::new();
        let count = reader.read_count(BODY_LOOK_BYTES)?;
        if count > MAXIMUM_BODY_LOOKS {
            return Err(DecodeError::Invalid("the package has too many bodies"));
        }
        for _ in 0..count {
            let identifier = reader.read_identifier()?;
            // in order and each once, so that a package has one byte string
            if body_looks
                .last_key_value()
                .is_some_and(|(last, _)| *last >= identifier)
            {
                return Err(DecodeError::Invalid("the bodies are not in order"));
            }
            let color = reader
                .read_raw(3)?
                .try_into()
                .expect("three bytes were read");
            let shines = match reader.read_u8()? {
                0 => false,
                1 => true,
                _ => return Err(DecodeError::Invalid("a body's flag is neither 0 nor 1")),
            };
            body_looks.insert(identifier, BodyLook { color, shines });
        }
        let class_count = reader.read_count(2)?;
        if class_count > MOST_TILE_SIZES {
            return Err(DecodeError::Invalid(
                "there are more sizes of picture than a world has",
            ));
        }
        let mut tile_classes: Vec<Vec<Tile>> = Vec::with_capacity(class_count);
        let mut bytes_in_all = 0usize;
        for _ in 0..class_count {
            let size = u32::try_from(reader.read_varint()?).unwrap_or(0);
            if !is_tile_size(size) {
                return Err(DecodeError::Invalid(
                    "a size of picture is not one a picture has",
                ));
            }
            if tile_classes
                .last()
                .is_some_and(|before| before[0].size() >= size)
            {
                return Err(DecodeError::Invalid(
                    "the sizes of picture are repeated or not smallest first",
                ));
            }
            let tile_bytes = size as usize * size as usize * 4;
            let count = reader.read_count(tile_bytes + 1)?;
            if count == 0 || count > MOST_TILES_OF_A_SIZE {
                return Err(DecodeError::Invalid(
                    "a size of picture has no pictures or more than a world has",
                ));
            }
            let mut tiles = Vec::with_capacity(count);
            for _ in 0..count {
                let flags = reader.read_u8()?;
                if flags > 0b11 {
                    return Err(DecodeError::Invalid(
                        "a picture names companions that there are not",
                    ));
                }
                // (Counted before the pixels are asked for, so that a server cannot make a client read what it will refuse.)
                bytes_in_all += (1 + flags.count_ones() as usize) * tile_bytes;
                if bytes_in_all > MOST_TILE_BYTES {
                    return Err(DecodeError::Invalid(
                        "the pictures take more bytes than a client is sent",
                    ));
                }
                let mut tile = Tile::from_rgba(size, reader.read_raw(tile_bytes)?.to_vec());
                if flags & 0b01 != 0 {
                    tile = tile.with_specular(reader.read_raw(tile_bytes)?.to_vec());
                }
                if flags & 0b10 != 0 {
                    tile = tile.with_normal(reader.read_raw(tile_bytes)?.to_vec());
                }
                tiles.push(tile);
            }
            tile_classes.push(tiles);
        }
        reader.finish()?;
        for (_, definition) in &blocks {
            let Some(pictures) = definition.as_ref().and_then(BlockDefinition::pictures) else {
                continue;
            };
            for place in [pictures.top, pictures.side, pictures.bottom] {
                if tile_classes
                    .get(place.class())
                    .is_none_or(|class| place.layer() >= class.len())
                {
                    return Err(DecodeError::Invalid(
                        "a block has a picture that the package does not hold",
                    ));
                }
            }
        }
        Ok(Self {
            properties,
            block_registry,
            blocks,
            block_channel,
            state_channel,
            orientation_channel,
            light_channel,
            ambient_light,
            tile_classes,
            interface,
            body_looks,
            server_only: ServerOnly::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use block_models::{Shape, engine::DENSITY};
    use proptest::prelude::*;

    use super::*;

    fn id(text: &str) -> NamespacedId {
        text.parse().unwrap()
    }

    #[test]
    fn the_looks_of_the_bodies_survive_the_bytes_and_are_in_order_there() {
        let mut package = sample();
        package.body_looks = [
            (
                id("a:sun"),
                BodyLook {
                    color: [255, 244, 214],
                    shines: true,
                },
            ),
            (
                id("b:moon"),
                BodyLook {
                    color: [175, 175, 170],
                    shines: false,
                },
            ),
        ]
        .into();
        let bytes = package.encode();
        assert_eq!(PackageData::decode(&bytes), Ok(package.clone()));
        // the first body renamed so that the two are out of order: the bytes are of the same length
        let at = bytes
            .windows(5)
            .position(|found| found == b"a:sun")
            .expect("the name is in the bytes");
        let mut swapped = bytes.clone();
        swapped[at] = b'c';
        assert!(PackageData::decode(&swapped).is_err());
        // cut short anywhere at the end, it is refused
        for short in bytes.len() - 10..bytes.len() {
            assert!(PackageData::decode(&bytes[..short]).is_err(), "{short}");
        }
    }

    #[test]
    fn the_screens_and_looks_survive_the_bytes_and_are_in_order_there() {
        let mut package = sample();
        package.interface.screens = [
            (id("a:one"), "{\"type\":\"screen\"}".to_owned()),
            (id("b:two"), "{}".to_owned()),
        ]
        .into();
        package.interface.styles = vec!["{}".to_owned(), "{\"good\":{}}".to_owned()];
        let bytes = package.encode();
        assert_eq!(PackageData::decode(&bytes), Ok(package.clone()));
        // the first screen renamed so that the two are out of order: the bytes are of the same length
        let at = bytes
            .windows(5)
            .position(|found| found == b"a:one")
            .expect("the name is in the bytes");
        let mut swapped = bytes.clone();
        swapped[at] = b'c';
        assert_eq!(
            PackageData::decode(&swapped),
            Err(DecodeError::Invalid("the screens are not in order"))
        );
    }

    fn sample() -> PackageData {
        PackageData {
            properties: PropertySchema::new(),
            block_registry: id("test_game:block"),
            blocks: vec![
                (id("test_game:air"), Some(BlockDefinition::air())),
                (
                    id("test_game:rock"),
                    Some(BlockDefinition::cube([0.5; 3]).with_property(&DENSITY, 2500)),
                ),
                (
                    id("test_game:slab"),
                    Some(
                        BlockDefinition::cube([0.1, 0.2, 0.3])
                            .with_shapes(vec![Shape::full(), Shape::empty()]),
                    ),
                ),
                (id("gone_plugin:thing"), None),
            ],
            block_channel: id("test_game:block"),
            state_channel: Some(id("test_game:state")),
            orientation_channel: None,
            light_channel: Some(id("test_game:light")),
            ambient_light: 90,
            interface: Default::default(),
            tile_classes: Vec::new(),
            body_looks: BTreeMap::new(),
            server_only: ServerOnly::new(),
        }
    }

    fn tile(size: u32, first_pixel: u8) -> Tile {
        let mut rgba = vec![0u8; (size * size * 4) as usize];
        rgba[0] = first_pixel;
        Tile::from_rgba(size, rgba)
    }

    /// The sample with two sizes of picture, and a block that has pictures among them.
    fn pictured() -> PackageData {
        use block_models::{FacePictures, TileRef};
        let mut package = sample();
        package.tile_classes = vec![vec![tile(8, 1), tile(8, 2)], vec![tile(16, 3)]];
        let place = |class, layer| TileRef::new(class, layer).unwrap();
        package.blocks[1].1 = Some(
            BlockDefinition::cube([0.5; 3])
                .with_texture(id("test_game:rock"))
                .with_pictures(FacePictures {
                    top: place(0, 1),
                    side: place(1, 0),
                    bottom: place(0, 0),
                }),
        );
        package
    }

    /// The bytes of the sample up to its pictures (`tile_classes` empty), with these bytes for the pictures instead of the empty list.
    fn with_picture_section(section: &[u8]) -> Vec<u8> {
        let mut bytes = sample().encode();
        assert_eq!(
            bytes.pop(),
            Some(0),
            "the control: the empty list of sizes is one byte"
        );
        bytes.extend_from_slice(section);
        bytes
    }

    /// The three pictures of the block of `pictured()` that has them, as pixels.
    fn seen_on_the_block(package: &PackageData) -> [Tile; 3] {
        let pictures = *package.blocks[1].1.as_ref().unwrap().pictures().unwrap();
        [pictures.top, pictures.side, pictures.bottom]
            .map(|place| package.tile_classes[place.class()][place.layer()].clone())
    }

    #[test]
    fn an_added_picture_goes_with_its_size_and_what_blocks_say_of_other_pictures_still_means_them()
    {
        // `pictured()` has two of 8 and one of 16, and a block with (0, 1) on top, (1, 0) on its sides and (0, 0) under it.
        let before = seen_on_the_block(&pictured());
        // Of a size there is: at its end.
        let mut package = pictured();
        let added = package.add_picture(tile(16, 9)).unwrap();
        assert_eq!((added.class(), added.layer()), (1, 1));
        assert_eq!(package.tile_classes[1][1], tile(16, 9));
        assert_eq!(seen_on_the_block(&package), before);
        // Of a size between the two: the greater size moves up, and the block still has the same pictures.
        let mut spread = pictured();
        spread.tile_classes[1] = vec![tile(32, 3)];
        let before = seen_on_the_block(&spread);
        let added = spread.add_picture(tile(16, 7)).unwrap();
        assert_eq!((added.class(), added.layer()), (1, 0));
        assert_eq!(spread.tile_classes.len(), 3);
        assert_eq!(seen_on_the_block(&spread), before);
        assert_eq!(PackageData::decode(&spread.encode()), Ok(spread.clone()));
        // Of a size under all of them: everything moves up.
        let mut smaller = pictured();
        smaller.tile_classes = vec![vec![tile(16, 1), tile(16, 2)], vec![tile(32, 3)]];
        let before = seen_on_the_block(&smaller);
        let added = smaller.add_picture(tile(8, 4)).unwrap();
        assert_eq!((added.class(), added.layer()), (0, 0));
        assert_eq!(seen_on_the_block(&smaller), before);
        assert_eq!(PackageData::decode(&smaller.encode()), Ok(smaller.clone()));
    }

    #[test]
    fn there_is_no_room_for_a_257th_picture_of_a_size_or_a_fifth_size() {
        let mut package = sample();
        for number in 0..MOST_TILES_OF_A_SIZE {
            assert!(package.add_picture(tile(8, number as u8)).is_some());
        }
        let full = package.clone();
        assert_eq!(package.add_picture(tile(8, 0)), None);
        assert_eq!(package, full, "nothing changed");
        for size in [16, 32, 64] {
            assert!(package.add_picture(tile(size, 0)).is_some());
        }
        let four = package.clone();
        assert_eq!(package.add_picture(tile(128, 0)), None);
        assert_eq!(package, four, "nothing changed");
    }

    #[test]
    fn pictures_survive_the_trip_exactly_smallest_size_first_and_are_the_raw_pixels() {
        let package = pictured();
        let bytes = package.encode();
        assert_eq!(PackageData::decode(&bytes), Ok(package.clone()));
        // The section is the count of sizes, then for each the size, the count and the pictures (a byte of flags for the companions, and the pixels), after the ambient light.
        let tail = bytes.len() - (1 + (1 + 1 + 2 * (1 + 8 * 8 * 4)) + (1 + 1 + (1 + 16 * 16 * 4)));
        assert_eq!(bytes[tail], 2);
        assert_eq!(&bytes[tail + 1..tail + 3], [8, 2]);
        assert_eq!(bytes[tail + 3], 0, "no companions");
        assert_eq!(
            bytes[tail + 4],
            1,
            "the first pixel of the first picture of 8"
        );
    }

    /// `pictured()` with companions on some of its pictures: a specular one on the first of 8, both on the second, a normal one on the one of 16.
    fn with_companions() -> PackageData {
        let mut package = pictured();
        let companion = |size: u32, first: u8| {
            let mut rgba = vec![first.wrapping_add(100); (size * size * 4) as usize];
            rgba[0] = first;
            rgba
        };
        let classes = &mut package.tile_classes;
        classes[0][0] = classes[0][0].clone().with_specular(companion(8, 11));
        classes[0][1] = classes[0][1]
            .clone()
            .with_specular(companion(8, 12))
            .with_normal(companion(8, 13));
        classes[1][0] = classes[1][0].clone().with_normal(companion(16, 14));
        package
    }

    #[test]
    fn companions_survive_the_trip_exactly_each_on_its_own_picture_and_follow_the_pixels_of_the_picture_in_the_order_specular_then_normal()
     {
        let package = with_companions();
        let bytes = package.encode();
        let decoded = PackageData::decode(&bytes).unwrap();
        assert_eq!(decoded, package);
        let [first, second] = &decoded.tile_classes[0][..] else {
            panic!("two pictures of 8");
        };
        assert_eq!(
            (first.specular().map(|s| s[0]), first.normal()),
            (Some(11), None)
        );
        assert_eq!(
            (
                second.specular().map(|s| s[0]),
                second.normal().map(|n| n[0])
            ),
            (Some(12), Some(13))
        );
        assert_eq!(decoded.tile_classes[1][0].normal().map(|n| n[0]), Some(14));
        // The bytes: after the section's start, the first picture of 8 has flags 1, its pixels, its specular picture.
        let start =
            bytes.len() - (1 + (1 + 1 + (1 + 2 * 256) + (1 + 3 * 256)) + (1 + 1 + (1 + 2 * 1024)));
        assert_eq!(&bytes[start + 1..start + 3], [8, 2]);
        assert_eq!(bytes[start + 3], 0b01);
        assert_eq!(bytes[start + 4], 1, "the picture's own first pixel");
        assert_eq!(bytes[start + 4 + 256], 11, "then the specular picture");
        assert_eq!(
            bytes[start + 4 + 512],
            0b11,
            "the second picture's flags: both"
        );
    }

    #[test]
    fn flags_that_name_companions_there_are_not_are_refused_and_companions_count_against_the_8_mib()
    {
        let mut writer = ByteWriter::new();
        writer.write_varint(1);
        writer.write_varint(8);
        writer.write_varint(1);
        writer.write_u8(4);
        writer.write_raw(&[0; 256]);
        assert_eq!(
            PackageData::decode(&with_picture_section(&writer.into_bytes())),
            Err(DecodeError::Invalid(
                "a picture names companions that there are not"
            ))
        );
        // 11 pictures of 256 with both companions are 33 of them, over the limit as 33 plain ones are; 10 are 30, under it.
        let section = |count: u64| {
            let mut writer = ByteWriter::new();
            writer.write_varint(1);
            writer.write_varint(256);
            writer.write_varint(count);
            for _ in 0..count {
                writer.write_u8(0b11);
                writer.write_raw(&vec![0; 3 * 256 * 256 * 4]);
            }
            writer.into_bytes()
        };
        assert!(PackageData::decode(&with_picture_section(&section(10))).is_ok());
        assert_eq!(
            PackageData::decode(&with_picture_section(&section(11))),
            Err(DecodeError::Invalid(
                "the pictures take more bytes than a client is sent"
            ))
        );
    }

    #[test]
    fn a_package_with_no_pictures_ends_with_one_byte_that_says_so() {
        let bytes = sample().encode();
        assert_eq!(bytes.last(), Some(&0));
        assert_eq!(
            PackageData::decode(&bytes).unwrap().tile_classes,
            Vec::<Vec<Tile>>::new()
        );
    }

    #[test]
    fn sizes_that_are_not_sizes_or_not_in_order_or_empty_or_too_many_are_refused_with_the_reason() {
        let section = |classes: &[(u64, u64)]| {
            let mut writer = ByteWriter::new();
            writer.write_varint(classes.len() as u64);
            for (size, count) in classes {
                writer.write_varint(*size);
                writer.write_varint(*count);
                for _ in 0..*count {
                    writer.write_u8(0);
                    writer.write_raw(&vec![0; (*size * *size * 4) as usize]);
                }
            }
            writer.into_bytes()
        };
        let refused = |classes: &[(u64, u64)]| {
            PackageData::decode(&with_picture_section(&section(classes))).unwrap_err()
        };
        assert!(PackageData::decode(&with_picture_section(&section(&[(8, 1), (16, 1)]))).is_ok());
        let not_a_size = DecodeError::Invalid("a size of picture is not one a picture has");
        for size in [0, 4, 12, 512, 1 << 33] {
            // (A size of 4 billion could not be made room for: it is refused before the pixels are asked for.)
            let mut writer = ByteWriter::new();
            writer.write_varint(1);
            writer.write_varint(size);
            writer.write_varint(1);
            assert_eq!(
                PackageData::decode(&with_picture_section(&writer.into_bytes())),
                Err(not_a_size.clone()),
                "{size}"
            );
        }
        let unordered =
            DecodeError::Invalid("the sizes of picture are repeated or not smallest first");
        assert_eq!(refused(&[(16, 1), (8, 1)]), unordered);
        assert_eq!(refused(&[(8, 1), (8, 1)]), unordered);
        assert_eq!(
            refused(&[(8, 1), (16, 1), (32, 1), (64, 1), (128, 1)]),
            DecodeError::Invalid("there are more sizes of picture than a world has")
        );
        let count =
            DecodeError::Invalid("a size of picture has no pictures or more than a world has");
        let mut none = ByteWriter::new();
        none.write_varint(1);
        none.write_varint(8);
        none.write_varint(0);
        assert_eq!(
            PackageData::decode(&with_picture_section(&none.into_bytes())),
            Err(count.clone())
        );
        assert_eq!(refused(&[(8, 257)]), count);
        assert!(PackageData::decode(&with_picture_section(&section(&[(8, 256)]))).is_ok());
    }

    #[test]
    fn pictures_that_take_more_than_8_mib_are_refused_and_exactly_8_mib_is_not() {
        let section = |count: u64| {
            let mut writer = ByteWriter::new();
            writer.write_varint(1);
            writer.write_varint(256);
            writer.write_varint(count);
            for _ in 0..count {
                writer.write_u8(0);
                writer.write_raw(&vec![0; 256 * 256 * 4]);
            }
            writer.into_bytes()
        };
        assert!(PackageData::decode(&with_picture_section(&section(32))).is_ok());
        assert_eq!(
            PackageData::decode(&with_picture_section(&section(33))),
            Err(DecodeError::Invalid(
                "the pictures take more bytes than a client is sent"
            ))
        );
    }

    #[test]
    fn pictures_that_are_cut_short_are_an_error_everywhere_and_a_block_cannot_point_at_a_picture_that_is_not_there()
     {
        let bytes = pictured().encode();
        for length in (0..bytes.len()).step_by(7) {
            assert!(
                PackageData::decode(&bytes[..length]).is_err(),
                "cut at {length}"
            );
        }
        let mut lacking = pictured();
        lacking.tile_classes[0].pop();
        assert_eq!(
            PackageData::decode(&lacking.encode()),
            Err(DecodeError::Invalid(
                "a block has a picture that the package does not hold"
            ))
        );
        let mut fewer_sizes = pictured();
        fewer_sizes.tile_classes.pop();
        assert_eq!(
            PackageData::decode(&fewer_sizes.encode()),
            Err(DecodeError::Invalid(
                "a block has a picture that the package does not hold"
            ))
        );
    }

    #[test]
    fn a_package_survives_the_trip_exactly_with_and_without_its_optional_channels() {
        let mut bare = sample();
        bare.state_channel = None;
        bare.light_channel = None;
        for package in [sample(), bare] {
            assert_eq!(PackageData::decode(&package.encode()), Ok(package));
        }
    }

    #[test]
    fn the_table_has_a_block_for_each_entry_and_a_block_without_a_definition_is_unknown() {
        let package = sample();
        let table = package.block_table().unwrap();
        assert_eq!(table.block_count(), 4);
        assert!(table.shape(table.model_of(0, 0, 0)).is_empty());
        assert!(table.is_opaque_cube(table.model_of(1, 0, 0)));
        assert_eq!(table.color(1), [0.5; 3]);
        assert_eq!(table.state_count(2), 2);
        assert_eq!(table.color(3), block_models::MISSING_BLOCK_COLOR);
        let density = table.handle::<u32>(&DENSITY).unwrap();
        assert_eq!(table.get_of(density, 1, 0), 2500);
    }

    #[test]
    fn a_value_kept_on_the_server_is_in_the_table_and_not_in_the_bytes() {
        let plain = sample();
        let mut server = sample();
        server
            .server_only
            .insert(id("test_game:rock"), vec![(id("engine:density"), 19_000)]);
        // A block the package has no definition for, and one it does not list, have no use for a value.
        for other in ["gone_plugin:thing", "test_game:nothing"] {
            server
                .server_only
                .insert(id(other), vec![(id("engine:density"), 7)]);
        }
        let density = |package: &PackageData, block: u32| {
            let table = package.block_table().unwrap();
            table.get_of(table.handle::<u32>(&DENSITY).unwrap(), block, 0)
        };
        assert_eq!(
            density(&server, 1),
            19_000,
            "in the place of what the definition says"
        );
        assert_eq!(density(&server, 2), 1000, "its own block's alone");
        assert_eq!(
            density(&server, 3),
            1000,
            "an unknown block has the default"
        );
        // Not a byte of it is sent: a client is given what the definitions say.
        assert_eq!(server.encode(), plain.encode());
        let received = PackageData::decode(&server.encode()).unwrap();
        assert_eq!(received, plain);
        assert_eq!(density(&received, 1), 2500);
    }

    #[test]
    fn a_value_kept_on_the_server_is_checked_as_any_value_is() {
        let mut package = sample();
        package
            .server_only
            .insert(id("test_game:rock"), vec![(id("test_game:nothing"), 1)]);
        assert_eq!(
            package.block_table().unwrap_err(),
            PropertyError::Undeclared(id("test_game:nothing"))
        );
        package
            .server_only
            .insert(id("test_game:rock"), vec![(id("engine:density"), -1)]);
        assert!(matches!(
            package.block_table().unwrap_err(),
            PropertyError::OutOfRange { .. }
        ));
    }

    #[test]
    fn a_definition_that_sets_a_property_the_schema_lacks_is_an_error_when_the_table_is_built() {
        let mut package = sample();
        package.properties = PropertySchema::decode(&mut ByteReader::new(&[0])).unwrap();
        assert_eq!(
            package.block_table().unwrap_err(),
            PropertyError::Undeclared(id("engine:density"))
        );
    }

    #[test]
    fn the_view_channels_are_found_by_name_in_the_layout_whatever_order_it_has_them_in() {
        use voxel_grid::{ChannelDefinition, GridLayout};
        let layout = GridLayout::new(vec![
            ChannelDefinition::number(id("test_game:light"), 0),
            ChannelDefinition::number(id("test_game:state"), 0),
            ChannelDefinition::content(id("test_game:block"), 0, id("test_game:block")),
        ])
        .unwrap();
        let channels = sample().view_channels(&layout).unwrap();
        assert_eq!(
            (
                channels.blocks.get(),
                channels.states.map(|c| c.get()),
                channels.light.map(|c| c.get())
            ),
            (2, Some(1), Some(0))
        );
        let mut bare = sample();
        bare.state_channel = None;
        bare.light_channel = None;
        let channels = bare.view_channels(&layout).unwrap();
        assert_eq!((channels.states, channels.light), (None, None));
        let mut missing = sample();
        missing.state_channel = Some(id("test_game:nothing"));
        assert_eq!(
            missing.view_channels(&layout),
            Err(PackageError::NoChannel(id("test_game:nothing")))
        );
    }

    #[test]
    fn a_package_cut_short_anywhere_or_followed_by_more_is_an_error() {
        let bytes = sample().encode();
        for length in 0..bytes.len() {
            assert!(
                PackageData::decode(&bytes[..length]).is_err(),
                "cut at {length}"
            );
        }
        let mut longer = bytes;
        longer.push(0);
        assert_eq!(
            PackageData::decode(&longer),
            Err(DecodeError::TrailingBytes(1))
        );
    }

    #[test]
    fn two_blocks_with_one_identifier_are_refused() {
        let mut package = sample();
        package.blocks[2].0 = id("test_game:rock");
        assert_eq!(
            PackageData::decode(&package.encode()),
            Err(DecodeError::Invalid("two blocks have one identifier"))
        );
    }

    #[test]
    fn a_flag_that_is_not_0_or_1_is_refused() {
        let mut package = sample();
        package.blocks.truncate(1);
        package.state_channel = None;
        package.light_channel = None;
        let bytes = package.encode();
        // The block's flag is right after the schema, the registry kind, the count and the identifier.
        let mut prefix = ByteWriter::new();
        package.properties.encode(&mut prefix);
        prefix.write_identifier(&package.block_registry);
        prefix.write_varint(1);
        prefix.write_identifier(&package.blocks[0].0);
        let flag_at = prefix.into_bytes().len();
        assert_eq!(bytes[flag_at], 1, "the control: this is the flag");
        let mut damaged = bytes;
        damaged[flag_at] = 2;
        assert_eq!(
            PackageData::decode(&damaged),
            Err(DecodeError::Invalid("a block's flag is neither 0 nor 1"))
        );
    }

    proptest! {
        #[test]
        fn bytes_that_are_not_a_package_are_an_error_never_a_panic_and_those_that_are_have_one_spelling(
            bytes in prop::collection::vec(any::<u8>(), 0..120)
        ) {
            if let Ok(package) = PackageData::decode(&bytes) {
                prop_assert_eq!(package.encode(), bytes);
            }
        }
    }
}
