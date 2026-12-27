use std::sync::Arc;

use ironside_core::geometry::Size;
use ironside_core::scene::RenderScene;

use super::mailbox::ConsecutiveErrorTracker;
use super::{ConflatingMailbox, RenderFrameSnapshot, RenderThreadStatus};

fn dummy_snapshot(frame_id: u64) -> RenderFrameSnapshot {
    RenderFrameSnapshot::new(
        Arc::new(RenderScene::new()),
        Size::new(64.0, 64.0),
        1.0,
        frame_id,
    )
}

#[test]
fn conflating_mailbox_overwrites_stale_frames_and_preserves_counter_invariant() {
    let mailbox = ConflatingMailbox::new();
    assert!(!mailbox.has_pending());

    for id in 1..=10 {
        assert!(mailbox.submit(dummy_snapshot(id)));
    }
    assert!(mailbox.has_pending());

    let latest = mailbox.try_take().expect("latest frame present");
    assert_eq!(latest.frame_id, 10);
    assert!(mailbox.try_take().is_none());
    mailbox.mark_rendered(latest.frame_id);

    let stats = mailbox.stats();
    assert_eq!(stats.submitted_frames, 10);
    assert_eq!(stats.rendered_frames, 1);
    assert_eq!(stats.dropped_frames, 9);
    assert_eq!(stats.last_rendered_frame_id, Some(10));
    assert_eq!(
        stats.submitted_frames,
        stats.rendered_frames + stats.dropped_frames
    );
}

#[test]
fn conflating_mailbox_respects_suspended_device_lost_and_closed_states() {
    let mailbox = ConflatingMailbox::new();
    assert!(mailbox.submit(dummy_snapshot(1)));

    // Transitioning to Suspended drops the queued frame and rejects new frames as dropped.
    assert_eq!(
        mailbox.set_status(RenderThreadStatus::Suspended),
        Some(RenderThreadStatus::Running)
    );
    assert!(!mailbox.has_pending());
    assert!(!mailbox.submit(dummy_snapshot(2)));
    let stats = mailbox.stats();
    assert_eq!(stats.submitted_frames, 2);
    assert_eq!(stats.dropped_frames, 2);
    assert_eq!(stats.status, RenderThreadStatus::Suspended);

    // Resuming accepts frames again.
    mailbox.set_status(RenderThreadStatus::Running);
    assert!(mailbox.submit(dummy_snapshot(3)));
    assert!(mailbox.has_pending());

    // DeviceLost drops queued frame and permanently refuses submissions.
    mailbox.set_status(RenderThreadStatus::DeviceLost);
    assert!(!mailbox.has_pending());
    assert!(!mailbox.submit(dummy_snapshot(4)));
    assert_eq!(mailbox.status(), RenderThreadStatus::DeviceLost);

    mailbox.close();
    assert!(mailbox.is_closed());
    assert_eq!(mailbox.status(), RenderThreadStatus::DeviceLost);
}

#[test]
fn consecutive_error_tracker_resets_on_success_and_trips_at_threshold() {
    let mut tracker = ConsecutiveErrorTracker::new(3);
    assert!(!tracker.record_failure());
    assert!(!tracker.record_failure());
    tracker.record_success();
    assert!(!tracker.record_failure());
    assert!(!tracker.record_failure());
    assert!(tracker.record_failure());
}
