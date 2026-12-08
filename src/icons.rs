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

/// The Lucide plane glyph points up and right. Rotate it to follow the route.
pub fn arrival_bound_plane<'a, Message: 'a>(colour: Color) -> iced::Element<'a, Message> {
    iced::widget::canvas(ArrivalBoundPlane(colour))
        .width(24)
        .height(24)
        .into()
}

struct ArrivalBoundPlane(Color);

impl<Message> iced::widget::canvas::Program<Message> for ArrivalBoundPlane {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, Text};

        let mut frame = Frame::new(renderer, bounds.size());
        frame.translate(iced::Vector::new(bounds.width / 2.0, bounds.height / 2.0));
        frame.rotate(iced::Radians(std::f32::consts::FRAC_PI_4));
        frame.fill_text(Text {
            content: char::from(Icon::Plane).to_string(),
            size: 20.0.into(),
            color: self.0,
            font: FONT,
            horizontal_alignment: Horizontal::Center,
            vertical_alignment: Vertical::Center,
            ..Text::default()
        });
        vec![frame.into_geometry()]
    }
}
