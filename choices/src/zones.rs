//! The zones the clock can go by, as rows of a list: "Automatic", then the places.

use alloc::format;
use alloc::string::String;

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font;
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::lang::{t, tr};
use duffos_sdk::time::{PLACES, TimeZone};

/// What the first row is called.
const AUTOMATIC: &str = t!("Automatic|zone");
/// How many rows there are.
pub const ROWS: usize = PLACES.len() + 1;

/// The row of a zone in the list; `None` for one without a place.
pub fn row_of(zone: TimeZone) -> Option<usize> {
    match zone {
        TimeZone::Automatic => Some(0),
        TimeZone::Fixed(_) => None,
        TimeZone::Place(place) => PLACES.iter().position(|other| other == place).map(|index| index + 1),
    }
}

/// The zone in a row of the list.
pub fn at(row: usize) -> TimeZone {
    row.checked_sub(1).and_then(|index| PLACES.get(index)).map_or(TimeZone::Automatic, TimeZone::Place)
}

/// Paints the zone of a row: what its clocks show without summer time, and the places.
pub fn paint(painter: &mut Painter<'_, '_>, row: usize, area: Rect, is_chosen: bool) {
    let weight = if is_chosen { font::Weight::Bold } else { font::Weight::Regular };
    let (name, places) = match at(row) {
        TimeZone::Place(place) => (format!("{}", place.standard), tr(place.names)),
        _ => (String::from(tr(AUTOMATIC)), tr("that of the computer's own clock")),
    };
    painter.text_fitted(area.x, text_y(area), &name, area.w, theme::TEXT, weight);
    // The places begin in one column.
    let x = area.x + font::text_width(tr(AUTOMATIC)).max(font::text_width("+00:00")) + 16;
    painter.text_fitted(x, text_y(area), places, area.right() - x, theme::TEXT_MUTED, font::Weight::Regular);
}

/// What a zone is called where one line has to do: the places, or how far its clocks are
/// from universal time.
pub fn name(zone: TimeZone) -> String {
    match zone {
        TimeZone::Automatic => String::from(tr(AUTOMATIC)),
        TimeZone::Fixed(zone) => format!("{zone}"),
        TimeZone::Place(place) => String::from(tr(place.names)),
    }
}
