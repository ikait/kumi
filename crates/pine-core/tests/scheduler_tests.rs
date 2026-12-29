use pine_core::chunk::{Chunk, ChunkDependencies};
use pine_core::scheduler::{LayoutScheduler, LayoutTask, SchedulerViewport, ScrollDirection};
use pine_core::source::{ChunkId, FontVersion, SectionId, SourceRange, StyleVersion};
use pine_core::style::WritingMode;

#[test]
fn scheduler_prioritizes_visible_and_near_visible_chunks() {
    let chunks = chunks_in_section(1, 5);
    let viewport = SchedulerViewport {
        current_section: SectionId(1),
        current_chunk: ChunkId(2),
        near_chunk_radius: 1,
        scroll_direction: ScrollDirection::Forward,
    };

    let tasks = LayoutScheduler::new().schedule(&chunks, viewport);

    assert_eq!(tasks[0].chunk_id, ChunkId(2));
    assert_eq!(tasks[1].chunk_id, ChunkId(1));
    assert_eq!(tasks[2].chunk_id, ChunkId(3));
    assert_eq!(tasks[0].priority, tasks[1].priority);
    assert_eq!(tasks[1].priority, tasks[2].priority);
    assert!(tasks[2].priority < tasks[3].priority);
}

#[test]
fn scheduler_prioritizes_ahead_current_section_then_adjacent_sections() {
    let mut chunks = chunks_in_section(1, 6);
    chunks.extend(chunks_in_section(2, 2));
    let viewport = SchedulerViewport {
        current_section: SectionId(1),
        current_chunk: ChunkId(2),
        near_chunk_radius: 0,
        scroll_direction: ScrollDirection::Forward,
    };

    let tasks = LayoutScheduler::new().schedule(&chunks, viewport);
    let ordered = tasks
        .iter()
        .map(|task| (task.section_id, task.chunk_id, task.priority))
        .collect::<Vec<_>>();

    assert_eq!(ordered[0], (SectionId(1), ChunkId(2), 1));
    assert_eq!(ordered[1], (SectionId(1), ChunkId(3), 2));
    assert_eq!(ordered[2], (SectionId(1), ChunkId(4), 2));
    assert_eq!(ordered[3], (SectionId(1), ChunkId(5), 2));
    assert_eq!(ordered[4], (SectionId(1), ChunkId(1), 3));
    assert_eq!(ordered[5], (SectionId(1), ChunkId(0), 3));
    assert_eq!(ordered[6], (SectionId(2), ChunkId(0), 4));
    assert_eq!(ordered[7], (SectionId(2), ChunkId(1), 4));
}

#[test]
fn scheduler_uses_backward_scroll_direction_for_ahead_priority() {
    let chunks = chunks_in_section(1, 6);
    let viewport = SchedulerViewport {
        current_section: SectionId(1),
        current_chunk: ChunkId(3),
        near_chunk_radius: 0,
        scroll_direction: ScrollDirection::Backward,
    };

    let tasks = LayoutScheduler::new().schedule(&chunks, viewport);
    let ordered = tasks
        .iter()
        .map(|task| (task.chunk_id, task.priority))
        .collect::<Vec<_>>();

    assert_eq!(ordered[0], (ChunkId(3), 1));
    assert_eq!(ordered[1], (ChunkId(2), 2));
    assert_eq!(ordered[2], (ChunkId(1), 2));
    assert_eq!(ordered[3], (ChunkId(0), 2));
    assert_eq!(ordered[4], (ChunkId(4), 3));
    assert_eq!(ordered[5], (ChunkId(5), 3));
}

#[test]
fn scheduler_writes_tasks_into_reusable_buffer() {
    let chunks = chunks_in_section(1, 4);
    let viewport = SchedulerViewport {
        current_section: SectionId(1),
        current_chunk: ChunkId(2),
        near_chunk_radius: 1,
        scroll_direction: ScrollDirection::Forward,
    };
    let mut tasks = vec![LayoutTask {
        section_id: SectionId(9),
        chunk_id: ChunkId(9),
        priority: 9,
        distance: 9,
        order: 9,
    }];

    LayoutScheduler::new().schedule_into(&chunks, viewport, &mut tasks);

    assert_eq!(
        tasks
            .iter()
            .map(|task| (task.section_id, task.chunk_id, task.priority))
            .collect::<Vec<_>>(),
        vec![
            (SectionId(1), ChunkId(2), 1),
            (SectionId(1), ChunkId(1), 1),
            (SectionId(1), ChunkId(3), 1),
            (SectionId(1), ChunkId(0), 3),
        ]
    );
}

fn chunks_in_section(section_id: u32, count: u32) -> Vec<Chunk> {
    (0..count)
        .map(|chunk_id| chunk(section_id, chunk_id))
        .collect()
}

fn chunk(section_id: u32, chunk_id: u32) -> Chunk {
    Chunk {
        id: ChunkId(chunk_id),
        section_id: SectionId(section_id),
        block_range: chunk_id as usize..chunk_id as usize + 1,
        source: SourceRange::new(chunk_id, chunk_id + 1),
        dependencies: ChunkDependencies {
            style_version: StyleVersion(1),
            font_version: FontVersion(1),
            viewport_width: 320.0,
            writing_mode: WritingMode::HorizontalTb,
        },
    }
}
