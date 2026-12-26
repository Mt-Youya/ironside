use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::graph::SourceNode;
use crate::observer::{
    SignalId, next_signal_id, notify_observer_list, subscribe_observer_list, track_source_read,
};
use crate::subscription::{
    Callback, SingleSubscription, SubscriberList, SubscriberNode, Subscription, subscribe_list,
};

struct SignalInner<T> {
    id: SignalId,
    version: Rc<Cell<u64>>,
    value: RefCell<T>,
    graph_subs: Rc<RefCell<SubscriberList>>,
    subscribers: Rc<RefCell<SubscriberList>>,
}

struct SignalSource {
    id: SignalId,
    version: Rc<Cell<u64>>,
    graph_subs: Rc<RefCell<SubscriberList>>,
    subscribers: Rc<RefCell<SubscriberList>>,
}

impl SourceNode for SignalSource {
    fn id(&self) -> SignalId {
        self.id
    }

    fn version(&self) -> u64 {
        self.version.get()
    }

    fn validate(&self) -> u64 {
        self.version.get()
    }

    fn subscribe_graph(&self, callback: Callback) -> SingleSubscription {
        subscribe_list(&self.graph_subs, callback)
    }

    fn subscribe_observer(&self, callback: Callback) -> SingleSubscription {
        subscribe_observer_list(&self.subscribers, callback)
    }
}

impl<T> SignalInner<T> {
    fn new(value: T) -> Self {
        Self {
            id: next_signal_id(),
            version: Rc::new(Cell::new(1)),
            value: RefCell::new(value),
            graph_subs: Rc::new(RefCell::new(SubscriberList::new())),
            subscribers: Rc::new(RefCell::new(SubscriberList::new())),
        }
    }

    fn notify(&self) {
        self.version.set(self.version.get().wrapping_add(1));

        // Phase 1: synchronously mark downstream Memos dirty and queue Effects.
        let graph_snapshot = self.graph_subs.borrow().snapshot();
        for node in graph_snapshot {
            if node.active.get() {
                (node.callback)();
            }
        }

        // Phase 2: notify direct observers (or queue if batched) and flush pending tasks.
        notify_observer_list(self.id, &self.subscribers);
    }

    fn track(&self) {
        let source: Rc<dyn SourceNode> = Rc::new(SignalSource {
            id: self.id,
            version: Rc::clone(&self.version),
            graph_subs: Rc::clone(&self.graph_subs),
            subscribers: Rc::clone(&self.subscribers),
        });
        track_source_read(&source);
    }

    fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let result = {
            let guard = self.value.borrow();
            f(&guard)
        };
        self.track();
        result
    }

    fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let guard = self.value.borrow();
        f(&guard)
    }

    fn get(&self) -> T
    where
        T: Clone,
    {
        self.with(Clone::clone)
    }

    fn get_untracked(&self) -> T
    where
        T: Clone,
    {
        self.with_untracked(Clone::clone)
    }

    fn set(&self, value: T) {
        let old = std::mem::replace(&mut *self.value.borrow_mut(), value);
        drop(old);
        self.notify();
    }

    fn set_if_changed(&self, value: T) -> bool
    where
        T: PartialEq,
    {
        let changed = {
            let mut slot = self.value.borrow_mut();
            if *slot == value {
                false
            } else {
                *slot = value;
                true
            }
        };
        if changed {
            self.notify();
        }
        changed
    }

    fn update<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let result = {
            let mut slot = self.value.borrow_mut();
            f(&mut slot)
        };
        self.notify();
        result
    }

    fn update_if_changed(&self, f: impl FnOnce(&mut T) -> bool) -> bool {
        let changed = {
            let mut slot = self.value.borrow_mut();
            f(&mut slot)
        };
        if changed {
            self.notify();
        }
        changed
    }

    fn subscribe(&self, f: impl Fn() + 'static) -> Subscription {
        Subscription::single(subscribe_list(&self.subscribers, SubscriberNode::new(f)))
    }
}

pub struct Signal<T> {
    inner: Rc<SignalInner<T>>,
}

impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Rc::clone(&self.inner),
        }
    }
}

impl<T> Signal<T> {
    pub fn new(value: T) -> Self {
        Self {
            inner: Rc::new(SignalInner::new(value)),
        }
    }

    pub fn set(&self, value: T) {
        self.inner.set(value);
    }

    /// Replaces the value and notifies subscribers only when `value != current`.
    pub fn set_if_changed(&self, value: T) -> bool
    where
        T: PartialEq,
    {
        self.inner.set_if_changed(value)
    }

    /// Mutates the stored value in place without cloning and notifies subscribers.
    pub fn update<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        self.inner.update(f)
    }

    /// Mutates the stored value in place and notifies subscribers only when `f` returns `true`.
    pub fn update_if_changed(&self, f: impl FnOnce(&mut T) -> bool) -> bool {
        self.inner.update_if_changed(f)
    }

    /// Borrows the stored value without cloning and tracks this read in the active observer/graph.
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.inner.with(f)
    }

    /// Borrows the stored value without cloning and without registering a reactive dependency.
    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.inner.with_untracked(f)
    }

    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.inner.get()
    }

    pub fn get_untracked(&self) -> T
    where
        T: Clone,
    {
        self.inner.get_untracked()
    }

    pub fn subscribe(&self, f: impl Fn() + 'static) -> Subscription {
        self.inner.subscribe(f)
    }

    /// Returns a `'static` event callback mutating this signal in place without manual cloning.
    pub fn updater(&self, f: impl Fn(&mut T) + 'static) -> impl Fn() + 'static
    where
        T: 'static,
    {
        let sig = self.clone();
        move || {
            sig.update(|v| f(v));
        }
    }

    /// Returns a `'static` event callback setting this signal to `value`.
    pub fn setter(&self, value: T) -> impl Fn() + 'static
    where
        T: Clone + 'static,
    {
        let sig = self.clone();
        move || {
            sig.set(value.clone());
        }
    }
}

impl Signal<bool> {
    /// Returns a `'static` event callback toggling this boolean signal.
    pub fn toggler(&self) -> impl Fn() + 'static {
        self.updater(|v| *v = !*v)
    }
}

pub struct ReadSignal<T> {
    inner: Rc<SignalInner<T>>,
}

impl<T> ReadSignal<T> {
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.inner.with(f)
    }

    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.inner.with_untracked(f)
    }

    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.inner.get()
    }

    pub fn get_untracked(&self) -> T
    where
        T: Clone,
    {
        self.inner.get_untracked()
    }

    pub fn subscribe(&self, f: impl Fn() + 'static) -> Subscription {
        self.inner.subscribe(f)
    }
}

impl<T> Clone for ReadSignal<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Rc::clone(&self.inner),
        }
    }
}

pub struct WriteSignal<T> {
    inner: Rc<SignalInner<T>>,
}

impl<T> WriteSignal<T> {
    pub fn set(&self, value: T) {
        self.inner.set(value);
    }

    pub fn set_if_changed(&self, value: T) -> bool
    where
        T: PartialEq,
    {
        self.inner.set_if_changed(value)
    }

    pub fn update<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        self.inner.update(f)
    }

    pub fn update_if_changed(&self, f: impl FnOnce(&mut T) -> bool) -> bool {
        self.inner.update_if_changed(f)
    }
}

impl<T> Clone for WriteSignal<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Rc::clone(&self.inner),
        }
    }
}

pub fn split_signal<T>(sig: Signal<T>) -> (ReadSignal<T>, WriteSignal<T>) {
    (
        ReadSignal {
            inner: Rc::clone(&sig.inner),
        },
        WriteSignal { inner: sig.inner },
    )
}

pub fn signal<T>(value: T) -> Signal<T> {
    Signal::new(value)
}
