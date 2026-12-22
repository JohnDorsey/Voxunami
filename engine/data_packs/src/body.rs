//! A body file: one body of a pack, named by the file. A body is a thing in a level of the world with ground of its own that a family of terrain generators
//! makes: a planet. (`docs/specs/rails-and-recipes-spec.md`, section 3.3.)

use std::sync::Arc;

use ephemeris::Ephemeris;
use namespaced_id::NamespacedId;
use serde_json::{Map, Value};

use crate::error::PackErrors;
use crate::family::{FamilyData, FamilyParameters};
use crate::series::read_series;
use crate::walk::{Path, Walk, quoted};

const KEYS: [&str; 9] = [
    "level",
    "position",
    "terrain",
    "extent_bricks",
    "mass",
    "surface_gravity",
    "atmosphere_radius",
    "rail",
    "far_look",
];
const FAR_LOOK_KEYS: [&str; 2] = ["color", "shines"];
const TERRAIN_KEYS: [&str; 2] = ["family", "parameters"];
const RAIL_KEYS: [&str; 3] = ["spin", "orbit", "series"];
const SPIN_KEYS: [&str; 4] = ["axis", "period", "angle", "precession"];
const PRECESSION_KEYS: [&str; 2] = ["axis", "period"];
const ORBIT_KEYS: [&str; 8] = [
    "around",
    "normal",
    "radius",
    "eccentricity",
    "ratio",
    "periapsis",
    "period",
    "phase",
];

/// The farthest a body may be from the origin of its level along an axis, in voxels.
pub const POSITION_LIMIT: f64 = 1.0e15;
/// The smallest `ratio` (1 - eccentricity) of an orbit, 2^-64: the rail keeps the ratio in 126 bits, and a number of this size or more is kept exactly
/// (`world_storage::rail::SMALLEST_RATIO` is the same number; a test of the game shell, which knows both crates, keeps them one).
pub const SMALLEST_ORBIT_RATIO: f64 = 1.0 / ((1u128 << 64) as f64);
/// The most bricks either way of its centre that the ground of a body may reach: 100 million, 3.2 billion voxels, three times the greatest radius of a planet (a billion; the Sun's is 700 million, 22
/// million bricks, and it was a million bricks, 32 million voxels, which no planet of the real sizes fits in).
pub const GREATEST_EXTENT_BRICKS: i64 = 100_000_000;
/// The most a body may weigh, in kilograms: a bound on what content can ask for (some 170 million suns), far inside what an `f64` ship mass and a rail's period can hold.
pub const GREATEST_MASS: f64 = f32::MAX as f64;

/// How heavy a body is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Weight {
    /// In kilograms.
    Mass(f64),
    /// As heavy as it must be to pull this hard at its surface, in metres a second a second (the game's pull and the body's radius say how heavy that is).
    SurfaceGravity(f64),
}

/// How a body is seen from too far off for its ground to be drawn: a ball of one colour in the sky.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BodyLook {
    /// Its colour, as sRGB.
    pub color: [u8; 3],
    /// Whether it shines by itself, as a star does: it is drawn as bright as its colour from every side, and lights the others.
    pub shines: bool,
}

impl Default for BodyLook {
    /// A plain grey body that does not shine.
    fn default() -> Self {
        Self {
            color: [180; 3],
            shines: false,
        }
    }
}

/// A steady turn about an axis, as a file says it: seconds and degrees, the axis as written (any direction).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpinData {
    pub axis: [f64; 3],
    pub period: f64,
    pub angle_degrees: f64,
    /// The slow turn of the axis itself, if it has one.
    pub precession: Option<PrecessionData>,
}

/// The slow turn of a spin's axis about another direction, as a file says it: the direction (any length) and the seconds to go once round it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrecessionData {
    pub axis: [f64; 3],
    pub period: f64,
}

/// What an orbit goes round: a point of the level, or another body of the world (by name; that it is there and was made before is for the world to say).
#[derive(Clone, Debug, PartialEq)]
pub enum Around {
    Point([f64; 3]),
    Body(NamespacedId),
}

/// A circle or an ellipse gone round at a steady rate, as a file says it.
#[derive(Clone, Debug, PartialEq)]
pub struct OrbitData {
    pub around: Around,
    pub normal: [f64; 3],
    /// The radius of a circle, the semi-major axis of an ellipse.
    pub radius: f64,
    /// 1 - eccentricity: 1.0 (a circle) if the file says neither the eccentricity nor the ratio.
    pub ratio: f64,
    /// Where the nearest point is, from where a circle starts.
    pub periapsis_degrees: f64,
    /// Seconds to go once round (negative the other way); left out, it is for the mass of what it goes round to say.
    pub period: Option<f64>,
    pub phase_degrees: f64,
}

/// How a body moves (`docs/specs/rails-and-recipes-spec.md`, section 3.4).
#[derive(Clone, Debug, PartialEq)]
pub struct BodyRail {
    pub spin: Option<SpinData>,
    pub orbit: Option<OrbitData>,
    /// The computed series that says where the body is, in place of the ellipse of `orbit`, which still says how large its path is and how long it takes (only with an orbit).
    pub series: Option<Arc<Ephemeris>>,
}

/// A body as a file describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    /// The level it is in.
    pub level: NamespacedId,
    /// Where its centre is in the level, in voxels.
    pub position: [f64; 3],
    /// The family that makes its ground, and the parameters as the file gave them (read again, for the world it is made in, by [`read_family_parameters`]).
    pub family: NamespacedId,
    pub parameters: Value,
    /// How many bricks either way of its centre its ground reaches.
    pub extent_bricks: u32,
    pub weight: Weight,
    /// How far from its middle its air reaches, in voxels, or nothing (0) for a body with none.
    pub atmosphere_radius: f64,
    /// How it moves, if it does (a body with an orbit has its place from it, and the position above is where it stands only if it does not).
    pub rail: Option<BodyRail>,
    /// How it is seen from far off.
    pub far_look: BodyLook,
}

/// What a body needs to know about the game it is for.
#[derive(Clone, Copy, Debug)]
pub struct BodyContext<'a> {
    pub families: &'a [(NamespacedId, Arc<dyn FamilyData>)],
    /// The levels a new world of the game has.
    pub levels: &'a [NamespacedId],
}

impl BodyContext<'_> {
    /// For a game that has no bodies.
    pub const NONE: BodyContext<'static> = BodyContext {
        families: &[],
        levels: &[],
    };
}

/// What a game says about its worlds so that packs can put bodies in them, in a form a game can keep: the families of generators whose parameters a body file
/// may write, and the levels a new world has.
#[derive(Clone, Debug, Default)]
pub struct BodySupport {
    pub families: Vec<(NamespacedId, Arc<dyn FamilyData>)>,
    pub levels: Vec<NamespacedId>,
}

impl BodySupport {
    pub fn context(&self) -> BodyContext<'_> {
        BodyContext {
            families: &self.families,
            levels: &self.levels,
        }
    }
}

/// The body a file describes: its identifier is the pack's name and the file's, such as `my_pack:moon` for `my_pack/bodies/moon.json`.
pub fn read_body(
    file: &str,
    pack: &str,
    name: &str,
    text: &str,
    context: &BodyContext<'_>,
) -> Result<(NamespacedId, Body), PackErrors> {
    let (mut walk, value) = Walk::parse(file, text)?;
    let root = Path::root();
    let identifier = body_identifier(&mut walk, pack, name, &root);
    let body = read_definition(&mut walk, &value, &root, context);
    match (identifier, body) {
        (Some(identifier), Some(body)) => walk.finish((identifier, body)),
        _ => Err(walk
            .finish(())
            .expect_err("a problem was found, or both parts would be there")),
    }
}

/// The parameters of a body, read by its family for a world with this seed. A message for whoever runs the server if the family is not loaded or finds a
/// problem (a body that was read has none, but the family may be another this time).
pub fn read_family_parameters(
    families: &[(NamespacedId, Arc<dyn FamilyData>)],
    body: &Body,
    world_seed: u64,
) -> Result<FamilyParameters, String> {
    let (_, family) = families
        .iter()
        .find(|(name, _)| *name == body.family)
        .ok_or_else(|| format!("no family {} is loaded", body.family))?;
    family
        .read(&body.parameters, world_seed)
        .map_err(|problems| {
            problems
                .iter()
                .map(|problem| format!("{}: {}", problem.path, problem.message))
                .collect::<Vec<_>>()
                .join("; ")
        })
}

fn body_identifier(walk: &mut Walk, pack: &str, name: &str, path: &Path) -> Option<NamespacedId> {
    match NamespacedId::new(pack, name) {
        Ok(identifier) => Some(identifier),
        Err(error) => {
            walk.fail(
                path,
                format!("the file name \"{name}\" is not a body name: {error}"),
            );
            None
        }
    }
}

fn read_definition(
    walk: &mut Walk,
    value: &Value,
    path: &Path,
    context: &BodyContext<'_>,
) -> Option<Body> {
    let object = walk.object(value, path, &KEYS)?;
    let level = walk
        .require(object, "level", path)
        .and_then(|level| read_level(walk, level, &path.key("level"), context.levels));
    let position = match object.get("position") {
        Some(position) => read_position(walk, position, &path.key("position")),
        None => Some([0.0; 3]),
    };
    let terrain = walk
        .require(object, "terrain", path)
        .and_then(|terrain| read_terrain(walk, terrain, &path.key("terrain"), context.families));
    let extent_bricks = walk
        .require(object, "extent_bricks", path)
        .and_then(|extent| {
            walk.integer(
                extent,
                &path.key("extent_bricks"),
                1,
                GREATEST_EXTENT_BRICKS,
            )
        })
        .map(|extent| extent as u32);
    let weight = read_weight(walk, object, path);
    let atmosphere_radius = match object.get("atmosphere_radius") {
        Some(radius) => walk.positive_number(radius, &path.key("atmosphere_radius")),
        None => Some(0.0),
    };
    let rail = match object.get("rail") {
        Some(rail) => read_rail(walk, rail, &path.key("rail")).map(Some),
        None => Some(None),
    };
    if object.contains_key("position")
        && rail
            .as_ref()
            .is_some_and(|rail| rail.as_ref().is_some_and(|rail| rail.orbit.is_some()))
    {
        walk.fail(
            &path.key("position"),
            "a body that goes round has its place from its orbit",
        );
    }
    let far_look = match object.get("far_look") {
        Some(look) => read_far_look(walk, look, &path.key("far_look")),
        None => Some(BodyLook::default()),
    };
    let (family, parameters) = terrain?;
    Some(Body {
        level: level?,
        position: position?,
        family,
        parameters,
        extent_bricks: extent_bricks?,
        weight: weight?,
        atmosphere_radius: atmosphere_radius?,
        rail: rail?,
        far_look: far_look?,
    })
}

fn read_far_look(walk: &mut Walk, value: &Value, path: &Path) -> Option<BodyLook> {
    let object = walk.object(value, path, &FAR_LOOK_KEYS)?;
    let plain = BodyLook::default();
    let color = match object.get("color") {
        Some(color) => read_color(walk, color, &path.key("color")),
        None => Some(plain.color),
    };
    let shines = match object.get("shines") {
        Some(shines) => walk.boolean(shines, &path.key("shines")),
        None => Some(plain.shines),
    };
    Some(BodyLook {
        color: color?,
        shines: shines?,
    })
}

/// Red, green and blue, each from 0 to 255.
fn read_color(walk: &mut Walk, value: &Value, path: &Path) -> Option<[u8; 3]> {
    let parts = walk.array(value, path)?;
    if parts.len() != 3 {
        walk.fail(
            path,
            "a colour is three numbers: red, green and blue".to_owned(),
        );
        return None;
    }
    let mut color = [0; 3];
    let mut good = true;
    for (index, (part, byte)) in parts.iter().zip(&mut color).enumerate() {
        match walk.integer(part, &path.index(index), 0, 255) {
            Some(number) => *byte = number as u8,
            None => good = false,
        }
    }
    good.then_some(color)
}

fn read_level(
    walk: &mut Walk,
    value: &Value,
    path: &Path,
    levels: &[NamespacedId],
) -> Option<NamespacedId> {
    let text = walk.string(value, path)?;
    let level: NamespacedId = match text.parse() {
        Ok(level) => level,
        Err(error) => {
            walk.fail(path, format!("\"{text}\" is not a level name: {error}"));
            return None;
        }
    };
    if !levels.contains(&level) {
        let names: Vec<&str> = levels.iter().map(NamespacedId::as_str).collect();
        walk.fail(
            path,
            format!(
                "the game has no level \"{text}\"; its levels are {}",
                quoted(&names)
            ),
        );
        return None;
    }
    Some(level)
}

fn read_position(walk: &mut Walk, value: &Value, path: &Path) -> Option<[f64; 3]> {
    let list = walk.array(value, path)?;
    if list.len() != 3 {
        walk.fail(
            path,
            format!("a position is 3 numbers (x, y, z), found {}", list.len()),
        );
        return None;
    }
    let mut position = [0.0; 3];
    let mut good = true;
    for (index, (slot, component)) in position.iter_mut().zip(list).enumerate() {
        let at = path.index(index);
        match walk.number(component, &at) {
            Some(number) if number.abs() <= POSITION_LIMIT => *slot = number,
            Some(_) => {
                walk.fail(
                    &at,
                    format!(
                        "{} is outside -{POSITION_LIMIT:.0} to {POSITION_LIMIT:.0}",
                        component
                    ),
                );
                good = false;
            }
            None => good = false,
        }
    }
    good.then_some(position)
}

/// `{ "family": ..., "parameters": ... }`: the family, which must be loaded, and its parameters, which it reads.
fn read_terrain(
    walk: &mut Walk,
    value: &Value,
    path: &Path,
    families: &[(NamespacedId, Arc<dyn FamilyData>)],
) -> Option<(NamespacedId, Value)> {
    let object = walk.object(value, path, &TERRAIN_KEYS)?;
    let family_path = path.key("family");
    let family = walk
        .require(object, "family", path)
        .and_then(|family| read_family(walk, family, &family_path, families));
    let parameters_path = path.key("parameters");
    let parameters = walk.require(object, "parameters", path);
    if let (Some((_, data)), Some(parameters)) = (&family, parameters)
        && let Err(problems) = data.read(parameters, 0)
    {
        for problem in problems {
            walk.fail(&parameters_path.appended(&problem.path), problem.message);
        }
        return None;
    }
    let (name, _) = family?;
    Some((name, parameters?.clone()))
}

fn read_family(
    walk: &mut Walk,
    value: &Value,
    path: &Path,
    families: &[(NamespacedId, Arc<dyn FamilyData>)],
) -> Option<(NamespacedId, Arc<dyn FamilyData>)> {
    let text = walk.string(value, path)?;
    let name: NamespacedId = match text.parse() {
        Ok(name) => name,
        Err(error) => {
            walk.fail(path, format!("\"{text}\" is not a family name: {error}"));
            return None;
        }
    };
    match families.iter().find(|(known, _)| *known == name) {
        Some((_, data)) => Some((name, Arc::clone(data))),
        None => {
            let names: Vec<&str> = families.iter().map(|(known, _)| known.as_str()).collect();
            walk.fail(
                path,
                format!(
                    "no family \"{text}\" is loaded; the families are {}",
                    quoted(&names)
                ),
            );
            None
        }
    }
}

fn read_rail(walk: &mut Walk, value: &Value, path: &Path) -> Option<BodyRail> {
    let object = walk.object(value, path, &RAIL_KEYS)?;
    if object.is_empty() {
        walk.fail(path, "a rail has a spin, an orbit or both");
        return None;
    }
    let spin = match object.get("spin") {
        Some(spin) => read_spin(walk, spin, &path.key("spin")).map(Some),
        None => Some(None),
    };
    let orbit = match object.get("orbit") {
        Some(orbit) => read_orbit(walk, orbit, &path.key("orbit")).map(Some),
        None => Some(None),
    };
    let series = match object.get("series") {
        Some(series) => {
            let series_path = path.key("series");
            if !object.contains_key("orbit") {
                walk.fail(
                    &series_path,
                    "a series says where a body that goes round is: give its orbit too, which says how large its path is and how long it takes",
                );
            }
            read_series(walk, series, &series_path).map(|series| Some(Arc::new(series)))
        }
        None => Some(None),
    };
    Some(BodyRail {
        spin: spin?,
        orbit: orbit?,
        series: series?,
    })
}

fn read_spin(walk: &mut Walk, value: &Value, path: &Path) -> Option<SpinData> {
    let object = walk.object(value, path, &SPIN_KEYS)?;
    let axis = walk
        .require(object, "axis", path)
        .and_then(|axis| walk.direction(axis, &path.key("axis")));
    let period = walk
        .require(object, "period", path)
        .and_then(|period| walk.period(period, &path.key("period")));
    let angle = match object.get("angle") {
        Some(angle) => walk.number(angle, &path.key("angle")),
        None => Some(0.0),
    };
    let precession = match object.get("precession") {
        Some(precession) => read_precession(walk, precession, &path.key("precession")).map(Some),
        None => Some(None),
    };
    Some(SpinData {
        axis: axis?,
        period: period?,
        angle_degrees: angle?,
        precession: precession?,
    })
}

fn read_precession(walk: &mut Walk, value: &Value, path: &Path) -> Option<PrecessionData> {
    let object = walk.object(value, path, &PRECESSION_KEYS)?;
    let axis = walk
        .require(object, "axis", path)
        .and_then(|axis| walk.direction(axis, &path.key("axis")));
    let period = walk
        .require(object, "period", path)
        .and_then(|period| walk.period(period, &path.key("period")));
    Some(PrecessionData {
        axis: axis?,
        period: period?,
    })
}

fn read_orbit(walk: &mut Walk, value: &Value, path: &Path) -> Option<OrbitData> {
    let object = walk.object(value, path, &ORBIT_KEYS)?;
    let around = walk
        .require(object, "around", path)
        .and_then(|around| read_around(walk, around, &path.key("around")));
    let normal = match object.get("normal") {
        Some(normal) => walk.direction(normal, &path.key("normal")),
        None => Some([0.0, 1.0, 0.0]),
    };
    let radius_path = path.key("radius");
    let radius = walk.require(object, "radius", path).and_then(|radius| {
        let number = walk.positive_number(radius, &radius_path)?;
        if number > POSITION_LIMIT {
            walk.fail(
                &radius_path,
                format!("{radius} is more than {POSITION_LIMIT:.0} voxels"),
            );
            return None;
        }
        Some(number)
    });
    let ratio = read_ratio(walk, object, path);
    let periapsis = match object.get("periapsis") {
        Some(periapsis) => walk.number(periapsis, &path.key("periapsis")),
        None => Some(0.0),
    };
    let period = match object.get("period") {
        Some(period) => walk.period(period, &path.key("period")).map(Some),
        None => Some(None),
    };
    let phase = match object.get("phase") {
        Some(phase) => walk.number(phase, &path.key("phase")),
        None => Some(0.0),
    };
    Some(OrbitData {
        around: around?,
        normal: normal?,
        radius: radius?,
        ratio: ratio?,
        periapsis_degrees: periapsis?,
        period: period?,
        phase_degrees: phase?,
    })
}

/// How long and thin an orbit is, as 1 - eccentricity: from `ratio`, or from `eccentricity` (the familiar number, from 0 up to but not including 1), or 1.0, a circle,
/// if neither is said.
fn read_ratio(
    walk: &mut Walk,
    object: &serde_json::Map<String, Value>,
    path: &Path,
) -> Option<f64> {
    match (object.get("eccentricity"), object.get("ratio")) {
        (Some(_), Some(_)) => {
            walk.fail(
                path,
                "an orbit has an \"eccentricity\" or a \"ratio\" (1 - eccentricity), not both",
            );
            None
        }
        (Some(eccentricity), None) => {
            let eccentricity_path = path.key("eccentricity");
            let number = walk.number(eccentricity, &eccentricity_path)?;
            if (0.0..1.0).contains(&number) {
                return Some(1.0 - number);
            }
            walk.fail(
                &eccentricity_path,
                format!(
                    "an eccentricity is from 0 up to but not including 1, found {eccentricity}; for one nearer to 1 than 1e-16, give the \"ratio\" (1 - eccentricity) instead"
                ),
            );
            None
        }
        (None, Some(ratio)) => {
            let ratio_path = path.key("ratio");
            let number = walk.number(ratio, &ratio_path)?;
            if (SMALLEST_ORBIT_RATIO..=1.0).contains(&number) {
                return Some(number);
            }
            walk.fail(
                &ratio_path,
                format!(
                    "a ratio (1 - eccentricity) is from {SMALLEST_ORBIT_RATIO:e} up to 1, found {ratio}"
                ),
            );
            None
        }
        (None, None) => Some(1.0),
    }
}

fn read_around(walk: &mut Walk, value: &Value, path: &Path) -> Option<Around> {
    match value {
        Value::String(text) => match text.parse::<NamespacedId>() {
            Ok(name) => Some(Around::Body(name)),
            Err(error) => {
                walk.fail(path, format!("\"{text}\" is not a body name: {error}"));
                None
            }
        },
        Value::Array(list) if list.len() == 3 => {
            let mut point = [0.0; 3];
            let mut good = true;
            for (index, (slot, component)) in point.iter_mut().zip(list).enumerate() {
                match walk.number(component, &path.index(index)) {
                    Some(number) => *slot = number,
                    None => good = false,
                }
            }
            good.then_some(Around::Point(point))
        }
        other => {
            let found = match other {
                Value::Array(list) => format!("a list of {}", list.len()),
                other => crate::walk::kind_of(other).to_owned(),
            };
            walk.fail(
                path,
                format!(
                    "a centre is a body (\"my_pack:star\") or a point of the level (3 numbers), found {found}"
                ),
            );
            None
        }
    }
}

const WEIGHT_MESSAGE: &str = "give how heavy it is as \"mass\" (kilograms) or as \"surface_gravity\" (metres a second a second), one of them";

fn read_weight(walk: &mut Walk, object: &Map<String, Value>, path: &Path) -> Option<Weight> {
    match (object.get("mass"), object.get("surface_gravity")) {
        (Some(mass), None) => {
            let at = path.key("mass");
            let number = walk.positive_number(mass, &at)?;
            if number > GREATEST_MASS {
                walk.fail(
                    &at,
                    format!("{mass} is more than a body can weigh (3.4e38 kilograms)"),
                );
                return None;
            }
            Some(Weight::Mass(number))
        }
        (None, Some(gravity)) => walk
            .positive_number(gravity, &path.key("surface_gravity"))
            .map(Weight::SurfaceGravity),
        _ => {
            walk.fail(path, WEIGHT_MESSAGE);
            None
        }
    }
}
