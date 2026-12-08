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
  --language CODE         in this language, as far as the packs have words for it";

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
}

fn asked(arguments: impl IntoIterator<Item = String>) -> Result<Option<Asked>, String> {
    let wrong = |what: String| format!("{what}\n\n{USAGE}");
    let mut arguments = arguments.into_iter();
    let mut words = Vec::new();
    let (mut packs, mut values, mut language, mut size) = (None, None, None, (1280, 720));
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

/// The picture of the screen `name` of this content: RGBA, rows from the top.
fn picture<C: GameContent>(
    content: &C,
    name: &str,
    size: (u32, u32),
    given: BTreeMap<String, Data>,
    language: Option<&str>,
) -> Result<Vec<u8>, String> {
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
    let mut screen = file
        .screen
        .filled(&values)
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
    let layout = ui::layout(
        std::slice::from_ref(&drawn),
        (size.0 as i32, size.1 as i32),
        ui::scale_for_height(size.1),
        None,
    );
    Ok(painted(size, &ui::paint(&layout)))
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
    let pixels = picture(
        &content,
        &asked.screen,
        asked.size,
        given,
        asked.language.as_deref(),
    )?;
    write_png(&asked.file, asked.size.0, asked.size.1, &pixels)?;
    println!("wrote {}", asked.file.display());
    Ok(())
}
