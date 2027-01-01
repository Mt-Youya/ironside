//! WHATWG MIME Sniffing Living Standard conformance tests.
//!
//! Normative reference: <https://mimesniff.spec.whatwg.org/>
//!
//! Active tests exercise real shipped Ironside content-validation, magic-byte
//! sniffing, and MIME-carrier APIs (`ironside_platform::os_capabilities::share_picker::
//! {sniff_mime_type, infer_mime_type}`, `ironside_engine::vector::svg_to_vector_graphic`,
//! `ironside_engine::bitmap`, `ironside_core::component::DragPayload`, and
//! `ironside_core::os_capabilities`). Unimplemented WHATWG MIME parsing, binary-byte
//! classification, remaining §6.3/§6.4 font/archive signature deltas, and §7 `nosniff`
//! algorithms are tracked as table-driven Option A `#[ignore]` spec-gap tests.

mod active;
mod gaps;
