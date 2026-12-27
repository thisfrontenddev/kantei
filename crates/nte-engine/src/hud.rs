//! Whether the game is drawing its own interface.
//!
//! The game hides its whole interface during an ultimate's cinematic, in
//! cutscenes and behind full-screen menus. The overlay hides with it, and
//! for that the app looks at one fixed element of the interface from the
//! outside: the white chat bubble in the bottom-left corner, which is
//! there in the open world and in instances alike.
//!
//! The bubble is a white rounded shape with three see-through dots. It
//! counts as shown when its body is white at eight points and either the
//! dots or the surroundings are clearly darker. A white flash, a dark
//! scene or a cinematic frame does not look like that.
//!
//! Positions were measured on recordings at 2560×1440 and are scaled by
//! the height of the game's picture, measured from its bottom-left corner.
//!
//! The login menu and the loading screens have no bubble, so the interface
//! counts as shown only from the first time the bubble is found at the
//! current size: the overlay stays away until the game proper is on
//! screen. Where the interface is laid out differently the bubble is never
//! found, and the overlay then only shows while Alt is held.
//!
//! [`HudWatch::gone`] is the narrower fact: the interface was there and is
//! not now, which during a fight is a cinematic or a full-screen menu.

use nte_capture::window::ScreenRect;

/// The height the positions below were measured at.
const REFERENCE_HEIGHT: f64 = 1440.0;
/// The area looked at, in reference pixels: its left edge, how far its top
/// is above the bottom of the picture, and its size.
const AREA_LEFT: f64 = 30.0;
const AREA_ABOVE_BOTTOM: f64 = 118.0;
const AREA_WIDTH: f64 = 80.0;
const AREA_HEIGHT: f64 = 56.0;

/// Points of the bubble's white body, in reference pixels from the area's
/// top-left corner.
const BODY: [(f64, f64); 8] = [
    (18.0, 13.0),
    (34.0, 13.0),
    (51.0, 13.0),
    (18.0, 35.0),
    (34.0, 34.0),
    (51.0, 35.0),
    (29.0, 24.0),
    (40.0, 24.0),
];
/// The centres of its three dots.
const DOTS: [(f64, f64); 3] = [(22.5, 24.0), (34.5, 24.0), (46.5, 24.0)];
/// Points next to it: left, above, right and below.
const AROUND: [(f64, f64); 4] = [(5.0, 24.0), (34.0, 3.0), (64.0, 24.0), (50.0, 45.0)];

/// A body point is white from here up, on its darkest channel.
const WHITE: u8 = 200;
/// How much darker than the body a dot or the surroundings must be.
const CONTRAST: u8 = 40;
/// Looks in a row without the bubble before the interface counts as hidden.
/// Recordings show single looks where an effect or a damage number passes
/// over the bubble; a cinematic hides it for seconds.
const MISSES_TO_HIDE: u8 = 3;

fn scale(client: &ScreenRect) -> f64 {
    f64::from(client.height) / REFERENCE_HEIGHT
}

/// The part of the screen to read for a game picture at `client`, or `None`
/// when the picture is too small to tell anything.
pub fn chat_icon_area(client: &ScreenRect) -> Option<ScreenRect> {
    let scale = scale(client);
    let area = ScreenRect {
        x: client.x + (AREA_LEFT * scale).round() as i32,
        y: client.y + client.height as i32 - (AREA_ABOVE_BOTTOM * scale).round() as i32,
        width: (AREA_WIDTH * scale).ceil() as u32,
        height: (AREA_HEIGHT * scale).ceil() as u32,
    };
    (client.height >= 480 && area.x + area.width as i32 <= client.x + client.width as i32)
        .then_some(area)
}

/// Whether `pixels` (red, green, blue, row by row) of the area
/// [`chat_icon_area`] gave for `client` show the chat bubble.
pub fn chat_icon_shows(client: &ScreenRect, pixels: &[[u8; 3]]) -> bool {
    let Some(area) = chat_icon_area(client) else {
        return false;
    };
    let (width, height) = (area.width as usize, area.height as usize);
    if pixels.len() != width * height {
        return false;
    }
    let scale = scale(client);
    // The darkest channel: white is the only colour high on all three.
    let level = |&(x, y): &(f64, f64)| {
        let column = ((x * scale).round() as usize).min(width - 1);
        let row = ((y * scale).round() as usize).min(height - 1);
        let [red, green, blue] = pixels[row * width + column];
        red.min(green).min(blue)
    };
    let body: Vec<u8> = BODY.iter().map(level).collect();
    let white = body.iter().filter(|&&value| value >= WHITE).count();
    if white < BODY.len() - 1 {
        return false;
    }
    let ceiling = WHITE.saturating_sub(CONTRAST);
    let darker = |points: &[(f64, f64)]| {
        points
            .iter()
            .filter(|point| level(point) <= ceiling)
            .count()
    };
    darker(&DOTS) >= 2 || darker(&AROUND) >= 3
}

/// Follows the looks at the chat bubble and says whether the game's
/// interface counts as shown.
#[derive(Debug, Clone, Default)]
pub struct HudWatch {
    /// The size of the game's picture the looks were for.
    size: (u32, u32),
    /// The bubble was found at this size at least once.
    seen: bool,
    misses: u8,
}

impl HudWatch {
    /// One more look: `Some(found)`, or `None` when the area could not be
    /// judged (the screen was not readable, or something else was drawn
    /// there). Returns whether the interface counts as shown.
    pub fn look(&mut self, client: &ScreenRect, found: Option<bool>) -> bool {
        let size = (client.width, client.height);
        if size != self.size {
            *self = Self {
                size,
                ..Self::default()
            };
        }
        match found {
            Some(true) => {
                self.seen = true;
                self.misses = 0;
            }
            Some(false) => self.misses = self.misses.saturating_add(1),
            None => self.misses = 0,
        }
        self.shown()
    }

    /// Whether the interface counts as shown: the bubble was found at this
    /// size, and has not been missing for three looks in a row since.
    pub fn shown(&self) -> bool {
        self.seen && self.misses < MISSES_TO_HIDE
    }

    /// The interface was there at this size and is hidden now. Not true
    /// before the bubble was first found: a login menu is not a cinematic.
    pub fn gone(&self) -> bool {
        self.seen && self.misses >= MISSES_TO_HIDE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QHD: ScreenRect = ScreenRect {
        x: 0,
        y: 0,
        width: 2560,
        height: 1440,
    };

    /// The area as recorded, one character per pixel by its darkest
    /// channel: `#` 215 and up, `+` 170 and up, `.` 100 and up, blank below.
    fn recorded(map: &str) -> Vec<[u8; 3]> {
        let rows: Vec<&str> = map.lines().collect();
        assert_eq!(rows.len(), 56);
        rows.iter()
            .flat_map(|row| {
                let mut cells: Vec<char> = row.chars().collect();
                cells.resize(80, ' ');
                cells.into_iter().map(|cell| {
                    let value: u8 = match cell {
                        '#' => 245,
                        '+' => 190,
                        '.' => 130,
                        _ => 40,
                    };
                    [value, value, value.saturating_add(10)]
                })
            })
            .collect()
    }

    /// Scale a recorded area to another picture height, nearest pixel.
    fn resized(pixels: &[[u8; 3]], client: &ScreenRect) -> Vec<[u8; 3]> {
        let area = chat_icon_area(client).unwrap();
        let factor = scale(client);
        (0..area.height as usize)
            .flat_map(|row| {
                (0..area.width as usize).map(move |column| {
                    let from_row = ((row as f64 / factor) as usize).min(55);
                    let from_column = ((column as f64 / factor) as usize).min(79);
                    pixels[from_row * 80 + from_column]
                })
            })
            .collect()
    }

    const CITY: &str = include_str!("../testdata/hud-city.txt");
    const BRIGHT: &str = include_str!("../testdata/hud-bright.txt");

    #[test]
    fn the_area_sits_in_the_bottom_left_corner_and_scales_with_the_picture() {
        assert_eq!(
            chat_icon_area(&QHD),
            Some(ScreenRect {
                x: 30,
                y: 1322,
                width: 80,
                height: 56
            })
        );
        let full_hd = ScreenRect {
            x: 2560,
            y: 100,
            width: 1920,
            height: 1080,
        };
        assert_eq!(
            chat_icon_area(&full_hd),
            Some(ScreenRect {
                x: 2560 + 23,
                y: 100 + 1080 - 89,
                width: 60,
                height: 42
            })
        );
        let tiny = ScreenRect {
            x: 0,
            y: 0,
            width: 320,
            height: 200,
        };
        assert_eq!(chat_icon_area(&tiny), None);
    }

    #[test]
    fn the_bubble_is_found_in_recorded_frames() {
        // A dark street, and a bright purple scene where the dots and the
        // surroundings are light but still darker than the bubble.
        assert!(chat_icon_shows(&QHD, &recorded(CITY)));
        assert!(chat_icon_shows(&QHD, &recorded(BRIGHT)));
    }

    #[test]
    fn it_is_found_at_another_size() {
        for height in [1080, 900, 2160] {
            let client = ScreenRect {
                x: 0,
                y: 0,
                width: height * 16 / 9,
                height,
            };
            let pixels = resized(&recorded(CITY), &client);
            assert!(chat_icon_shows(&client, &pixels), "at {height}");
        }
    }

    #[test]
    fn a_cinematic_frame_does_not_show_it() {
        let flat = |value: u8| vec![[value, value, value]; 80 * 56];
        // Dark, mid and the white flash at the end of an ultimate.
        assert!(!chat_icon_shows(&QHD, &flat(12)));
        assert!(!chat_icon_shows(&QHD, &flat(128)));
        assert!(!chat_icon_shows(&QHD, &flat(252)));
        // The wrong number of pixels is not judged.
        assert!(!chat_icon_shows(&QHD, &flat(252)[..100]));
    }

    #[test]
    fn the_interface_counts_as_shown_from_the_first_sighting() {
        let mut watch = HudWatch::default();
        // Never found: the login menu or a loading screen. Not shown, and
        // not "gone" either: nothing was there to go.
        assert!(!watch.look(&QHD, Some(false)));
        assert!(!watch.look(&QHD, None));
        assert!(!watch.look(&QHD, Some(false)));
        assert!(!watch.look(&QHD, Some(false)));
        assert!(!watch.gone());
        // Found, then gone: two misses are not enough, three are.
        assert!(watch.look(&QHD, Some(true)));
        assert!(watch.look(&QHD, Some(false)));
        assert!(watch.look(&QHD, Some(false)));
        assert!(!watch.gone());
        assert!(!watch.look(&QHD, Some(false)));
        assert!(!watch.look(&QHD, Some(false)));
        assert!(watch.gone());
        // Back at once.
        assert!(watch.look(&QHD, Some(true)));
        assert!(!watch.gone());
        // A look that could not be judged counts as shown.
        assert!(watch.look(&QHD, Some(false)));
        assert!(watch.look(&QHD, None));
        assert!(watch.look(&QHD, Some(false)));
        assert!(watch.look(&QHD, Some(false)));
        assert!(!watch.look(&QHD, Some(false)));
        // Another size starts over.
        let smaller = ScreenRect {
            width: 1920,
            height: 1080,
            ..QHD
        };
        assert!(!watch.look(&smaller, Some(false)));
        assert!(!watch.gone());
        assert!(watch.look(&smaller, Some(true)));
    }
}
