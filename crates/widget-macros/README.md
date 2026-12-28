# ironside-widget-macros

Procedural macro crate for declarative UI construction in [`ironside-widget`](../widget/README.md) (ADR-0015 / ADR-0038), providing both the block-style `ui!` macro and the XML/JSX-style `rsx!` macro powered by `rstml`.

`ironside-widget-macros` depends only on compile-time proc-macro tooling (`proc-macro2`, `quote`, `rstml`, `syn`) and has zero runtime dependencies on any Ironside crate.
