use iced::alignment::{Horizontal, Vertical};
use iced::widget::text;
use iced::widget::text::{LineHeight, Shaping};
use iced::{Color, Font, Length};

/// Icons come from the bundled Lucide font (see `lucide_icons`). The font
/// bytes are registered with iced in `main`.
pub use lucide_icons::Icon;

pub use lucide_icons::LUCIDE_FONT_BYTES as FONT_BYTES;

const FONT: Font = Font::with_name("lucide");

/// Renders an icon at `size` logical pixels, tinted with `colour`.
pub fn view<'a, Message: 'a>(icon: Icon, colour: Color, size: f32) -> iced::Element<'a, Message> {
    text(char::from(icon).to_string())
        .font(FONT)
        .size(size)
        .line_height(LineHeight::Relative(1.0))
        .shaping(Shaping::Basic)
        .color(colour)
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .into()
}
