//! WHATWG Streams Living Standard conformance tests.
//!
//! Normative reference: <https://streams.spec.whatwg.org/>
//!
//! Active tests exercise real shipped Ironside incremental streaming APIs:
//! - `ironside_widget::StreamingMarkdownState` (chunked streaming Markdown parser
//!   with settled-block sealing and sub-quadratic reparse accounting)
//! - `ironside_kernel::InMemoryEventStore` (bounded ring-buffer event/patch stream
//!   with cursor catch-up and compaction window eviction)
//!
//! Unimplemented WHATWG `ReadableStream`, `WritableStream`, `TransformStream`,
//! BYOB readers, queuing strategies, `tee()`, and `pipeTo()` requirements are
//! tracked as table-driven Option A `#[ignore]` spec-gap tests (zero toy streams).

use ironside_core::agent::{
    ActionLogEntry, ActionLogOutcome, Actor, LogicalTick, Revision, RevisionPatch,
};
use ironside_kernel::{EventStore, InMemoryEventStore, PatchRange};
use ironside_widget::{StreamingBlock, StreamingMarkdownState};
use serde_json::json;

fn make_patch_entry(seq: u64, from: u64, to: u64) -> ActionLogEntry {
    ActionLogEntry {
        seq,
        revision_before: Revision::new(from),
        revision_after: Revision::new(to),
        tick: LogicalTick::new(seq),
        actor: Actor::human("stream-test"),
        action: "stream.append".into(),
        target: None,
        params: json!({ "seq": seq }),
        outcome: ActionLogOutcome::Applied {
            output: json!({ "rev": to }),
        },
        trace: None,
        patch: Some(RevisionPatch {
            from: Revision::new(from),
            to: Revision::new(to),
            operations: vec![json!({ "op": "replace", "path": "/v", "value": to })],
        }),
    }
}

/// Active: real `StreamingMarkdownState` produces chunk-invariant output and seals settled blocks.
#[test]
fn streams_active_real_streaming_markdown_chunk_invariance_and_sealing() {
    let doc = concat!(
        "# Stream Title\n\n",
        "First paragraph line.\n\n",
        "```rust\nlet x = 1;\n```\n",
        "[[slot:approval-1]]\n",
        "- [x] done\n- [ ] pending\n\n",
        "Trailing text without newline"
    );

    let mut whole = StreamingMarkdownState::new();
    whole.push_chunk(doc);
    whole.finish();
    let expected = whole.blocks();
    assert_eq!(expected.len(), 6);
    assert!(matches!(
        expected[0],
        StreamingBlock::Heading { level: 1, .. }
    ));
    assert!(matches!(expected[2], StreamingBlock::CodeBlock { .. }));
    assert!(matches!(
        expected[3],
        StreamingBlock::InlineSlot { ref slot_id } if slot_id == "approval-1"
    ));

    // Chunked streaming across 1-byte, 3-byte, and 11-byte boundaries MUST match whole-doc parse.
    for chunk_size in [1usize, 3, 11] {
        let mut streamed = StreamingMarkdownState::new();
        streamed.push_chunk("");
        assert_eq!(streamed.settled_len(), 0);

        let mut prev_settled = 0usize;
        for bytes in doc.as_bytes().chunks(chunk_size) {
            let s = std::str::from_utf8(bytes).expect("ASCII fixture");
            streamed.push_chunk(s);
            assert!(
                streamed.settled_len() >= prev_settled,
                "settled_len must be monotonically non-decreasing"
            );
            prev_settled = streamed.settled_len();
        }
        assert!(
            streamed.settled_len() >= 4,
            "completed blocks must seal early"
        );
        streamed.finish();
        assert_eq!(streamed.blocks(), expected);
        // Second finish() is idempotent.
        let bytes_after_first = streamed.total_reparse_bytes();
        streamed.finish();
        assert_eq!(streamed.total_reparse_bytes(), bytes_after_first);
    }
}

/// Active: real `InMemoryEventStore` enforces bounded ring-buffer eviction and cursor catch-up.
#[test]
fn streams_active_real_kernel_event_store_patch_stream_and_window() {
    let mut store = InMemoryEventStore::with_capacity(3);
    assert_eq!(store.capacity(), 3);
    assert!(!store.is_truncated());

    for i in 1..=3 {
        store.append(make_patch_entry(i, i - 1, i)).unwrap();
    }
    assert!(!store.is_truncated());
    assert_eq!(
        store
            .patches_since(Revision::new(3), Revision::new(3))
            .unwrap(),
        PatchRange::UpToDate
    );
    assert_eq!(
        store
            .patches_since(Revision::new(5), Revision::new(3))
            .unwrap(),
        PatchRange::InvalidRange {
            since: Revision::new(5),
            current: Revision::new(3),
        }
    );

    let range = store
        .patches_since(Revision::new(0), Revision::new(3))
        .unwrap();
    assert!(matches!(range, PatchRange::Patches(ref p) if p.len() == 3));

    // Appending a 4th entry evicts seq=1 (capacity 3) and marks stream truncated.
    store.append(make_patch_entry(4, 3, 4)).unwrap();
    assert!(store.is_truncated());
    assert_eq!(store.oldest_patch_base().unwrap(), Some(Revision::new(1)));
    assert!(matches!(
        store.patches_since(Revision::new(0), Revision::new(4)).unwrap(),
        PatchRange::WindowExceeded {
            oldest_available: Some(rev)
        } if rev == Revision::new(1)
    ));

    // Pruning patches advances window floor cleanly.
    let pruned = store.prune_patches_before(Revision::new(2)).unwrap();
    assert_eq!(pruned, 1);
    assert!(matches!(
        store
            .patches_since(Revision::new(1), Revision::new(4))
            .unwrap(),
        PatchRange::WindowExceeded { .. }
    ));
    let tail = store
        .patches_since(Revision::new(2), Revision::new(4))
        .unwrap();
    assert!(matches!(tail, PatchRange::Patches(ref p) if p.len() == 2));
}

/// WHATWG Streams §4.2–§4.8 `ReadableStream` state machine, locking & BYOB vectors (10 cases).
#[test]
#[ignore = "spec gap: WHATWG Streams §4 ReadableStream/DefaultReader/BYOBReader not yet implemented"]
fn streams_4_readable_stream_lifecycle_locking_and_byob_vectors() {
    let cases: &[(&'static str, &'static str)] = &[
        (
            "initial state is readable and unlocked",
            "§4.2.3 ReadableStream constructor",
        ),
        (
            "getReader() locks stream; second getReader() throws TypeError",
            "§4.2.4 getReader / §2.6 locking",
        ),
        (
            "releaseLock() unlocks stream and causes subsequent reader.read() rejection",
            "§4.4.4 releaseLock",
        ),
        (
            "controller.close() transitions readable -> closed with desiredSize == 0",
            "§4.6.4 ReadableStreamDefaultController.close",
        ),
        (
            "enqueue() after close() throws TypeError",
            "§4.6.4 ReadableStreamDefaultController.enqueue",
        ),
        (
            "controller.error(reason) resets queue, desiredSize == null, reader.read() rejects with reason",
            "§4.6.4 ReadableStreamDefaultController.error",
        ),
        (
            "cancel(reason) propagates to underlyingSource.cancel and closes stream",
            "§4.2.4 ReadableStream.cancel",
        ),
        (
            "ReadableStream(type: 'bytes') supports getReader({ mode: 'byob' })",
            "§4.5 ReadableStreamBYOBReader",
        ),
        (
            "BYOB reader.read(zeroLengthView) rejects with TypeError",
            "§4.5.4 ReadableStreamBYOBReader.read",
        ),
        (
            "BYOB reader.read(view) detaches input buffer and returns filled view slice",
            "§4.5.4 / §4.7 ReadableByteStreamController",
        ),
    ];

    if let Some(&(behavior, section)) = cases.first() {
        unimplemented!(
            "WHATWG Streams {section}: {behavior} [{} vectors]",
            cases.len()
        );
    }
}

/// WHATWG Streams §5.2–§5.5 `WritableStream` state machine, locking & abort vectors (8 cases).
#[test]
#[ignore = "spec gap: WHATWG Streams §5 WritableStream & DefaultWriter not yet implemented"]
fn streams_5_writable_stream_lifecycle_and_abort_vectors() {
    let cases: &[(&'static str, &'static str)] = &[
        (
            "initial state is writable and unlocked; getWriter() acquires exclusive lock",
            "§5.2.4 getWriter",
        ),
        (
            "second getWriter() on locked WritableStream throws TypeError",
            "§5.2.4 getWriter",
        ),
        (
            "writer.ready resolves immediately while desiredSize > 0 and pends when <= 0",
            "§5.4.4 WritableStreamDefaultWriter.ready",
        ),
        (
            "writer.write(chunk) serializes writes in FIFO order to underlyingSink.write",
            "§5.4.4 WritableStreamDefaultWriter.write",
        ),
        (
            "writer.close() drains queued chunks before invoking underlyingSink.close",
            "§5.4.4 WritableStreamDefaultWriter.close",
        ),
        (
            "writer.write() after close() rejects with TypeError",
            "§5.4.4 WritableStreamDefaultWriter.write",
        ),
        (
            "writer.abort(reason) discards pending queue, invokes sink.abort(reason), transitions to errored",
            "§5.2.4 WritableStream.abort",
        ),
        (
            "controller.error(e) transitions writable -> errored with desiredSize == null",
            "§5.5.4 WritableStreamDefaultController.error",
        ),
    ];

    if let Some(&(behavior, section)) = cases.first() {
        unimplemented!(
            "WHATWG Streams {section}: {behavior} [{} vectors]",
            cases.len()
        );
    }
}

/// WHATWG Streams §6–§7 `TransformStream`, queuing strategies & backpressure vectors (9 cases).
#[test]
#[ignore = "spec gap: WHATWG Streams §6-§7 TransformStream & QueuingStrategy not yet implemented"]
fn streams_6_7_transform_queuing_and_backpressure_vectors() {
    #[derive(Debug)]
    struct StrategyCase {
        name: &'static str,
        strategy: &'static str,
        hwm: f64,
        chunk_bytes: &'static [usize],
        expected_desired: Option<f64>,
    }

    let cases: &[StrategyCase] = &[
        StrategyCase {
            name: "CountQueuingStrategy hwm=2 after 1 chunk -> desiredSize=1",
            strategy: "count",
            hwm: 2.0,
            chunk_bytes: &[5],
            expected_desired: Some(1.0),
        },
        StrategyCase {
            name: "CountQueuingStrategy hwm=2 after 3 chunks -> desiredSize=-1 (backpressure)",
            strategy: "count",
            hwm: 2.0,
            chunk_bytes: &[1, 4, 1],
            expected_desired: Some(-1.0),
        },
        StrategyCase {
            name: "ByteLengthQueuingStrategy hwm=8 after 5+5 bytes -> desiredSize=-2",
            strategy: "byte_length",
            hwm: 8.0,
            chunk_bytes: &[5, 5],
            expected_desired: Some(-2.0),
        },
        StrategyCase {
            name: "negative highWaterMark MUST throw RangeError",
            strategy: "count",
            hwm: -1.0,
            chunk_bytes: &[],
            expected_desired: None,
        },
        StrategyCase {
            name: "NaN highWaterMark MUST throw RangeError",
            strategy: "byte_length",
            hwm: f64::NAN,
            chunk_bytes: &[],
            expected_desired: None,
        },
        StrategyCase {
            name: "TransformStream propagates readable backpressure to writable.ready",
            strategy: "transform_backpressure",
            hwm: 1.0,
            chunk_bytes: &[2, 2],
            expected_desired: Some(-1.0),
        },
        StrategyCase {
            name: "TransformStream 1-to-N fan-out enqueues multiple output chunks",
            strategy: "transform_fanout",
            hwm: 4.0,
            chunk_bytes: &[3],
            expected_desired: Some(1.0),
        },
        StrategyCase {
            name: "TransformStream 1-to-0 filter drops chunk without closing readable",
            strategy: "transform_filter",
            hwm: 1.0,
            chunk_bytes: &[4],
            expected_desired: Some(1.0),
        },
        StrategyCase {
            name: "TransformStream flush() emits trailing chunks before closing readable",
            strategy: "transform_flush",
            hwm: 1.0,
            chunk_bytes: &[2],
            expected_desired: Some(0.0),
        },
    ];

    if let Some(case) = cases.first() {
        unimplemented!(
            "evaluate {:?} (strategy={}, hwm={}, chunks={:?}, expected={:?}) [{} vectors]",
            case.name,
            case.strategy,
            case.hwm,
            case.chunk_bytes,
            case.expected_desired,
            cases.len()
        );
    }
}

/// WHATWG Streams §4.2 `tee()`, `pipeTo()`, and `pipeThrough()` vectors (8 cases).
#[test]
#[ignore = "spec gap: WHATWG Streams §4.2 tee/pipeTo/pipeThrough not yet implemented"]
fn streams_4_9_pipe_to_pipe_through_and_tee_vectors() {
    let cases: &[(&'static str, &'static str)] = &[
        (
            "tee() locks source stream and yields two independent ReadableStream branches",
            "§4.2.4 ReadableStream.tee",
        ),
        (
            "consuming branch1 completely does not lose chunks in branch2",
            "§4.9.10 ReadableStreamDefaultTee",
        ),
        (
            "canceling only branch1 keeps source alive; canceling both branches cancels source",
            "§4.9.10 ReadableStreamDefaultTee",
        ),
        (
            "source error propagates identically to both tee() branches",
            "§4.9.10 ReadableStreamDefaultTee",
        ),
        (
            "pipeTo(dest) locks both source and dest and unlocks both on completion",
            "§4.2.4 ReadableStream.pipeTo",
        ),
        (
            "pipeTo(dest, { preventClose: true }) leaves dest writable after source closes",
            "§4.9.14 ReadableStreamPipeTo",
        ),
        (
            "pipeTo(dest, { preventAbort, preventCancel, signal }) honors AbortSignal",
            "§4.9.14 ReadableStreamPipeTo",
        ),
        (
            "pipeThrough({ writable, readable }) chains transform and returns transform.readable",
            "§4.2.4 ReadableStream.pipeThrough",
        ),
    ];

    if let Some(&(behavior, section)) = cases.first() {
        unimplemented!(
            "WHATWG Streams {section}: {behavior} [{} vectors]",
            cases.len()
        );
    }
}
