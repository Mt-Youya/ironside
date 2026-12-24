use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use super::{PendingTask, SourceNode, next_task_id, schedule_task};
use crate::observer::{
    ObserverGuard, SignalId, next_signal_id, subscribe_observer_list, track_source_read,
};
use crate::scope::register_in_active_scope;
use crate::subscription::{
    Callback, SingleSubscription, SubscriberList, SubscriberNode, Subscription, subscribe_list,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum NodeState {
    Clean,
    Check,
    Dirty,
}

struct MemoInner<T> {
    id: SignalId,
    observer_task_id: u64,
    state: Cell<NodeState>,
    version: Cell<u64>,
    last_notified_version: Cell<u64>,
    disposed: Cell<bool>,
    compute: Box<dyn Fn() -> T>,
    value: RefCell<Option<T>>,
    deps: RefCell<Vec<(Rc<dyn SourceNode>, u64)>>,
    dep_subs: RefCell<Vec<SingleSubscription>>,
    graph_subs: Rc<RefCell<SubscriberList>>,
    observer_subs: Rc<RefCell<SubscriberList>>,
}

impl<T: PartialEq + 'static> MemoInner<T> {
    fn mark_state(self: &Rc<Self>, next: NodeState) {
        if self.disposed.get() {
            return;
        }
        let prev = self.state.get();
        let upgraded = match (prev, next) {
            (NodeState::Dirty, _) => false,
            (NodeState::Check, NodeState::Check) => false,
            _ => {
                self.state.set(next);
                true
            }
        };
        if !upgraded {
            return;
        }

        let snapshot = self.graph_subs.borrow().snapshot();
        for node in snapshot {
            if node.active.get() {
                (node.callback)();
            }
        }

        if !self.observer_subs.borrow().is_empty() {
            let task: Rc<dyn PendingTask> = Rc::new(MemoObserverTask {
                task_id: self.observer_task_id,
                memo: Rc::downgrade(self),
            });
            schedule_task(task);
        }
    }

    fn ensure_valid(self: &Rc<Self>) -> u64 {
        if self.disposed.get() {
            return self.version.get();
        }
        match self.state.get() {
            NodeState::Clean => return self.version.get(),
            NodeState::Check => {
                let deps = self.deps.borrow().clone();
                let mut changed = false;
                for (source, seen_ver) in deps {
                    if source.validate() != seen_ver {
                        changed = true;
                        break;
                    }
                }
                if !changed {
                    self.state.set(NodeState::Clean);
                    return self.version.get();
                }
                self.state.set(NodeState::Dirty);
            }
            NodeState::Dirty => {}
        }

        let guard = ObserverGuard::push_graph();
        let new_value = (self.compute)();
        let new_deps = guard.pop_graph();

        let weak_self = Rc::downgrade(self);
        let mark_cb = SubscriberNode::new(move || {
            if let Some(inner) = weak_self.upgrade() {
                inner.mark_state(NodeState::Check);
            }
        });
        let mut new_subs = Vec::with_capacity(new_deps.len());
        for (source, _) in &new_deps {
            new_subs.push(source.subscribe_graph(Rc::clone(&mark_cb)));
        }
        *self.deps.borrow_mut() = new_deps;
        let old_subs = std::mem::replace(&mut *self.dep_subs.borrow_mut(), new_subs);
        drop(old_subs);

        let value_changed = {
            let mut slot = self.value.borrow_mut();
            match slot.as_ref() {
                Some(old) if *old == new_value => false,
                _ => {
                    *slot = Some(new_value);
                    true
                }
            }
        };
        if value_changed {
            self.version.set(self.version.get().wrapping_add(1));
        }
        self.state.set(NodeState::Clean);
        self.version.get()
    }

    fn dispose(&self) {
        if self.disposed.replace(true) {
            return;
        }
        self.deps.borrow_mut().clear();
        let old_subs = std::mem::take(&mut *self.dep_subs.borrow_mut());
        drop(old_subs);
    }
}

struct MemoObserverTask<T: PartialEq + 'static> {
    task_id: u64,
    memo: Weak<MemoInner<T>>,
}

impl<T: PartialEq + 'static> PendingTask for MemoObserverTask<T> {
    fn task_id(&self) -> u64 {
        self.task_id
    }

    fn run(&self) {
        let Some(inner) = self.memo.upgrade() else {
            return;
        };
        if inner.disposed.get() {
            return;
        }
        let ver = inner.ensure_valid();
        if ver != inner.last_notified_version.get() {
            inner.last_notified_version.set(ver);
            let snapshot = inner.observer_subs.borrow().snapshot();
            let _pause = ObserverGuard::pause();
            for node in snapshot {
                if node.active.get() {
                    (node.callback)();
                }
            }
        }
    }
}

struct MemoSource<T: PartialEq + 'static>(Rc<MemoInner<T>>);

impl<T: PartialEq + 'static> SourceNode for MemoSource<T> {
    fn id(&self) -> SignalId {
        self.0.id
    }

    fn version(&self) -> u64 {
        self.0.version.get()
    }

    fn validate(&self) -> u64 {
        self.0.ensure_valid()
    }

    fn subscribe_graph(&self, callback: Callback) -> SingleSubscription {
        subscribe_list(&self.0.graph_subs, callback)
    }

    fn subscribe_observer(&self, callback: Callback) -> SingleSubscription {
        subscribe_observer_list(&self.0.observer_subs, callback)
    }
}

/// Glitch-free, equality-gated derived computation cached across reads.
pub struct Memo<T: PartialEq + 'static> {
    inner: Rc<MemoInner<T>>,
}

impl<T: PartialEq + 'static> Clone for Memo<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Rc::clone(&self.inner),
        }
    }
}

impl<T: PartialEq + 'static> Memo<T> {
    /// Creates a new derived memo. Automatically detaches upstream dependencies when an
    /// enclosing [`Scope`](crate::Scope) is disposed.
    pub fn new(compute: impl Fn() -> T + 'static) -> Self {
        let inner = Rc::new(MemoInner {
            id: next_signal_id(),
            observer_task_id: next_task_id(),
            state: Cell::new(NodeState::Dirty),
            version: Cell::new(0),
            last_notified_version: Cell::new(0),
            disposed: Cell::new(false),
            compute: Box::new(compute),
            value: RefCell::new(None),
            deps: RefCell::new(Vec::new()),
            dep_subs: RefCell::new(Vec::new()),
            graph_subs: Rc::new(RefCell::new(SubscriberList::new())),
            observer_subs: Rc::new(RefCell::new(SubscriberList::new())),
        });
        let ver = inner.ensure_valid();
        inner.last_notified_version.set(ver);

        let weak = Rc::downgrade(&inner);
        let _ = register_in_active_scope(move || {
            if let Some(m) = weak.upgrade() {
                m.dispose();
            }
        });

        Self { inner }
    }

    /// Borrows the current memoized value without cloning it, tracking this memo as a dependency.
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.inner.ensure_valid();
        let result = {
            let guard = self.inner.value.borrow();
            let val = guard.as_ref().expect("memo value initialized");
            f(val)
        };
        let source: Rc<dyn SourceNode> = Rc::new(MemoSource(Rc::clone(&self.inner)));
        track_source_read(&source);
        result
    }

    /// Returns a cloned copy of the current memoized value, tracking this memo as a dependency.
    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.with(Clone::clone)
    }

    /// Subscribes to changes in this memo's computed value.
    pub fn subscribe(&self, f: impl Fn() + 'static) -> Subscription {
        Subscription::single(subscribe_list(
            &self.inner.observer_subs,
            SubscriberNode::new(f),
        ))
    }
}
