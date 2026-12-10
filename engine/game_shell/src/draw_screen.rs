//! `draw-screen`: a picture of one screen file as a window would draw it, filled with the game's samples of its live
//! values, with no world, window or graphics card (`docs/specs/pack-screens-spec.md`, section 7). For people who write
//! screens.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ui::{Data, Rect};

use crate::definition::{GameContent, GameDefinition};
use crate::headless::write_png;
use crate::packs::content_with_packs;

const USAGE: &str = "Draw a screen of a game or its packs into a picture.

Usage: voxunami draw-screen GAME SCREEN FILE.png [options]
  SCREEN is a screen's name, such as voxunami_cave:inventory (a name there is not lists the ones there are).
  --packs DIRECTORY       load the data packs in this folder first
  --size WIDTHxHEIGHT     the size of the picture (default 1280x720)
  --values FILE           a JSON file of the values to give the screen, by name, over the samples of the live ones
  --language CODE         in this language, as far as the packs have words for it
  --inspect               outline every part, and say for each where in the file it was written and where it landed";

/// What the picture is behind the screen.
const BEHIND: [u8; 4] = [64, 68, 80, 255];
/// The largest picture that is made, each way.
const MOST_PIXELS: u32 = 8192;

struct Asked {
    screen: String,
    file: PathBuf,
    packs: Option<PathBuf>,
    size: (u32, u32),
    values: Option<PathBuf>,
    language: Option<String>,
    inspect: bool,
}

fn asked(arguments: impl IntoIterator<Item = String>) -> Result<Option<Asked>, String> {
    let wrong = |what: String| format!("{what}\n\n{USAGE}");
    let mut arguments = arguments.into_iter();
    let mut words = Vec::new();
    let (mut packs, mut values, mut language, mut size) = (None, None, None, (1280, 720));
    let mut inspect = false;
    while let Some(argument) = arguments.next() {
        let mut value = || {
            arguments
                .next()
                .ok_or_else(|| wrong(format!("{argument} needs a value")))
        };
        match argument.as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(None);
            }
            "--packs" => packs = Some(PathBuf::from(value()?)),
            "--values" => values = Some(PathBuf::from(value()?)),
            "--language" => language = Some(value()?),
            "--inspect" => inspect = true,
            "--size" => {
                let given = value()?;
                size = given
                    .split_once('x')
                    .and_then(|(width, height)| Some((width.parse().ok()?, height.parse().ok()?)))
                    .filter(|(width, height)| {
                        (1..=MOST_PIXELS).contains(width) && (1..=MOST_PIXELS).contains(height)
                    })
                    .ok_or_else(|| {
                        wrong(format!("--size is WIDTHxHEIGHT, as 640x360, not {given:?}"))
                    })?;
            }
            other if other.starts_with('-') => {
                return Err(wrong(format!("there is no option {other}")));
            }
            _ => words.push(argument),
        }
    }
    let [screen, file] = <[String; 2]>::try_from(words)
        .map_err(|_| wrong("give the screen and the file to write".to_owned()))?;
    Ok(Some(Asked {
        screen,
        file: PathBuf::from(file),
        packs,
        size,
        values,
        language,
        inspect,
    }))
}

/// The rectangles over a plain background, each blended by its alpha.
fn painted(size: (u32, u32), rectangles: &[ui::Painted]) -> Vec<u8> {
    let (width, height) = (size.0 as i32, size.1 as i32);
    let mut pixels = BEHIND.repeat(size.0 as usize * size.1 as usize);
    for ui::Painted { area, color } in rectangles {
        let Rect {
            x,
            y,
            width: across,
            height: down,
        } = *area;
        for row in y.max(0)..y.saturating_add(down).min(height) {
            for column in x.max(0)..x.saturating_add(across).min(width) {
                let at = (row * width + column) as usize * 4;
                let alpha = u32::from(color[3]);
                for channel in 0..3 {
                    let under = u32::from(pixels[at + channel]);
                    let over = u32::from(color[channel]);
                    pixels[at + channel] =
                        ((over * alpha + under * (255 - alpha) + 127) / 255) as u8;
                }
            }
        }
    }
    pixels
}

/// The colours the outlines of nested parts go through, outermost first.
const OUTLINES: [[u8; 4]; 4] = [
    [255, 220, 0, 255],
    [0, 220, 255, 255],
    [255, 90, 220, 255],
    [120, 255, 90, 255],
];

/// One line for each part of a laid-out screen, a panel before what is in it: where in its file it was written, and where
/// it landed (a text broken into lines is one part).
fn parts_told(layout: &ui::Layout, trace: &ui::Trace) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut told = Vec::new();
    for part in &layout.areas {
        if !seen.insert(part.path.clone()) {
            continue;
        }
        let (Some(traced), Some(area)) =
            (trace.at(&part.path), layout.area_of(part.ui, &part.path))
        else {
            continue;
        };
        told.push(format!(
            "{}  at {},{} {}x{}",
            crate::screen::said(&traced.origin),
            area.x,
            area.y,
            area.width,
            area.height
        ));
    }
    told
}

/// An outline just inside each part, nested parts in other colours.
fn outlines(layout: &ui::Layout, scale: i32) -> Vec<ui::Draw> {
    let mut seen = std::collections::BTreeSet::new();
    let mut draws = Vec::new();
    for part in &layout.areas {
        if !seen.insert(part.path.clone()) {
            continue;
        }
        let Some(area) = layout.area_of(part.ui, &part.path) else {
            continue;
        };
        let color = OUTLINES[part.path.len() % OUTLINES.len()];
        let thickness = scale.max(1);
        let bar = |x: i32, y: i32, width: i32, height: i32| ui::Draw::Rect {
            area: Rect {
                x,
                y,
                width,
                height,
            },
            color,
        };
        draws.extend([
            bar(area.x, area.y, area.width, thickness),
            bar(
                area.x,
                area.y + area.height - thickness,
                area.width,
                thickness,
            ),
            bar(area.x, area.y, thickness, area.height),
            bar(
                area.x + area.width - thickness,
                area.y,
                thickness,
                area.height,
            ),
        ]);
    }
    draws
}

/// The picture of the screen `name` of this content: RGBA, rows from the top. With `inspect`, every part is outlined and
/// the lines that say where each was written are given too.
fn picture<C: GameContent>(
    content: &C,
    name: &str,
    size: (u32, u32),
    given: BTreeMap<String, Data>,
    language: Option<&str>,
    inspect: bool,
) -> Result<(Vec<u8>, Vec<String>), String> {
    let package = content.package_data();
    let interface = data_packs::read_interface(&package.interface)?;
    let file = name
        .parse()
        .ok()
        .and_then(|id| interface.screens.get(&id))
        .ok_or_else(|| {
            let there: Vec<&str> = interface.screens.keys().map(|id| id.as_str()).collect();
            format!(
                "there is no screen {name:?}; there are: {}",
                if there.is_empty() {
                    "none".to_owned()
                } else {
                    there.join(", ")
                }
            )
        })?;
    let mut values = data_packs::samples(&content.live_values());
    values.extend(given);
    let (mut screen, trace) = file
        .screen
        .filled_traced(&values)
        .map_err(|error| format!("{name} cannot be filled: {error}"))?;
    if let Some(words) = language.and_then(|language| interface.languages.get(language)) {
        screen = screen.translated(words);
    }
    let mut next = 0;
    let drawn = screen.drawn(
        &interface.styles,
        &|block| package.swatch_color(block),
        &mut |_| {
            next += 1;
            next
        },
    );
    let scale = ui::scale_for_height(size.1);
    let mut layout = ui::layout(
        std::slice::from_ref(&drawn),
        (size.0 as i32, size.1 as i32),
        scale,
        None,
    );
    let told = if inspect {
        let told = parts_told(&layout, &trace);
        let over = outlines(&layout, scale);
        layout.draws.extend(over);
        told
    } else {
        Vec::new()
    };
    Ok((painted(size, &ui::paint(&layout)), told))
}

/// Runs `draw-screen` for game `G`. `arguments` are the command line after the game's name.
pub fn run_draw_screen<G: GameDefinition>(
    arguments: impl IntoIterator<Item = String>,
) -> Result<(), String> {
    let Some(asked) = asked(arguments)? else {
        return Ok(());
    };
    let content = content_with_packs::<G>(asked.packs.as_deref())?;
    let given = match &asked.values {
        None => BTreeMap::new(),
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
            data_packs::values_from_json(&text)
                .map_err(|error| format!("{}: {error}", path.display()))?
        }
    };
    let (pixels, told) = picture(
        &content,
        &asked.screen,
        asked.size,
        given,
        asked.language.as_deref(),
        asked.inspect,
    )?;
    write_png(&asked.file, asked.size.0, asked.size.1, &pixels)?;
    for line in told {
        println!("{line}");
    }
    println!("wrote {}", asked.file.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use ui::{Draw, Screen, Styles};

    use super::*;

    fn text(words: &str) -> Data {
        Data::Text(words.to_owned())
    }

    fn part(kind: &str, entries: &[(&str, Data)]) -> Data {
        let mut all = vec![("type".to_owned(), text(kind))];
        all.extend(
            entries
                .iter()
                .map(|(key, value)| ((*key).to_owned(), value.clone())),
        );
        Data::Map(all)
    }

    /// A screen of a label, and a panel with a repeat of labels over a list of two.
    fn laid() -> (ui::Layout, ui::Trace) {
        let label = |words: &str| part("label", &[("text", text(words))]);
        let screen = Screen::read(&part(
            "screen",
            &[(
                "children",
                Data::List(vec![
                    label("first"),
                    part(
                        "panel",
                        &[(
                            "children",
                            Data::List(vec![part(
                                "each",
                                &[
                                    ("list", Data::Map(vec![("value".to_owned(), text("rows"))])),
                                    ("as", text("row")),
                                    ("children", Data::List(vec![label("x")])),
                                ],
                            )]),
                        )],
                    ),
                ]),
            )],
        ))
        .unwrap();
        let values = BTreeMap::from([(
            "rows".to_owned(),
            Data::List(vec![Data::Integer(1), Data::Integer(2)]),
        )]);
        let (filled, trace) = screen.filled_traced(&values).unwrap();
        let drawn = filled.drawn(&Styles::default(), &|_| ui::Color::BLACK, &mut |_| 0);
        (
            ui::layout(std::slice::from_ref(&drawn), (640, 360), 1, None),
            trace,
        )
    }

    #[test]
    fn every_part_is_told_once_with_its_place_in_the_file_and_where_it_landed() {
        let (layout, trace) = laid();
        let told = parts_told(&layout, &trace);
        let places: Vec<&str> = told
            .iter()
            .map(|line| line.split("  at ").next().unwrap())
            .collect();
        assert_eq!(
            places,
            [
                "(the screen itself)",
                "children[0]",
                "children[1]",
                "children[1].children[0].children[0] (row 0)",
                "children[1].children[0].children[0] (row 1)",
            ]
        );
        // and where: the line is the part's area
        let first = layout.area_of(0, &[0]).unwrap();
        assert_eq!(
            told[1],
            format!(
                "children[0]  at {},{} {}x{}",
                first.x, first.y, first.width, first.height
            )
        );
    }

    #[test]
    fn every_part_is_outlined_in_a_colour_for_how_deep_it_is() {
        let (layout, _) = laid();
        let draws = outlines(&layout, 1);
        let colors: Vec<[u8; 4]> = draws
            .iter()
            .step_by(4)
            .map(|draw| match draw {
                Draw::Rect { color, .. } => *color,
                Draw::Text { .. } => panic!("an outline is rectangles"),
            })
            .collect();
        // the screen, then a label and a panel inside it, then two labels inside the panel
        assert_eq!(draws.len(), 5 * 4);
        assert_eq!(
            colors,
            [
                OUTLINES[0],
                OUTLINES[1],
                OUTLINES[1],
                OUTLINES[2],
                OUTLINES[2]
            ]
        );
    }
}
