//! Lets the left mouse button pan a `map_iced` map.
//!
//! map_iced pans only on a middle-button drag and keeps the left button for
//! clicks. This wrapper hands its content a synthetic middle-button press and
//! release alongside every left one, so a left drag pans the map while left
//! clicks still reach annotations as before.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{overlay, Clipboard, Shell};
use iced::mouse::{self, Button};
use iced::{Element, Event, Length, Rectangle, Size, Vector};

pub struct LeftDragPan<'a, Message, Theme, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
}

pub fn left_drag_pan<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> LeftDragPan<'a, Message, Theme, Renderer> {
    LeftDragPan {
        content: content.into(),
    }
}

/// The middle-button twin of a left press or release, if `event` is one.
fn as_middle(event: &Event) -> Option<Event> {
    match event {
        Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) => {
            Some(Event::Mouse(mouse::Event::ButtonPressed(Button::Middle)))
        }
        Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
            Some(Event::Mouse(mouse::Event::ButtonReleased(Button::Middle)))
        }
        _ => None,
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for LeftDragPan<'_, Message, Theme, Renderer>
where
    Renderer: renderer::Renderer,
{
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        // The twin goes first: a left click on an annotation is captured by
        // map_iced's overlay, and a captured event no longer reaches the map
        // below it, which is where panning lives. A press only counts over
        // the map; a release always does, so a drag ending outside stops.
        let pressed = matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_)));
        if let Some(twin) = as_middle(event).filter(|_| !pressed || cursor.is_over(layout.bounds()))
        {
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                &twin,
                layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        match self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        ) {
            // Hint that the map can be dragged.
            mouse::Interaction::None if cursor.is_over(layout.bounds()) => mouse::Interaction::Grab,
            other => other,
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message, Theme, Renderer> From<LeftDragPan<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: renderer::Renderer + 'a,
{
    fn from(widget: LeftDragPan<'a, Message, Theme, Renderer>) -> Self {
        Element::new(widget)
    }
}
