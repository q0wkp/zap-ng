# WarpUI

WarpUI is the UI framework ZapNG is built on. This crate (cargo package `zap_ng_ui_core`, library `warpui_core`) holds its core: the application object, views, models, elements and actions.

## The App object, entities and handles

Rust's ownership rules leave no room for the references in every direction that a user interface needs. In WarpUI the `App` object owns every view and model, together called **entities**, and an entity refers to another through a **handle** (`ViewHandle<T>`, `ModelHandle<T>`):

```rust
struct WorkspaceView {
    sessions: Vec<ViewHandle<TerminalView>>,
}
```

A handle keeps its entity alive but gives no access to it. To reach the entity, pass the handle an **app context**, which the framework hands to a view's methods:

```rust
impl View for WorkspaceView {
    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let titles: Vec<String> = self
            .sessions
            .iter()
            .map(|handle| handle.as_ref(app).title())
            .collect();
        ...
    }

    ...
}
```

The reference lasts only as long as the context does, here until `render` returns.

## Elements

Every view implements the `View` trait. Its `render` method returns an **element**, a description of how the view looks in its current state; the framework calls it again whenever the view changes.

The stock elements in `src/elements/`, loosely modelled on Flutter's, draw backgrounds and borders, add padding, render text, lay out children in rows and columns and handle events. A custom element implements the `Element` trait and does its own layout and painting onto the `Scene`.

## Actions

A view that handles actions implements `TypedActionView`: it names its `Action` type, and `handle_action` receives every action of that type dispatched from the view or one of its descendants.
