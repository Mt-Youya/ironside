//! Level 2 desktop development component hot-patch jump table (ADR-0038 §2).
//!
//! Strictly gated under `#[cfg(all(feature = "hot-reload", debug_assertions))]`. In release builds
//! (or whenever `hot-reload` is disabled) the jump table is compiled out to zero-cost no-op stubs
//! with zero dynamic hot-patch symbols.

use std::fmt;
use std::time::Duration;

use ironside_core::component::{BuildContext, Component, WidgetNode};

use super::fnv1a64;

/// Deterministic structural layout & ABI fingerprint guarding every Level 2 hot-patch swap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TypeLayoutFingerprint {
    pub type_name_hash: u64,
    pub size_bytes: usize,
    pub align_bytes: usize,
    pub abi_version: u32,
    pub signature_hash: u64,
}

impl TypeLayoutFingerprint {
    /// Computes the deterministic fingerprint for state type `T`, ABI version, and signature tag.
    pub fn of<T: 'static>(abi_version: u32, signature: &str) -> Self {
        Self::from_layout(
            std::any::type_name::<T>(),
            std::mem::size_of::<T>(),
            std::mem::align_of::<T>(),
            abi_version,
            signature,
        )
    }

    /// Constructs a fingerprint from explicit layout metadata (e.g. reported by a dev compiler
    /// unit or patch manifest).
    pub fn from_layout(
        type_name: &str,
        size_bytes: usize,
        align_bytes: usize,
        abi_version: u32,
        signature: &str,
    ) -> Self {
        Self {
            type_name_hash: fnv1a64(type_name.as_bytes()),
            size_bytes,
            align_bytes,
            abi_version,
            signature_hash: fnv1a64(signature.as_bytes()),
        }
    }

    /// Returns the first incompatible dimension when comparing `self` (registered) to `incoming`.
    pub fn diff_reason(&self, incoming: &Self) -> Option<PatchMismatchReason> {
        if self.abi_version != incoming.abi_version {
            Some(PatchMismatchReason::AbiVersionChanged {
                expected: self.abi_version,
                actual: incoming.abi_version,
            })
        } else if self.size_bytes != incoming.size_bytes {
            Some(PatchMismatchReason::SizeChanged {
                expected: self.size_bytes,
                actual: incoming.size_bytes,
            })
        } else if self.align_bytes != incoming.align_bytes {
            Some(PatchMismatchReason::AlignChanged {
                expected: self.align_bytes,
                actual: incoming.align_bytes,
            })
        } else if self.signature_hash != incoming.signature_hash {
            Some(PatchMismatchReason::SignatureChanged)
        } else if self.type_name_hash != incoming.type_name_hash {
            Some(PatchMismatchReason::TypeNameChanged)
        } else {
            None
        }
    }
}

/// Specific incompatibility that caused a Level 2 hot patch to decline unsafe in-place swap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchMismatchReason {
    TypeNameChanged,
    SizeChanged { expected: usize, actual: usize },
    AlignChanged { expected: usize, actual: usize },
    AbiVersionChanged { expected: u32, actual: u32 },
    SignatureChanged,
    StateTypeMismatch,
}

impl fmt::Display for PatchMismatchReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TypeNameChanged => write!(f, "state type name changed"),
            Self::SizeChanged { expected, actual } => {
                write!(
                    f,
                    "state struct size changed ({expected} -> {actual} bytes)"
                )
            }
            Self::AlignChanged { expected, actual } => {
                write!(
                    f,
                    "state struct alignment changed ({expected} -> {actual} bytes)"
                )
            }
            Self::AbiVersionChanged { expected, actual } => {
                write!(f, "hot-patch ABI version changed ({expected} -> {actual})")
            }
            Self::SignatureChanged => write!(f, "view builder signature hash changed"),
            Self::StateTypeMismatch => write!(f, "runtime state TypeId mismatch"),
        }
    }
}

/// Result of attempting to hot-patch a registered component view builder slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotPatchOutcome {
    /// Fingerprint matched; function pointer swapped atomically in-place while preserving live
    /// `Runtime`, `LocalStateStore`, `Scope`, `Signal`, and `AgentKernel` state.
    PatchedInPlace {
        slot: String,
        generation: u64,
        elapsed: Duration,
    },
    /// Layout or signature changed; unsafe swap refused and dev supervisor must fall back to
    /// Level 1 `ActionLog`-preserved restart.
    FallbackStatePreservingRestart {
        slot: String,
        reason: PatchMismatchReason,
        expected: TypeLayoutFingerprint,
        actual: TypeLayoutFingerprint,
    },
    /// Release builds compile out Level 2 hot-patching completely.
    DisabledInRelease { slot: String },
}

/// Errors returned when operating on [`HotPatchTable`] with invalid slot identifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotPatchError {
    EmptySlotName,
    UnknownSlot(String),
    StateTypeMismatch { slot: String },
}

impl fmt::Display for HotPatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySlotName => write!(f, "hot-patch slot name must not be empty"),
            Self::UnknownSlot(slot) => write!(f, "hot-patch slot `{slot}` is not registered"),
            Self::StateTypeMismatch { slot } => {
                write!(
                    f,
                    "hot-patch slot `{slot}` invoked with mismatched state type"
                )
            }
        }
    }
}

impl std::error::Error for HotPatchError {}

/// Typed pure-Rust view builder function pointer stored inside a [`HotPatchTable`] slot.
pub type ViewBuilderFn<S> = fn(&S, &mut BuildContext) -> WidgetNode;

#[cfg(all(feature = "hot-reload", debug_assertions))]
mod dev_impl {
    use std::any::{Any, TypeId};
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::time::Instant;

    use ironside_core::component::{BuildContext, Component, WidgetNode};
    use ironside_reactivity::{Signal, signal};

    use super::{
        HotPatchError, HotPatchOutcome, PatchMismatchReason, TypeLayoutFingerprint, ViewBuilderFn,
    };

    /// Debug-only marker symbol guarded by `ironside-xtask` release residue audits.
    pub const HOT_PATCH_SYMBOL_MARKER: &str = "ironside_hot_patch_table_v1";

    struct PatchSlotEntry {
        state_type_id: TypeId,
        fingerprint: TypeLayoutFingerprint,
        builder_fn: Box<dyn Any>,
        generation: Signal<u64>,
    }

    /// Function-pointer jump table enabling sub-millisecond in-place component view hot-patching
    /// in desktop debug builds (`#[cfg(all(feature = "hot-reload", debug_assertions))]`).
    #[derive(Clone, Default)]
    pub struct HotPatchTable {
        slots: Rc<RefCell<HashMap<String, PatchSlotEntry>>>,
    }

    impl HotPatchTable {
        pub fn new() -> Self {
            Self::default()
        }

        /// Returns the debug-only hot-patch protocol marker string.
        pub const fn marker() -> &'static str {
            HOT_PATCH_SYMBOL_MARKER
        }

        /// Registers a component view-builder slot with its initial function pointer and layout
        /// fingerprint.
        pub fn register<S: 'static>(
            &self,
            slot: impl Into<String>,
            initial_fn: ViewBuilderFn<S>,
            fingerprint: TypeLayoutFingerprint,
        ) -> Result<(), HotPatchError> {
            let slot = slot.into();
            if slot.trim().is_empty() {
                return Err(HotPatchError::EmptySlotName);
            }
            self.slots.borrow_mut().insert(
                slot,
                PatchSlotEntry {
                    state_type_id: TypeId::of::<S>(),
                    fingerprint,
                    builder_fn: Box::new(initial_fn),
                    generation: signal(0),
                },
            );
            Ok(())
        }

        /// Atomically swaps the view builder function pointer for `slot` when `new_fingerprint`
        /// matches the registered layout and state type; otherwise refuses the swap and requests
        /// a Level 1 state-preserving restart.
        pub fn apply_patch<S: 'static>(
            &self,
            slot: &str,
            new_fn: ViewBuilderFn<S>,
            new_fingerprint: TypeLayoutFingerprint,
        ) -> Result<HotPatchOutcome, HotPatchError> {
            let started = Instant::now();
            let mut slots = self.slots.borrow_mut();
            let Some(entry) = slots.get_mut(slot) else {
                return Err(HotPatchError::UnknownSlot(slot.to_string()));
            };

            if entry.state_type_id != TypeId::of::<S>() {
                return Ok(HotPatchOutcome::FallbackStatePreservingRestart {
                    slot: slot.to_string(),
                    reason: PatchMismatchReason::StateTypeMismatch,
                    expected: entry.fingerprint,
                    actual: new_fingerprint,
                });
            }

            if let Some(reason) = entry.fingerprint.diff_reason(&new_fingerprint) {
                return Ok(HotPatchOutcome::FallbackStatePreservingRestart {
                    slot: slot.to_string(),
                    reason,
                    expected: entry.fingerprint,
                    actual: new_fingerprint,
                });
            }

            entry.builder_fn = Box::new(new_fn);
            let next_gen = entry.generation.get().saturating_add(1);
            let gen_signal = entry.generation.clone();
            drop(slots);
            // Notify subscribed components after releasing the RefCell borrow.
            gen_signal.set(next_gen);

            Ok(HotPatchOutcome::PatchedInPlace {
                slot: slot.to_string(),
                generation: next_gen,
                elapsed: started.elapsed(),
            })
        }

        /// Invokes the currently active view builder for `slot` and subscribes the active
        /// component build to that slot's patch generation `Signal`.
        pub fn invoke<S: 'static>(
            &self,
            slot: &str,
            state: &S,
            ctx: &mut BuildContext,
        ) -> Result<WidgetNode, HotPatchError> {
            let (func, gen_signal) = {
                let slots = self.slots.borrow();
                let Some(entry) = slots.get(slot) else {
                    return Err(HotPatchError::UnknownSlot(slot.to_string()));
                };
                let Some(&func) = entry.builder_fn.downcast_ref::<ViewBuilderFn<S>>() else {
                    return Err(HotPatchError::StateTypeMismatch {
                        slot: slot.to_string(),
                    });
                };
                (func, entry.generation.clone())
            };
            // Subscribes the active component rebuild observer to future hot-patch swaps.
            let _generation = gen_signal.get();
            Ok(func(state, ctx))
        }

        pub fn generation(&self, slot: &str) -> Option<u64> {
            self.slots.borrow().get(slot).map(|e| e.generation.get())
        }

        pub fn fingerprint(&self, slot: &str) -> Option<TypeLayoutFingerprint> {
            self.slots.borrow().get(slot).map(|e| e.fingerprint)
        }

        pub fn contains_slot(&self, slot: &str) -> bool {
            self.slots.borrow().contains_key(slot)
        }

        pub fn slot_count(&self) -> usize {
            self.slots.borrow().len()
        }
    }

    /// Component wrapper dispatching `Component::build` through a [`HotPatchTable`] slot so
    /// in-place patches rebuild only the view while keeping `Runtime`, `LocalStateStore`, `Scope`,
    /// `Signal`, and `AgentKernel` state alive.
    pub struct HotPatchableComponent<S: 'static> {
        slot: String,
        state: S,
        table: HotPatchTable,
        fallback_fn: ViewBuilderFn<S>,
        on_mount_hook: Option<Box<dyn FnMut()>>,
        on_unmount_hook: Option<Box<dyn FnMut()>>,
    }

    impl<S: 'static> HotPatchableComponent<S> {
        pub fn new(
            slot: impl Into<String>,
            state: S,
            table: HotPatchTable,
            fallback_fn: ViewBuilderFn<S>,
        ) -> Self {
            Self {
                slot: slot.into(),
                state,
                table,
                fallback_fn,
                on_mount_hook: None,
                on_unmount_hook: None,
            }
        }

        pub fn with_lifecycle_hooks(
            mut self,
            on_mount: impl FnMut() + 'static,
            on_unmount: impl FnMut() + 'static,
        ) -> Self {
            self.on_mount_hook = Some(Box::new(on_mount));
            self.on_unmount_hook = Some(Box::new(on_unmount));
            self
        }

        pub fn state(&self) -> &S {
            &self.state
        }
    }

    impl<S: 'static> Component for HotPatchableComponent<S> {
        fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
            match self.table.invoke(&self.slot, &self.state, ctx) {
                Ok(node) => node,
                Err(_) => (self.fallback_fn)(&self.state, ctx),
            }
        }

        fn on_mount(&mut self) {
            if let Some(hook) = self.on_mount_hook.as_mut() {
                hook();
            }
        }

        fn on_unmount(&mut self) {
            if let Some(hook) = self.on_unmount_hook.as_mut() {
                hook();
            }
        }
    }
}

#[cfg(not(all(feature = "hot-reload", debug_assertions)))]
mod release_stub {
    use ironside_core::component::{BuildContext, Component, WidgetNode};

    use super::{HotPatchError, HotPatchOutcome, TypeLayoutFingerprint, ViewBuilderFn};

    /// Zero-cost release stub: carries no jump table and no hot-patch symbols.
    #[derive(Clone, Default)]
    pub struct HotPatchTable;

    impl HotPatchTable {
        pub const fn new() -> Self {
            Self
        }

        pub fn register<S: 'static>(
            &self,
            _slot: impl Into<String>,
            _initial_fn: ViewBuilderFn<S>,
            _fingerprint: TypeLayoutFingerprint,
        ) -> Result<(), HotPatchError> {
            Ok(())
        }

        pub fn apply_patch<S: 'static>(
            &self,
            slot: &str,
            _new_fn: ViewBuilderFn<S>,
            _new_fingerprint: TypeLayoutFingerprint,
        ) -> Result<HotPatchOutcome, HotPatchError> {
            Ok(HotPatchOutcome::DisabledInRelease {
                slot: slot.to_string(),
            })
        }

        pub fn generation(&self, _slot: &str) -> Option<u64> {
            None
        }

        pub fn fingerprint(&self, _slot: &str) -> Option<TypeLayoutFingerprint> {
            None
        }

        pub fn contains_slot(&self, _slot: &str) -> bool {
            false
        }

        pub fn slot_count(&self) -> usize {
            0
        }
    }

    /// Release stub that invokes the statically compiled view builder directly.
    pub struct HotPatchableComponent<S: 'static> {
        state: S,
        builder: ViewBuilderFn<S>,
    }

    impl<S: 'static> HotPatchableComponent<S> {
        pub fn new(
            _slot: impl Into<String>,
            state: S,
            _table: HotPatchTable,
            builder: ViewBuilderFn<S>,
        ) -> Self {
            Self { state, builder }
        }

        pub fn state(&self) -> &S {
            &self.state
        }
    }

    impl<S: 'static> Component for HotPatchableComponent<S> {
        fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
            (self.builder)(&self.state, ctx)
        }
    }
}

#[cfg(all(feature = "hot-reload", debug_assertions))]
pub use dev_impl::{HOT_PATCH_SYMBOL_MARKER, HotPatchTable, HotPatchableComponent};

#[cfg(not(all(feature = "hot-reload", debug_assertions)))]
pub use release_stub::{HotPatchTable, HotPatchableComponent};
