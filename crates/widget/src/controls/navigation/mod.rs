//! Navigation and tabbed view controls: [`NavigationStack`], [`RouterView`], and [`Tabs`].

pub mod router;
pub mod tabs;

pub use router::{NavigationStack, RouteEntry, RouterView};
pub use tabs::{TabItem, Tabs};
